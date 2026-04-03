# Jito Testnet Transaction Test

Minimal repro demonstrating that Jito's testnet block-engine accepts transactions
but they never land on-chain.

## What it does

Sends the **same transaction** via three paths:

1. **Jito `sendTransaction`** — exact logic from official [`basic_txn.rs`](https://github.com/jito-labs/jito-rust-rpc/blob/main/examples/basic_txn.rs)
2. **Jito `sendBundle`** — exact logic from official [`basic_bundle.rs`](https://github.com/jito-labs/jito-rust-rpc/blob/main/examples/basic_bundle.rs)
3. **Direct Solana RPC** — `api.testnet.solana.com` (control)

The **only change** from the official `jito-sdk-rust` examples is:
```
- mainnet.block-engine.jito.wtf  →  testnet.block-engine.jito.wtf
- api.mainnet-beta.solana.com    →  api.testnet.solana.com
```

Same amounts (1,000 lamports transfer, 3,000 tip, 700,000 priority fee),
same instruction order, same serialization, same SDK calls.

## Usage

```bash
# You need a testnet keypair with some SOL
solana-keygen new -o testnet-payer.json
solana airdrop 1 -u testnet -k testnet-payer.json

cargo run -- testnet-payer.json
```

## Observed result (2026-04-02, reproduced 2026-04-03)

```
Sender pubkey: EZnWWvAR7NbkgdrCVoyx8GTHacT9N2JdaxnkfD75HjZe
Jito tip account: 4uRnem4BfVpZBv7kShVxUYtcipscgZMSHi3B9CSL6gAA

=== Test 1: Jito sendTransaction ===
Accepted, signature: jMV6mXE8t2WpzP19GVFxpcyLuDm5eB1cBRHMHp7DRtuugdWtRGwmZuKcRjoMgJmgUwiBEf3jMLU8T6j1F7CEpwr
Jito sendTransaction: NOT LANDED after 24.6s

=== Test 2: Jito sendBundle ===
Accepted, bundle UUID: 759383cc4a2124f7ceaa64d6affe41f70639bda6c8cb40220d3f06464041b4f5
  attempt 1: Invalid
Bundle FAILED

=== Test 3: Direct Solana RPC (control) ===
LANDED: 5WmPm8LuGL3QKyBLCZLtQJhL7JAPt6iEAfYSTgndfcGrF835uHtdQ5K4Jh3ktxSdKozVqpPvqYinj1wDHcfzuTAg
```

Jito testnet block-engine returns valid signatures/UUIDs but does not forward
transactions to testnet validators.

## Environment

- `jito-sdk-rust` v0.3.2 (official Jito Rust SDK)
- Block engine: `https://testnet.block-engine.jito.wtf/api/v1`
- Solana testnet RPC: `https://api.testnet.solana.com`
