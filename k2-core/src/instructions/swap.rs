use crate::errors::K2Error;
use crate::events::SwapEvent;
use crate::math;
use crate::state::{PoolConfig, PoolState};
use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

/// Accounts for swap instructions.
#[derive(Accounts)]
pub struct Swap<'info> {
    /// Must be the pool's designated trader
    #[account(mut)]
    pub signer: Signer<'info>,

    /// Pool static configuration — also acts as vault authority PDA
    #[account(
        seeds = [b"pool_config", pool_config.pool_id.to_le_bytes().as_ref()],
        bump = pool_config.bump,
    )]
    pub pool_config: Account<'info, PoolConfig>,

    /// Pool dynamic state (zero-copy)
    #[account(
        mut,
        seeds = [b"pool_state", pool_config.key().as_ref()],
        bump = pool_state.load()?.bump,
    )]
    pub pool_state: AccountLoader<'info, PoolState>,

    /// Vault for the input asset (receives tokens from user)
    #[account(mut)]
    pub vault_in: Account<'info, TokenAccount>,

    /// Vault for the output asset (sends tokens to user)
    #[account(mut)]
    pub vault_out: Account<'info, TokenAccount>,

    /// User's token account for the input asset
    #[account(mut)]
    pub user_token_in: Account<'info, TokenAccount>,

    /// User's token account for the output asset
    #[account(mut)]
    pub user_token_out: Account<'info, TokenAccount>,

    /// Fee collection account (receives fee tokens from output vault)
    #[account(mut)]
    pub fee_account: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
}

/// Execute a swap with exact input amount.
///
/// The user provides exactly `in_amount` tokens of asset `input_asset_index`
/// and receives at least `min_out_amount` tokens of asset `output_asset_index`.
///
/// Vault authority is the `pool_config` PDA.
pub fn swap_exact_in(
    ctx: Context<Swap>,
    input_asset_index: u8,
    output_asset_index: u8,
    in_amount: u64,
    min_out_amount: u64,
) -> Result<()> {
    let pool_config = &ctx.accounts.pool_config;

    // Authorization & state checks
    require!(
        ctx.accounts.signer.key() == pool_config.trader,
        K2Error::Unauthorized
    );

    let (is_active, is_frozen) = {
        let ps = ctx.accounts.pool_state.load()?;
        (ps.is_active != 0, ps.is_frozen != 0)
    };
    require!(is_active, K2Error::PoolInactive);
    require!(!is_frozen, K2Error::PoolFrozen);

    // Validate asset indices
    let num_assets = pool_config.assets.len();
    let in_idx = input_asset_index as usize;
    let out_idx = output_asset_index as usize;
    require!(in_idx < num_assets, K2Error::InvalidAssetIndex);
    require!(out_idx < num_assets, K2Error::InvalidAssetIndex);
    require!(in_idx != out_idx, K2Error::InvalidAssetIndex);

    let asset_in = &pool_config.assets[in_idx];
    let asset_out = &pool_config.assets[out_idx];

    // Verify vaults match config
    require!(
        ctx.accounts.vault_in.key() == asset_in.vault,
        K2Error::InvalidMint
    );
    require!(
        ctx.accounts.vault_out.key() == asset_out.vault,
        K2Error::InvalidMint
    );

    // Validate mint matches
    require!(
        ctx.accounts.user_token_in.mint == asset_in.mint,
        K2Error::InvalidMint
    );
    require!(
        ctx.accounts.user_token_out.mint == asset_out.mint,
        K2Error::InvalidMint
    );

    // Validate trade size
    require!(in_amount > 0, K2Error::ZeroAmount);
    require!(in_amount <= asset_in.max_single_trade, K2Error::ExceedsMaxTrade);

    // Read vault balances (actual reserves)
    let x_in = ctx.accounts.vault_in.amount as u128;
    let x_out = ctx.accounts.vault_out.amount as u128;

    // Compute virtual balances: y_i = x_i + alpha_i
    // Also read dynamic fee rate from pool_state.
    let (alpha_in, alpha_out, effective_fee_bps) = {
        let ps = ctx.accounts.pool_state.load()?;
        let dynamic = ps.dynamic_fee_bps();
        let fee = if dynamic > 0 { dynamic } else { pool_config.fee_rate_bps };
        (ps.alphas[in_idx], ps.alphas[out_idx], fee)
    };

    let y_in = x_in
        .checked_add(alpha_in)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let y_out = x_out
        .checked_add(alpha_out)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // Calculate gross output using WGMM
    let gross_out = math::calculate_swap_exact_in(
        y_in,
        y_out,
        asset_in.weight,
        asset_out.weight,
        in_amount,
    )?;

    // Calculate fee using effective rate (dynamic if set, else static)
    let fee_amount = (gross_out as u128)
        .checked_mul(effective_fee_bps as u128)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(10_000u128)
        .ok_or(K2Error::ArithmeticOverflow)? as u64;

    let net_out = gross_out
        .checked_sub(fee_amount)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // Slippage check
    require!(net_out >= min_out_amount, K2Error::SlippageExceeded);

    // Liquidity check: vault_out must retain at least min_balance after swap
    let vault_out_balance = ctx.accounts.vault_out.amount;
    require!(
        vault_out_balance >= gross_out,
        K2Error::InsufficientLiquidity
    );
    require!(
        vault_out_balance - gross_out >= asset_out.min_balance,
        K2Error::InsufficientLiquidity
    );

    // Execute CPI: user_token_in -> vault_in (user signs)
    token::transfer(
        CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.user_token_in.to_account_info(),
                to: ctx.accounts.vault_in.to_account_info(),
                authority: ctx.accounts.signer.to_account_info(),
            },
        ),
        in_amount,
    )?;

    // Build pool_config PDA signer seeds (pool_config is the vault authority)
    let pool_id_bytes = pool_config.pool_id.to_le_bytes();
    let config_bump = pool_config.bump;
    let signer_seeds: &[&[&[u8]]] = &[&[
        b"pool_config",
        pool_id_bytes.as_ref(),
        &[config_bump],
    ]];

    // Execute CPI: vault_out -> user_token_out (net amount)
    token::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_out.to_account_info(),
                to: ctx.accounts.user_token_out.to_account_info(),
                authority: ctx.accounts.pool_config.to_account_info(),
            },
            signer_seeds,
        ),
        net_out,
    )?;

    // Execute CPI: vault_out -> fee_account (fee amount)
    if fee_amount > 0 {
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.vault_out.to_account_info(),
                    to: ctx.accounts.fee_account.to_account_info(),
                    authority: ctx.accounts.pool_config.to_account_info(),
                },
                signer_seeds,
            ),
            fee_amount,
        )?;
    }

    // Update cumulative volumes
    let clock = Clock::get()?;
    {
        let mut ps = ctx.accounts.pool_state.load_mut()?;
        ps.cumulative_volume_in[in_idx] = ps.cumulative_volume_in[in_idx]
            .saturating_add(in_amount);
        ps.cumulative_volume_out[out_idx] = ps.cumulative_volume_out[out_idx]
            .saturating_add(gross_out);
    }

    // Emit swap event
    emit!(SwapEvent {
        pool_id: pool_config.pool_id,
        input_asset_index,
        output_asset_index,
        in_amount,
        out_amount: net_out,
        fee_amount,
        slot: clock.slot,
        timestamp: clock.unix_timestamp,
    });

    Ok(())
}

/// Execute a swap with exact output amount.
///
/// The user requests exactly `out_amount` tokens of asset `output_asset_index`
/// and provides at most `max_in_amount` tokens of asset `input_asset_index`.
pub fn swap_exact_out(
    ctx: Context<Swap>,
    input_asset_index: u8,
    output_asset_index: u8,
    out_amount: u64,
    max_in_amount: u64,
) -> Result<()> {
    let pool_config = &ctx.accounts.pool_config;

    // Authorization & state checks
    require!(
        ctx.accounts.signer.key() == pool_config.trader,
        K2Error::Unauthorized
    );

    let (is_active, is_frozen) = {
        let ps = ctx.accounts.pool_state.load()?;
        (ps.is_active != 0, ps.is_frozen != 0)
    };
    require!(is_active, K2Error::PoolInactive);
    require!(!is_frozen, K2Error::PoolFrozen);

    // Validate asset indices
    let num_assets = pool_config.assets.len();
    let in_idx = input_asset_index as usize;
    let out_idx = output_asset_index as usize;
    require!(in_idx < num_assets, K2Error::InvalidAssetIndex);
    require!(out_idx < num_assets, K2Error::InvalidAssetIndex);
    require!(in_idx != out_idx, K2Error::InvalidAssetIndex);

    let asset_in = &pool_config.assets[in_idx];
    let asset_out = &pool_config.assets[out_idx];

    // Verify vaults match config
    require!(
        ctx.accounts.vault_in.key() == asset_in.vault,
        K2Error::InvalidMint
    );
    require!(
        ctx.accounts.vault_out.key() == asset_out.vault,
        K2Error::InvalidMint
    );

    // Validate mints
    require!(
        ctx.accounts.user_token_in.mint == asset_in.mint,
        K2Error::InvalidMint
    );
    require!(
        ctx.accounts.user_token_out.mint == asset_out.mint,
        K2Error::InvalidMint
    );

    require!(out_amount > 0, K2Error::ZeroAmount);

    // Read vault balances
    let x_in = ctx.accounts.vault_in.amount as u128;
    let x_out = ctx.accounts.vault_out.amount as u128;

    // Compute virtual balances and effective fee rate
    let (alpha_in, alpha_out, effective_fee_bps) = {
        let ps = ctx.accounts.pool_state.load()?;
        let dynamic = ps.dynamic_fee_bps();
        let fee = if dynamic > 0 { dynamic } else { pool_config.fee_rate_bps };
        (ps.alphas[in_idx], ps.alphas[out_idx], fee)
    };

    let y_in = x_in
        .checked_add(alpha_in)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let y_out = x_out
        .checked_add(alpha_out)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // Calculate required gross input (before fee).
    // net_out = gross_out * (10000 - fee_bps) / 10000
    // gross_out = ceil(out_amount * 10000 / (10000 - fee_bps))
    let fee_bps = effective_fee_bps as u64;
    let gross_out = if fee_bps == 0 {
        out_amount
    } else {
        let denom = 10_000u64
            .checked_sub(fee_bps)
            .ok_or(K2Error::ArithmeticOverflow)?;
        (out_amount as u128)
            .checked_mul(10_000u128)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_add(denom as u128 - 1) // ceiling division
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(denom as u128)
            .ok_or(K2Error::ArithmeticOverflow)? as u64
    };

    let fee_amount = gross_out
        .checked_sub(out_amount)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // Calculate required input using WGMM exact-out formula
    let required_in = math::calculate_swap_exact_out(
        y_in,
        y_out,
        asset_in.weight,
        asset_out.weight,
        gross_out,
    )?;

    // Slippage check
    require!(required_in <= max_in_amount, K2Error::SlippageExceeded);

    // Trade size check
    require!(required_in <= asset_in.max_single_trade, K2Error::ExceedsMaxTrade);

    // Liquidity check
    let vault_out_balance = ctx.accounts.vault_out.amount;
    require!(
        vault_out_balance >= gross_out,
        K2Error::InsufficientLiquidity
    );
    require!(
        vault_out_balance - gross_out >= asset_out.min_balance,
        K2Error::InsufficientLiquidity
    );

    // Execute CPI: user_token_in -> vault_in
    token::transfer(
        CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.user_token_in.to_account_info(),
                to: ctx.accounts.vault_in.to_account_info(),
                authority: ctx.accounts.signer.to_account_info(),
            },
        ),
        required_in,
    )?;

    // Build pool_config PDA signer seeds
    let pool_id_bytes = pool_config.pool_id.to_le_bytes();
    let config_bump = pool_config.bump;
    let signer_seeds: &[&[&[u8]]] = &[&[
        b"pool_config",
        pool_id_bytes.as_ref(),
        &[config_bump],
    ]];

    // Execute CPI: vault_out -> user_token_out
    token::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_out.to_account_info(),
                to: ctx.accounts.user_token_out.to_account_info(),
                authority: ctx.accounts.pool_config.to_account_info(),
            },
            signer_seeds,
        ),
        out_amount,
    )?;

    // Execute CPI: vault_out -> fee_account
    if fee_amount > 0 {
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.vault_out.to_account_info(),
                    to: ctx.accounts.fee_account.to_account_info(),
                    authority: ctx.accounts.pool_config.to_account_info(),
                },
                signer_seeds,
            ),
            fee_amount,
        )?;
    }

    // Update cumulative volumes
    let clock = Clock::get()?;
    {
        let mut ps = ctx.accounts.pool_state.load_mut()?;
        ps.cumulative_volume_in[in_idx] = ps.cumulative_volume_in[in_idx]
            .saturating_add(required_in);
        ps.cumulative_volume_out[out_idx] = ps.cumulative_volume_out[out_idx]
            .saturating_add(gross_out);
    }

    // Emit swap event
    emit!(SwapEvent {
        pool_id: pool_config.pool_id,
        input_asset_index,
        output_asset_index,
        in_amount: required_in,
        out_amount,
        fee_amount,
        slot: clock.slot,
        timestamp: clock.unix_timestamp,
    });

    Ok(())
}
