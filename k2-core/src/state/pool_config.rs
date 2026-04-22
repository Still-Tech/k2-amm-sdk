use anchor_lang::prelude::*;

/// Static per-asset configuration stored inside PoolConfig.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Default)]
pub struct AssetInfo {
    /// SPL token mint address
    pub mint: Pubkey,
    /// Token vault PDA (holds the actual tokens)
    pub vault: Pubkey,
    /// Normalized weight in WEIGHT_SCALE units (1e9 = 1.0)
    pub weight: u64,
    /// Price oracle (e.g. Pyth price account). May be default/zero if unused.
    pub oracle: Pubkey,
    /// Token decimals (e.g. 9 for SOL, 6 for USDC)
    pub decimals: u8,
    /// Minimum vault balance that must remain after any withdrawal or swap
    pub min_balance: u64,
    /// Maximum token amount allowed in a single swap
    pub max_single_trade: u64,
}

impl AssetInfo {
    pub const LEN: usize =
        32 +  // mint
        32 +  // vault
        8  +  // weight
        32 +  // oracle
        1  +  // decimals
        8  +  // min_balance
        8;    // max_single_trade
    // = 121 bytes
}

/// Pool static configuration account.
///
/// PDA Seeds: ["pool_config", pool_id.to_le_bytes()]
#[account]
pub struct PoolConfig {
    /// Admin keypair (authorized for fund management and config updates)
    pub admin: Pubkey,
    /// Emergency authority (authorized for pause/freeze)
    pub emergency_authority: Pubkey,
    /// Trader keypair (authorized for swaps and state updates)
    pub trader: Pubkey,
    /// Unique numeric pool identifier
    pub pool_id: u64,
    /// PDA bump seed
    pub bump: u8,
    /// Fee rate in basis points (e.g. 30 = 0.30%)
    pub fee_rate_bps: u16,
    /// Destination account for collected fees
    pub fee_destination: Pubkey,
    /// Unix timestamp of pool creation
    pub created_at: i64,
    /// Asset configurations (max 20 assets)
    pub assets: Vec<AssetInfo>,
}

impl PoolConfig {
    /// Discriminator (8) + fixed fields + Vec overhead + max assets
    pub const MAX_ASSETS: usize = 20;

    pub fn space(num_assets: usize) -> usize {
        8 +                 // Anchor discriminator
        32 +                // admin
        32 +                // emergency_authority
        32 +                // trader
        8  +                // pool_id
        1  +                // bump
        2  +                // fee_rate_bps
        32 +                // fee_destination
        8  +                // created_at
        4  +                // Vec length prefix
        num_assets * AssetInfo::LEN
    }
}
