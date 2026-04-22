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

The K2 program ID is currently set to a placeholder. After deploying to mainnet:

1. Update the program ID in `k2-core/src/lib.rs`
2. Update the constant in `k2-sdk/src/lib.rs`
3. Rebuild both crates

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

This code is provided as-is. Please conduct thorough audits before using in production.
