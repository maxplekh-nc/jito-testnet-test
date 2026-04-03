//! Minimal test: send a transaction via Jito testnet block-engine and check if it lands.
//!
//! Usage:
//!   cargo run -- <payer-keypair.json>
//!
//! The test sends the same transaction via three paths:
//!   1. Jito sendTransaction  (testnet block-engine /api/v1/transactions)
//!   2. Jito sendBundle       (testnet block-engine /api/v1/bundles)
//!   3. Direct Solana RPC     (api.testnet.solana.com)
//!
//! Expected result if Jito testnet is working: all three land.
//! Observed result (2026-04-02): only direct RPC lands.

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose, Engine as _};
use jito_sdk_rust::JitoJsonRpcSDK;
use serde_json::json;
use solana_client::rpc_client::RpcClient;
use solana_instruction::Instruction;
use solana_keypair::Keypair;
use solana_program::system_instruction;
use solana_pubkey::Pubkey;
use solana_signer::{EncodableKey, Signer};
use solana_transaction::Transaction;
use std::str::FromStr;
use std::time::Instant;

const JITO_TESTNET_URL: &str = "https://testnet.block-engine.jito.wtf/api/v1";
const SOLANA_TESTNET_RPC: &str = "https://api.testnet.solana.com";
const TIP_LAMPORTS: u64 = 10_000;
const PRIORITY_FEE: u64 = 100_000;

fn main() -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(run())
}

async fn run() -> Result<()> {
    let wallet_path = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow!("Usage: cargo run -- <payer-keypair.json>"))?;

    let payer = Keypair::read_from_file(&wallet_path)
        .map_err(|e| anyhow!("Failed to read keypair from {wallet_path}: {e}"))?;
    println!("Payer: {}", payer.pubkey());

    let solana_rpc = RpcClient::new(SOLANA_TESTNET_RPC.to_string());
    let jito_sdk = JitoJsonRpcSDK::new(JITO_TESTNET_URL, None);

    // Fetch tip account
    let tip_account_str = jito_sdk.get_random_tip_account().await?;
    let tip_account = Pubkey::from_str(&tip_account_str)?;
    println!("Jito tip account: {tip_account}");

    let blockhash = solana_rpc.get_latest_blockhash()?;
    println!("Blockhash: {blockhash}");

    // --- Test 1: Jito sendTransaction ---
    println!("\n=== Test 1: Jito sendTransaction ===");
    let tx1 = build_tx(&payer, &tip_account, &solana_rpc, "jito-sendtx")?;
    let serialized1 = general_purpose::STANDARD.encode(bincode::serialize(&tx1)?);

    let resp1 = jito_sdk
        .send_txn(Some(json!({"tx": serialized1})), false)
        .await?;
    match resp1["result"].as_str() {
        Some(sig) => {
            println!("Accepted, signature: {sig}");
            poll_signature(&solana_rpc, sig, "Jito sendTransaction").await;
        }
        None => println!("Rejected: {}", serde_json::to_string_pretty(&resp1)?),
    }

    // --- Test 2: Jito sendBundle ---
    println!("\n=== Test 2: Jito sendBundle ===");
    let tx2 = build_tx(&payer, &tip_account, &solana_rpc, "jito-bundle")?;
    let serialized2 = general_purpose::STANDARD.encode(bincode::serialize(&tx2)?);

    let bundle_params = json!([
        [serialized2],
        {"encoding": "base64"}
    ]);
    let resp2 = jito_sdk.send_bundle(Some(bundle_params), None).await?;
    match resp2["result"].as_str() {
        Some(uuid) => {
            println!("Accepted, bundle UUID: {uuid}");
            poll_bundle(&jito_sdk, uuid).await;
        }
        None => println!("Rejected: {}", serde_json::to_string_pretty(&resp2)?),
    }

    // --- Test 3: Direct Solana RPC (control) ---
    println!("\n=== Test 3: Direct Solana RPC (control) ===");
    let tx3 = build_tx(&payer, &tip_account, &solana_rpc, "direct-rpc")?;
    match solana_rpc.send_and_confirm_transaction(&tx3) {
        Ok(sig) => println!("LANDED: {sig}"),
        Err(e) => println!("FAILED: {e}"),
    }

    println!("\n=== Done ===");
    Ok(())
}

fn build_tx(
    payer: &Keypair,
    tip_account: &Pubkey,
    rpc: &RpcClient,
    memo: &str,
) -> Result<Transaction> {
    let compute_budget_id = Pubkey::from_str("ComputeBudget111111111111111111111111111111")?;

    // SetComputeUnitPrice
    let mut cu_price_data = vec![3u8];
    cu_price_data.extend_from_slice(&PRIORITY_FEE.to_le_bytes());
    let cu_price_ix = Instruction::new_with_bytes(compute_budget_id, &cu_price_data, vec![]);

    // Self-transfer (0 lamports, standard benchmark tx)
    let transfer_ix = system_instruction::transfer(&payer.pubkey(), &payer.pubkey(), 0);

    // Memo
    let memo_id = Pubkey::from_str("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr")?;
    let memo_ix = Instruction::new_with_bytes(
        memo_id,
        memo.as_bytes(),
        vec![solana_instruction::AccountMeta::new_readonly(
            payer.pubkey(),
            true,
        )],
    );

    // Jito tip
    let tip_ix = system_instruction::transfer(&payer.pubkey(), tip_account, TIP_LAMPORTS);

    let mut tx = Transaction::new_with_payer(
        &[cu_price_ix, transfer_ix, memo_ix, tip_ix],
        Some(&payer.pubkey()),
    );

    let blockhash = rpc.get_latest_blockhash()?;
    tx.sign(&[payer], blockhash);
    Ok(tx)
}

async fn poll_signature(rpc: &RpcClient, sig_str: &str, label: &str) {
    let sig = match sig_str.parse() {
        Ok(s) => s,
        Err(e) => {
            println!("{label}: failed to parse signature: {e}");
            return;
        }
    };

    let start = Instant::now();
    for attempt in 1..=40 {
        match rpc.get_signature_status(&sig) {
            Ok(Some(Ok(()))) => {
                println!("{label}: LANDED after {:.1}s", start.elapsed().as_secs_f64());
                return;
            }
            Ok(Some(Err(e))) => {
                println!("{label}: TX ERROR: {e:?}");
                return;
            }
            Ok(None) => {}
            Err(e) => {
                println!("{label}: RPC error: {e}");
            }
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
        if attempt % 10 == 0 {
            println!("  ...waiting ({attempt}/40)");
        }
    }
    println!("{label}: NOT LANDED after {:.1}s", start.elapsed().as_secs_f64());
}

async fn poll_bundle(jito_sdk: &JitoJsonRpcSDK, uuid: &str) {
    let start = Instant::now();
    for attempt in 1..=30 {
        match jito_sdk
            .get_in_flight_bundle_statuses(vec![uuid.to_string()])
            .await
        {
            Ok(resp) => {
                if let Some(status) = resp
                    .pointer("/result/value/0/status")
                    .and_then(|s| s.as_str())
                {
                    match status {
                        "Landed" => {
                            println!(
                                "Bundle LANDED after {:.1}s",
                                start.elapsed().as_secs_f64()
                            );
                            return;
                        }
                        "Failed" => {
                            println!("Bundle FAILED");
                            return;
                        }
                        "Invalid" => {
                            println!("  attempt {attempt}: Invalid");
                        }
                        _ => {}
                    }
                }
            }
            Err(e) => println!("  status check error: {e}"),
        }
        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
    }
    println!(
        "Bundle NOT LANDED after {:.1}s",
        start.elapsed().as_secs_f64()
    );
}
