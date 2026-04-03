# Jito Testnet Transaction Test

Minimal repro demonstrating that Jito's testnet block-engine accepts transactions
but they never land on-chain.

## What it does

Sends the **same transaction** via three paths:

1. **Jito `sendTransaction`** — `POST /api/v1/transactions`
2. **Jito `sendBundle`** — `POST /api/v1/bundles`
3. **Direct Solana RPC** — `api.testnet.solana.com` (control)

Each transaction includes: ComputeUnitPrice + self-transfer + memo + Jito tip.

## Usage

```bash
# You need a testnet keypair with some SOL
solana-keygen new -o testnet-payer.json
solana airdrop 1 -u testnet -k testnet-payer.json

cargo run -- testnet-payer.json
```

## Observed result (2026-04-02, reproduced 2026-04-03)

```
Payer: EZnWWvAR7NbkgdrCVoyx8GTHacT9N2JdaxnkfD75HjZe
Jito tip account: CwWZzvRgmxj9WLLhdoWUVrHZ1J8db3w2iptKuAitHqoC

=== Test 1: Jito sendTransaction ===
Accepted, signature: 3PNGiSGzMjxutjtenYYCMShmBepNgsBPmvPDgXW373m4i2PcduS2VPW9mNwRzLHVmVbmfercYMVv4GfXyJMG9sTk
Jito sendTransaction: NOT LANDED after 24.5s

=== Test 2: Jito sendBundle ===
Accepted, bundle UUID: e00d5c7356cbc042c50b2f5fa07666e4a93dc5f47240bbbb0eac55dddbd5e7f4
  attempt 1: Invalid
Bundle FAILED

=== Test 3: Direct Solana RPC (control) ===
LANDED: jPW2EHvVmDEhw8EQbwv5RixDPNf3EmYd8WaZqEZZkjNPB9WZzxBXFwjPsVSQw7cRRbr35JHztVhoPfyHsNTCBf6
```

Jito testnet block-engine returns valid signatures/UUIDs but does not forward
transactions to testnet validators.

## Environment

- `jito-sdk-rust` v0.3.2
- Block engine: `https://testnet.block-engine.jito.wtf/api/v1`
- Solana testnet RPC: `https://api.testnet.solana.com`
