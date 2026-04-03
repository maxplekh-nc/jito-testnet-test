//! Minimal test: send a transaction via Jito testnet block-engine and check if it lands.
//!
//! Usage:
//!   cargo run -- <payer-keypair.json>
//!
//! The test sends the same transaction via three paths:
//!   1. Jito sendTransaction  (exact official basic_txn.rs logic)
//!   2. Jito sendBundle       (exact official basic_bundle.rs logic)
//!   3. Direct Solana RPC     (control)
//!
//! The ONLY change from the official jito-sdk-rust examples is
//! mainnet URLs → testnet URLs. Everything else is identical.
//!
//! Expected result if Jito testnet is working: all three land.
//! Observed result (2026-04-02, 2026-04-03): only direct RPC lands.

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose, Engine as _};
use jito_sdk_rust::JitoJsonRpcSDK;
use serde_json::json;
use solana_client::rpc_client::RpcClient;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_program::system_instruction;
use solana_pubkey::Pubkey;
use solana_signer::{EncodableKey, Signer};
use solana_transaction::Transaction;
use std::str::FromStr;
use std::time::Instant;

// Only difference from official examples: testnet instead of mainnet
const JITO_URL: &str = "https://testnet.block-engine.jito.wtf/api/v1";
const SOLANA_RPC: &str = "https://api.testnet.solana.com";

fn main() -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(run())
}

async fn run() -> Result<()> {
    let wallet_path = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow!("Usage: cargo run -- <payer-keypair.json>"))?;

    let sender = Keypair::read_from_file(&wallet_path)
        .map_err(|e| anyhow!("Failed to read keypair from {wallet_path}: {e}"))?;
    println!("Sender pubkey: {}", sender.pubkey());

    let solana_rpc = RpcClient::new(SOLANA_RPC.to_string());
    let jito_sdk = JitoJsonRpcSDK::new(JITO_URL, None);

    // Same as official example: system program as receiver
    let receiver = Pubkey::from_str("11111111111111111111111111111112")?;

    // Get Jito tip account (same as official example)
    let random_tip_account = jito_sdk.get_random_tip_account().await?;
    let jito_tip_account = Pubkey::from_str(&random_tip_account)?;
    println!("Jito tip account: {jito_tip_account}");

    // Same amounts as official basic_txn.rs
    let main_transfer_amount = 1_000; // 0.000001 SOL
    let jito_tip_amount = 3_000; // 0.000003 SOL
    let priority_fee_amount: u64 = 700_000; // micro-lamports

    // --- Test 1: Jito sendTransaction (exact official basic_txn.rs logic) ---
    println!("\n=== Test 1: Jito sendTransaction ===");
    {
        // SetComputeUnitPrice — identical to official example
        let compute_budget_program_id =
            Pubkey::from_str("ComputeBudget111111111111111111111111111111")?;
        let mut instruction_data = vec![3u8];
        instruction_data.extend_from_slice(&priority_fee_amount.to_le_bytes());
        let set_compute_unit_price_ix = Instruction::new_with_bytes(
            compute_budget_program_id,
            &instruction_data,
            vec![],
        );

        let main_transfer_ix = system_instruction::transfer(
            &sender.pubkey(),
            &receiver,
            main_transfer_amount,
        );
        let jito_tip_ix = system_instruction::transfer(
            &sender.pubkey(),
            &jito_tip_account,
            jito_tip_amount,
        );

        // Same instruction order as official: [CUPrice, Transfer, Tip]
        let mut transaction = Transaction::new_with_payer(
            &[set_compute_unit_price_ix, main_transfer_ix, jito_tip_ix],
            Some(&sender.pubkey()),
        );

        let recent_blockhash = solana_rpc.get_latest_blockhash()?;
        transaction.sign(&[&sender], recent_blockhash);

        let serialized_tx =
            general_purpose::STANDARD.encode(bincode::serialize(&transaction)?);

        let params = json!({"tx": serialized_tx});
        let response = jito_sdk.send_txn(Some(params), false).await?;

        match response["result"].as_str() {
            Some(sig) => {
                println!("Accepted, signature: {sig}");
                poll_signature(&solana_rpc, sig, "Jito sendTransaction").await;
            }
            None => println!(
                "Rejected: {}",
                serde_json::to_string_pretty(&response)?
            ),
        }
    }

    // --- Test 2: Jito sendBundle (exact official basic_bundle.rs logic) ---
    println!("\n=== Test 2: Jito sendBundle ===");
    {
        let main_transfer_ix = system_instruction::transfer(
            &sender.pubkey(),
            &receiver,
            main_transfer_amount,
        );
        let jito_tip_ix = system_instruction::transfer(
            &sender.pubkey(),
            &jito_tip_account,
            jito_tip_amount,
        );

        // Memo instruction — identical to official basic_bundle.rs
        let memo_program_id =
            Pubkey::from_str("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr")?;
        let memo_ix = Instruction::new_with_bytes(
            memo_program_id,
            b"hello world jito bundle",
            vec![AccountMeta::new(sender.pubkey(), true)],
        );

        // Same instruction order as official: [Transfer, Memo, Tip]
        let mut transaction = Transaction::new_with_payer(
            &[main_transfer_ix, memo_ix, jito_tip_ix],
            Some(&sender.pubkey()),
        );

        let recent_blockhash = solana_rpc.get_latest_blockhash()?;
        transaction.sign(&[&sender], recent_blockhash);

        let serialized_tx =
            general_purpose::STANDARD.encode(bincode::serialize(&transaction)?);

        // Same bundle params as official example
        let transactions = json!([serialized_tx]);
        let params = json!([
            transactions,
            {
                "encoding": "base64"
            }
        ]);

        let response = jito_sdk.send_bundle(Some(params), None).await?;

        match response["result"].as_str() {
            Some(uuid) => {
                println!("Accepted, bundle UUID: {uuid}");
                poll_bundle(&jito_sdk, uuid).await;
            }
            None => println!(
                "Rejected: {}",
                serde_json::to_string_pretty(&response)?
            ),
        }
    }

    // --- Test 3: Direct Solana RPC (control) ---
    println!("\n=== Test 3: Direct Solana RPC (control) ===");
    {
        // Same tx as Test 1
        let compute_budget_program_id =
            Pubkey::from_str("ComputeBudget111111111111111111111111111111")?;
        let mut instruction_data = vec![3u8];
        instruction_data.extend_from_slice(&priority_fee_amount.to_le_bytes());
        let set_compute_unit_price_ix = Instruction::new_with_bytes(
            compute_budget_program_id,
            &instruction_data,
            vec![],
        );

        let main_transfer_ix = system_instruction::transfer(
            &sender.pubkey(),
            &receiver,
            main_transfer_amount,
        );
        let jito_tip_ix = system_instruction::transfer(
            &sender.pubkey(),
            &jito_tip_account,
            jito_tip_amount,
        );

        let mut transaction = Transaction::new_with_payer(
            &[set_compute_unit_price_ix, main_transfer_ix, jito_tip_ix],
            Some(&sender.pubkey()),
        );

        let recent_blockhash = solana_rpc.get_latest_blockhash()?;
        transaction.sign(&[&sender], recent_blockhash);

        match solana_rpc.send_and_confirm_transaction(&transaction) {
            Ok(sig) => println!("LANDED: {sig}"),
            Err(e) => println!("FAILED: {e}"),
        }
    }

    println!("\n=== Done ===");
    Ok(())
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
                println!(
                    "{label}: LANDED after {:.1}s",
                    start.elapsed().as_secs_f64()
                );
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
    println!(
        "{label}: NOT LANDED after {:.1}s",
        start.elapsed().as_secs_f64()
    );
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
