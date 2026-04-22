# K2 AMM SDK

Off-chain Rust SDK for interacting with the K2 on-chain dark pool AMM program on Solana.

## Overview

This repository contains:

- **`k2-core/`**: The K2 Anchor on-chain program implementing a Virtual-balance Weighted Geometric Mean Market Maker (VCWGM³)
- **`k2-sdk/`**: Off-chain client SDK with Jupiter AMM interface implementation

## Features

- **Jupiter Integration**: Implements `jupiter-amm-interface::Amm` trait for seamless integration with Jupiter aggregator
- **VCWGM³ Algorithm**: Virtual-balance weighted geometric mean market maker with configurable weights
- **Dynamic Fees**: Supports both static and dynamic fee structures
- **Multi-Asset Pools**: Support for pools with up to 8 assets
- **Quote Expiry**: Freshness guarantees via `quote_expiry_slot` mechanism
- **Exact In/Out Swaps**: Full support for both exact-input and exact-output swap modes

## Installation

Add to your `Cargo.toml`:

```toml
[dependencies]
k2-sdk = { git = "https://github.com/Still-Tech/k2-amm-sdk.git" }
```

## Usage

### Creating an AMM Instance

```rust
use k2_sdk::{K2Amm, find_pool_config_pda, find_pool_state_pda};
use solana_sdk::pubkey::Pubkey;

// Derive PDAs from pool ID
let pool_id: u64 = 1;
let (pool_config_address, _) = find_pool_config_pda(pool_id);
let (pool_state_address, _) = find_pool_state_pda(&pool_config_address);

// Create AMM instance
let mut amm = K2Amm::new(pool_config_address, pool_state_address);
```

### Fetching Pool State and Getting Quotes

```rust
use k2_sdk::jupiter::{QuoteParams, SwapMode};
use std::collections::HashMap;

// Fetch accounts from RPC
let mut account_map = HashMap::new();
// ... populate account_map with pool_config, pool_state, and vault accounts

// Update AMM with latest on-chain data
amm.update_from_map(&account_map)?;

// Get a quote
let quote_params = QuoteParams {
    amount: 1_000_000,
    input_mint: mint_a,
    output_mint: mint_b,
    swap_mode: SwapMode::ExactIn,
    current_slot: Some(current_slot),
};

let quote = amm.quote(&quote_params)?;
println!("Output amount: {}", quote.out_amount);
println!("Fee: {}", quote.fee_amount);
```

### Jupiter Integration

For Jupiter Metis integration:

```rust
use k2_sdk::{K2JupiterAmm, amm_factory};
use jupiter_amm_interface::{Amm, KeyedAccount, AmmContext};

// Use the factory to create AMM instances from on-chain accounts
let amm_opt = amm_factory(&keyed_account, &amm_context)?;
if let Some(mut amm) = amm_opt {
    // Update accounts
    amm.update(account_provider)?;

    // Get quote
    let quote = amm.quote(&quote_params)?;
}
```

## Architecture

### On-Chain Program (k2-core)

The K2 Anchor program maintains two key account types:

- **`PoolConfig`**: Static pool parameters (weights, fee rates, asset list)
- **`PoolState`**: Mutable state (alphas, dynamic fees, active/frozen status, quote nonce/expiry)

### VCWGM³ Algorithm

The algorithm uses virtual balances to compute swap amounts:

```
y_i = x_i + alpha_i
```

Where:
- `x_i` is the real vault balance
- `alpha_i` is the virtual balance offset
- `y_i` is the effective balance used in the constant product formula

For a swap from asset `i` to asset `j`:

```
(y_i + Δx_i)^w_i × (y_j - Δy_j)^w_j = y_i^w_i × y_j^w_j
```

Where `w_i` and `w_j` are the asset weights.

### Quote Freshness

The SDK respects the `quote_expiry_slot` field in `PoolState`:
- Market makers can update pool state with a quote nonce and expiry slot
- The SDK checks `current_slot > quote_expiry_slot` and returns "not enough liquidity" if expired
- This ensures traders only receive fresh quotes

## Building

```bash
# Check workspace compiles
cargo check --workspace

# Build release
cargo build --release

# Run tests
cargo test --workspace

# Build the Anchor program (requires anchor-cli)
anchor build
```

## Program Deployment

✅ **K2 is deployed on Solana Mainnet-Beta**

**Program ID**: `7LuEiMHNiYu6WhDts32rJkYPHycmgLcqFmqjkAn4tAHb`

**Deployment Details**:
- Network: Solana Mainnet-Beta
- Type: Upgradeable Program
- Program Size: 389,472 bytes
- Deployed Slot: 413,409,568
- Verify: `solana program show 7LuEiMHNiYu6WhDts32rJkYPHycmgLcqFmqjkAn4tAHb --url mainnet-beta`

The program ID is correctly configured in:
- `k2-core/src/lib.rs` (line 11)
- `k2-sdk/src/lib.rs` (lines 14, 18)

## Jupiter Integration Requirements

**⚠️ IMPORTANT: Before submitting an integration request to Jupiter, the following requirements MUST be met:**

### 1. Mainnet Deployment ✅ (Completed)
- ✅ K2 program is deployed to Solana mainnet
- ✅ Program ID: `7LuEiMHNiYu6WhDts32rJkYPHycmgLcqFmqjkAn4tAHb`
- ✅ Program ID is correctly configured in source code
- ✅ Deployed in slot 413,409,568 as an upgradeable program

### 2. On-Chain Traction (Required)
- Jupiter requires demonstrated on-chain activity before integration
- The pool must have:
  - Real liquidity provided
  - Actual trading volume
  - Multiple successful swap transactions on mainnet
- Jupiter prioritizes DEXs with proven product-market fit

### 3. Security Audit (Required)
- A third-party security audit report is REQUIRED for Jupiter integration
- The audit must cover:
  - Smart contract security (k2-core program)
  - Economic model validation (VCWGM³ algorithm)
  - Integration points and access controls
- Recommended auditors: OtterSec, Neodyme, Sec3, Halborn
- **Without an audit report, Jupiter will not proceed with integration**

### 4. Swap Type Confirmation (Required)
- The current implementation uses `Swap::TokenSwap` as a placeholder
- This MUST be confirmed with the Jupiter team during integration
- Jupiter may require:
  - A dedicated swap type enum variant for K2
  - Custom CPI handling logic in their routing engine
  - Specific account ordering or additional metadata

### 5. Technical Documentation (Recommended)
- Provide clear documentation on:
  - How quote freshness (`quote_expiry_slot`) works
  - Dynamic fee mechanism behavior
  - Pool state update frequency
  - Any MEV considerations specific to K2

### Integration Process

1. **Complete all requirements above**
2. **Contact Jupiter team** via:
   - Discord: https://discord.gg/jup
   - GitHub: https://github.com/jup-ag/jupiter-amm-implementation
   - Docs: https://station.jup.ag/docs/apis/adding-your-dex
3. **Submit integration PR** to `jupiter-amm-implementation` repository
4. **Coordinate on `Swap` type** and any custom routing logic needed
5. **Conduct integration testing** on devnet/testnet before mainnet rollout

## Examples

See `k2-sdk/examples/` for complete examples:

```bash
# Initialize a new pool (requires 'client' feature)
cargo run --example init_pool --features client
```

## License

MIT

## Contributing

Contributions are welcome! Please open an issue or submit a pull request.

## Security

**⚠️ CRITICAL SECURITY NOTICE:**

This codebase is provided **AS-IS** without any security guarantees. Before deploying to mainnet or integrating with production systems:

1. **Conduct Professional Security Audits**
   - Engage reputable third-party auditors (OtterSec, Neodyme, Sec3, Halborn, etc.)
   - Audit both the on-chain program (k2-core) and off-chain SDK (k2-sdk)
   - Review the VCWGM³ algorithm for economic exploits
   - Test all edge cases: overflow/underflow, reentrancy, access control

2. **Penetration Testing**
   - Test swap logic with extreme values and edge cases
   - Verify quote freshness mechanism cannot be bypassed
   - Ensure dynamic fee calculations are manipulation-resistant
   - Test multi-asset pool configurations

3. **Bug Bounty Program**
   - Consider launching a bug bounty program on Immunefi or similar platforms
   - Offer competitive rewards for critical vulnerabilities

4. **Gradual Rollout**
   - Deploy to devnet/testnet first
   - Start with limited liquidity caps
   - Monitor for unexpected behavior before scaling

**DO NOT use this code in production without completing the above steps. The authors accept NO liability for any losses incurred.**
