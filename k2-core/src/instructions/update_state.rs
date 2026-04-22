use crate::errors::K2Error;
use crate::events::StateUpdateEvent;
use crate::state::{PoolConfig, PoolState};
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct UpdateState<'info> {
    /// Must be the pool's designated trader
    pub trader: Signer<'info>,

    #[account(
        seeds = [b"pool_config", pool_config.pool_id.to_le_bytes().as_ref()],
        bump = pool_config.bump,
    )]
    pub pool_config: Account<'info, PoolConfig>,

    #[account(
        mut,
        seeds = [b"pool_state", pool_config.key().as_ref()],
        bump = pool_state.load()?.bump,
    )]
    pub pool_state: AccountLoader<'info, PoolState>,
}

/// Update alpha virtual balances, pool active status, and dynamic fee rate.
///
/// Only the designated trader may call this instruction.
/// `alphas_new` is a full array of 20 values; slots beyond the number of assets
/// configured in pool_config should be 0.
/// `is_active` controls whether the pool accepts swaps.
/// `dynamic_fee_bps` sets the dynamic fee rate; 0 means fall back to PoolConfig.fee_rate_bps.
/// `quote_nonce` / `quote_expiry_slot` are written for Metis / off-chain freshness (`0` expiry = none).
pub fn handler(
    ctx: Context<UpdateState>,
    alphas_new: [u128; 20],
    is_active: bool,
    dynamic_fee_bps: u16,
    quote_nonce: u64,
    quote_expiry_slot: u64,
) -> Result<()> {
    let pool_config = &ctx.accounts.pool_config;

    require!(
        ctx.accounts.trader.key() == pool_config.trader,
        K2Error::Unauthorized
    );

    let clock = Clock::get()?;

    let mut pool_state = ctx.accounts.pool_state.load_mut()?;

    // Cannot update state while frozen; require emergency_resume first
    require!(pool_state.is_frozen == 0, K2Error::PoolFrozen);

    pool_state.alphas = alphas_new;
    pool_state.is_active = if is_active { 1 } else { 0 };
    pool_state.set_dynamic_fee_bps(dynamic_fee_bps);
    pool_state.quote_nonce = quote_nonce;
    pool_state.quote_expiry_slot = quote_expiry_slot;
    pool_state.last_updated_slot = clock.slot;
    pool_state.last_updated_unix = clock.unix_timestamp;

    // Collect alphas for event (only include configured assets)
    let num_assets = pool_config.assets.len();
    let alphas_vec: Vec<u128> = alphas_new[..num_assets].to_vec();

    emit!(StateUpdateEvent {
        pool_id: pool_config.pool_id,
        alphas: alphas_vec,
        is_active,
        dynamic_fee_bps,
        quote_nonce,
        quote_expiry_slot,
        slot: clock.slot,
        timestamp: clock.unix_timestamp,
    });

    Ok(())
}
