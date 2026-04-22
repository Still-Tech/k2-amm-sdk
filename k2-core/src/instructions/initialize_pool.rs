use crate::errors::K2Error;
use crate::state::{AssetInfo, PoolConfig, PoolState};
use anchor_lang::prelude::*;

/// Parameters for initializing a new pool.
#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct InitializePoolParams {
    pub pool_id: u64,
    pub fee_rate_bps: u16,
    pub assets: Vec<AssetInfoInput>,
}

/// Asset info provided at pool initialization.
#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct AssetInfoInput {
    pub mint: Pubkey,
    pub vault: Pubkey,
    pub weight: u64,
    pub oracle: Pubkey,
    pub decimals: u8,
    pub min_balance: u64,
    pub max_single_trade: u64,
}

#[derive(Accounts)]
#[instruction(params: InitializePoolParams)]
pub struct InitializePool<'info> {
    /// Pool admin who pays for account creation
    #[account(mut)]
    pub admin: Signer<'info>,

    /// PoolConfig PDA
    #[account(
        init,
        payer = admin,
        space = PoolConfig::space(params.assets.len()),
        seeds = [b"pool_config", params.pool_id.to_le_bytes().as_ref()],
        bump,
    )]
    pub pool_config: Account<'info, PoolConfig>,

    /// PoolState PDA (zero-copy)
    #[account(
        init,
        payer = admin,
        space = PoolState::LEN,
        seeds = [b"pool_state", pool_config.key().as_ref()],
        bump,
    )]
    pub pool_state: AccountLoader<'info, PoolState>,

    pub system_program: Program<'info, System>,
}

pub fn handler(
    ctx: Context<InitializePool>,
    params: InitializePoolParams,
    emergency_authority: Pubkey,
    trader: Pubkey,
) -> Result<()> {
    let num_assets = params.assets.len();

    // Validate inputs
    require!(params.pool_id > 0, K2Error::InvalidPoolId);
    require!(num_assets > 0 && num_assets <= PoolConfig::MAX_ASSETS, K2Error::TooManyAssets);
    require!(params.fee_rate_bps <= 10_000, K2Error::InvalidFeeRate);

    // Validate each asset weight is non-zero
    for asset in &params.assets {
        require!(asset.weight > 0, K2Error::InvalidWeight);
    }

    let pool_config = &mut ctx.accounts.pool_config;
    let pool_state_loader = &ctx.accounts.pool_state;

    // Build asset list
    let assets: Vec<AssetInfo> = params
        .assets
        .iter()
        .map(|a| AssetInfo {
            mint: a.mint,
            vault: a.vault,
            weight: a.weight,
            oracle: a.oracle,
            decimals: a.decimals,
            min_balance: a.min_balance,
            max_single_trade: a.max_single_trade,
        })
        .collect();

    // Initialize PoolConfig
    pool_config.admin = ctx.accounts.admin.key();
    pool_config.emergency_authority = emergency_authority;
    pool_config.trader = trader;
    pool_config.pool_id = params.pool_id;
    pool_config.bump = ctx.bumps.pool_config;
    pool_config.fee_rate_bps = params.fee_rate_bps;
    pool_config.fee_destination = ctx.accounts.admin.key(); // default to admin, updateable later
    pool_config.created_at = Clock::get()?.unix_timestamp;
    pool_config.assets = assets;

    // Initialize PoolState (zero-copy)
    let mut pool_state = pool_state_loader.load_init()?;
    pool_state.config = pool_config.key();
    pool_state.is_active = 0; // Starts inactive; trader must activate
    pool_state.is_frozen = 0;
    pool_state.bump = ctx.bumps.pool_state;
    pool_state.dynamic_fee_bps_le = [0u8; 2];
    pool_state._padding = [0u8; 11];
    pool_state.alphas = [0u128; 20];
    pool_state.last_updated_slot = Clock::get()?.slot;
    pool_state.last_updated_unix = Clock::get()?.unix_timestamp;
    pool_state.cumulative_volume_in = [0u64; 20];
    pool_state.cumulative_volume_out = [0u64; 20];
    pool_state.quote_nonce = 0;
    pool_state.quote_expiry_slot = 0;

    msg!(
        "Pool {} initialized with {} assets",
        params.pool_id,
        num_assets
    );

    Ok(())
}
