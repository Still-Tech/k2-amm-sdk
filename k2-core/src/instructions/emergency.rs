use crate::errors::K2Error;
use crate::events::EmergencyEvent;
use crate::state::{PoolConfig, PoolState};
use anchor_lang::prelude::*;

/// Accounts for emergency pause (callable by emergency_authority).
#[derive(Accounts)]
pub struct EmergencyPause<'info> {
    pub emergency_authority: Signer<'info>,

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

/// Accounts for emergency resume (callable by admin only).
#[derive(Accounts)]
pub struct EmergencyResume<'info> {
    pub admin: Signer<'info>,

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

/// Freeze the pool immediately.
///
/// Can be called by either the emergency_authority or the admin.
/// All swap activity is halted while frozen.
pub fn emergency_pause(ctx: Context<EmergencyPause>) -> Result<()> {
    let pool_config = &ctx.accounts.pool_config;

    require!(
        ctx.accounts.emergency_authority.key() == pool_config.emergency_authority
            || ctx.accounts.emergency_authority.key() == pool_config.admin,
        K2Error::Unauthorized
    );

    let clock = Clock::get()?;
    let authority_key = ctx.accounts.emergency_authority.key();

    {
        let mut ps = ctx.accounts.pool_state.load_mut()?;
        ps.is_frozen = 1;
        ps.is_active = 0;
    }

    emit!(EmergencyEvent {
        pool_id: pool_config.pool_id,
        is_paused: true,
        authority: authority_key,
        slot: clock.slot,
    });

    msg!("Pool {} emergency paused", pool_config.pool_id);
    Ok(())
}

/// Resume normal operations after an emergency pause.
///
/// Only the admin may resume the pool.
/// Note: this sets is_frozen = false but does NOT automatically re-activate
/// the pool (is_active remains as-is); the trader must call update_state to
/// set is_active = true again.
pub fn emergency_resume(ctx: Context<EmergencyResume>) -> Result<()> {
    let pool_config = &ctx.accounts.pool_config;

    require!(
        ctx.accounts.admin.key() == pool_config.admin,
        K2Error::Unauthorized
    );

    let clock = Clock::get()?;
    let admin_key = ctx.accounts.admin.key();

    {
        let mut ps = ctx.accounts.pool_state.load_mut()?;
        ps.is_frozen = 0;
        // is_active is intentionally left unchanged; trader must re-activate
    }

    emit!(EmergencyEvent {
        pool_id: pool_config.pool_id,
        is_paused: false,
        authority: admin_key,
        slot: clock.slot,
    });

    msg!("Pool {} emergency resume", pool_config.pool_id);
    Ok(())
}
