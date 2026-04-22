use crate::errors::K2Error;
use crate::events::FundsEvent;
use crate::state::{PoolConfig, PoolState};
use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

/// Accounts for fund management instructions.
///
/// The `pool_config` PDA acts as the vault authority for outbound transfers.
#[derive(Accounts)]
pub struct ManageFunds<'info> {
    /// Must be the pool admin
    #[account(mut)]
    pub admin: Signer<'info>,

    /// Pool static config — also acts as vault authority PDA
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

    /// Admin's source/destination token account
    #[account(mut)]
    pub admin_token_account: Account<'info, TokenAccount>,

    /// Pool vault for the target asset
    #[account(mut)]
    pub vault: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
}

/// Add tokens to a vault from the admin account.
///
/// Adjusts alpha proportionally to preserve the current mid-price:
///   alpha_new = alpha_old * x_new / x_old
///
/// If alpha_old == 0 or x_old == 0, the alpha is left at 0.
pub fn add_funds(
    ctx: Context<ManageFunds>,
    asset_index: u8,
    amount: u64,
) -> Result<()> {
    let pool_config = &ctx.accounts.pool_config;

    require!(
        ctx.accounts.admin.key() == pool_config.admin,
        K2Error::Unauthorized
    );
    require!(amount > 0, K2Error::ZeroAmount);

    let idx = asset_index as usize;
    require!(idx < pool_config.assets.len(), K2Error::InvalidAssetIndex);

    let asset = &pool_config.assets[idx];
    require!(
        ctx.accounts.vault.key() == asset.vault,
        K2Error::InvalidMint
    );
    require!(
        ctx.accounts.admin_token_account.mint == asset.mint,
        K2Error::InvalidMint
    );

    // Record pre-transfer vault balance
    let x_old = ctx.accounts.vault.amount as u128;
    let x_new = x_old
        .checked_add(amount as u128)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // Transfer tokens from admin to vault (admin signs directly)
    token::transfer(
        CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.admin_token_account.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
                authority: ctx.accounts.admin.to_account_info(),
            },
        ),
        amount,
    )?;

    // Adjust alpha to preserve mid-price: alpha_new = alpha_old * x_new / x_old
    {
        let mut ps = ctx.accounts.pool_state.load_mut()?;
        let alpha_old = ps.alphas[idx];

        if alpha_old > 0 && x_old > 0 {
            let alpha_new = alpha_old
                .checked_mul(x_new)
                .ok_or(K2Error::ArithmeticOverflow)?
                .checked_div(x_old)
                .ok_or(K2Error::ArithmeticOverflow)?;
            ps.alphas[idx] = alpha_new;
        }
        // alpha_old == 0: virtual balance is just x, no adjustment needed
    }

    let clock = Clock::get()?;
    emit!(FundsEvent {
        pool_id: pool_config.pool_id,
        asset_index,
        amount,
        is_add: true,
        slot: clock.slot,
    });

    Ok(())
}

/// Remove tokens from a vault to the admin account.
///
/// Adjusts alpha proportionally: alpha_new = alpha_old * x_new / x_old
///
/// Respects the asset's min_balance constraint.
pub fn remove_funds(
    ctx: Context<ManageFunds>,
    asset_index: u8,
    amount: u64,
) -> Result<()> {
    let pool_config = &ctx.accounts.pool_config;

    require!(
        ctx.accounts.admin.key() == pool_config.admin,
        K2Error::Unauthorized
    );
    require!(amount > 0, K2Error::ZeroAmount);

    let idx = asset_index as usize;
    require!(idx < pool_config.assets.len(), K2Error::InvalidAssetIndex);

    let asset = &pool_config.assets[idx];
    require!(
        ctx.accounts.vault.key() == asset.vault,
        K2Error::InvalidMint
    );
    require!(
        ctx.accounts.admin_token_account.mint == asset.mint,
        K2Error::InvalidMint
    );

    // Enforce min_balance
    let vault_balance = ctx.accounts.vault.amount;
    require!(vault_balance >= amount, K2Error::InsufficientLiquidity);
    require!(
        vault_balance - amount >= asset.min_balance,
        K2Error::InsufficientLiquidity
    );

    let x_old = vault_balance as u128;
    let x_new = x_old
        .checked_sub(amount as u128)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // Build pool_config PDA signer seeds (vault authority)
    let pool_id_bytes = pool_config.pool_id.to_le_bytes();
    let config_bump = pool_config.bump;
    let signer_seeds: &[&[&[u8]]] = &[&[
        b"pool_config",
        pool_id_bytes.as_ref(),
        &[config_bump],
    ]];

    // Transfer tokens from vault to admin (pool_config PDA signs)
    token::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.admin_token_account.to_account_info(),
                authority: ctx.accounts.pool_config.to_account_info(),
            },
            signer_seeds,
        ),
        amount,
    )?;

    // Adjust alpha proportionally
    {
        let mut ps = ctx.accounts.pool_state.load_mut()?;
        let alpha_old = ps.alphas[idx];

        if alpha_old > 0 && x_old > 0 {
            let alpha_new = alpha_old
                .checked_mul(x_new)
                .ok_or(K2Error::ArithmeticOverflow)?
                .checked_div(x_old)
                .ok_or(K2Error::ArithmeticOverflow)?;
            ps.alphas[idx] = alpha_new;
        }
    }

    let clock = Clock::get()?;
    emit!(FundsEvent {
        pool_id: pool_config.pool_id,
        asset_index,
        amount,
        is_add: false,
        slot: clock.slot,
    });

    Ok(())
}
