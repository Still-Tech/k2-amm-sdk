use crate::errors::K2Error;
use crate::state::PoolConfig;
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct UpdateConfig<'info> {
    pub admin: Signer<'info>,

    #[account(
        mut,
        seeds = [b"pool_config", pool_config.pool_id.to_le_bytes().as_ref()],
        bump = pool_config.bump,
    )]
    pub pool_config: Account<'info, PoolConfig>,
}

/// Update the pool fee rate.
pub fn update_fee_rate(ctx: Context<UpdateConfig>, new_fee_rate_bps: u16) -> Result<()> {
    require!(
        ctx.accounts.admin.key() == ctx.accounts.pool_config.admin,
        K2Error::Unauthorized
    );
    require!(new_fee_rate_bps <= 10_000, K2Error::InvalidFeeRate);

    ctx.accounts.pool_config.fee_rate_bps = new_fee_rate_bps;
    msg!(
        "Pool {} fee rate updated to {} bps",
        ctx.accounts.pool_config.pool_id,
        new_fee_rate_bps
    );
    Ok(())
}

/// Update the fee destination account.
pub fn update_fee_destination(
    ctx: Context<UpdateConfig>,
    new_fee_destination: Pubkey,
) -> Result<()> {
    require!(
        ctx.accounts.admin.key() == ctx.accounts.pool_config.admin,
        K2Error::Unauthorized
    );

    ctx.accounts.pool_config.fee_destination = new_fee_destination;
    msg!(
        "Pool {} fee destination updated",
        ctx.accounts.pool_config.pool_id
    );
    Ok(())
}

/// Update the oracle address for a specific asset.
pub fn update_oracle(
    ctx: Context<UpdateConfig>,
    asset_index: u8,
    new_oracle: Pubkey,
) -> Result<()> {
    require!(
        ctx.accounts.admin.key() == ctx.accounts.pool_config.admin,
        K2Error::Unauthorized
    );

    let idx = asset_index as usize;
    require!(
        idx < ctx.accounts.pool_config.assets.len(),
        K2Error::InvalidAssetIndex
    );

    ctx.accounts.pool_config.assets[idx].oracle = new_oracle;
    msg!(
        "Pool {} asset {} oracle updated",
        ctx.accounts.pool_config.pool_id,
        asset_index
    );
    Ok(())
}

/// Update the trader address.
pub fn update_trader(ctx: Context<UpdateConfig>, new_trader: Pubkey) -> Result<()> {
    require!(
        ctx.accounts.admin.key() == ctx.accounts.pool_config.admin,
        K2Error::Unauthorized
    );

    ctx.accounts.pool_config.trader = new_trader;
    msg!(
        "Pool {} trader updated",
        ctx.accounts.pool_config.pool_id
    );
    Ok(())
}

/// Update the emergency authority address.
pub fn update_emergency_authority(
    ctx: Context<UpdateConfig>,
    new_emergency_authority: Pubkey,
) -> Result<()> {
    require!(
        ctx.accounts.admin.key() == ctx.accounts.pool_config.admin,
        K2Error::Unauthorized
    );

    ctx.accounts.pool_config.emergency_authority = new_emergency_authority;
    msg!(
        "Pool {} emergency authority updated",
        ctx.accounts.pool_config.pool_id
    );
    Ok(())
}

/// Update the admin address (ownership transfer).
pub fn update_admin(ctx: Context<UpdateConfig>, new_admin: Pubkey) -> Result<()> {
    require!(
        ctx.accounts.admin.key() == ctx.accounts.pool_config.admin,
        K2Error::Unauthorized
    );

    ctx.accounts.pool_config.admin = new_admin;
    msg!(
        "Pool {} admin updated",
        ctx.accounts.pool_config.pool_id
    );
    Ok(())
}

/// Update per-asset trade size limits.
pub fn update_asset_limits(
    ctx: Context<UpdateConfig>,
    asset_index: u8,
    new_min_balance: u64,
    new_max_single_trade: u64,
) -> Result<()> {
    require!(
        ctx.accounts.admin.key() == ctx.accounts.pool_config.admin,
        K2Error::Unauthorized
    );

    let idx = asset_index as usize;
    require!(
        idx < ctx.accounts.pool_config.assets.len(),
        K2Error::InvalidAssetIndex
    );

    ctx.accounts.pool_config.assets[idx].min_balance = new_min_balance;
    ctx.accounts.pool_config.assets[idx].max_single_trade = new_max_single_trade;
    msg!(
        "Pool {} asset {} limits updated",
        ctx.accounts.pool_config.pool_id,
        asset_index
    );
    Ok(())
}
