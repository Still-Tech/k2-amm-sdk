use anchor_lang::prelude::*;

pub mod errors;
pub mod events;
pub mod instructions;
pub mod math;
pub mod state;

use instructions::*;

declare_id!("7LuEiMHNiYu6WhDts32rJkYPHycmgLcqFmqjkAn4tAHb");

#[program]
pub mod k2_core {
    use super::*;

    // =========================================================================
    // Pool Initialization
    // =========================================================================

    /// Initialize a new dark-pool market making pool with up to 20 assets.
    ///
    /// Creates both the `PoolConfig` (static configuration) and the
    /// `PoolState` (dynamic zero-copy state) PDAs.
    pub fn initialize_pool(
        ctx: Context<InitializePool>,
        params: initialize_pool::InitializePoolParams,
        emergency_authority: Pubkey,
        trader: Pubkey,
    ) -> Result<()> {
        initialize_pool::handler(ctx, params, emergency_authority, trader)
    }

    // =========================================================================
    // Swap Instructions
    // =========================================================================

    /// Swap an exact amount of input tokens for a minimum of output tokens.
    ///
    /// The caller must be the designated trader.
    /// Virtual balances y_i = x_i + alpha_i are used in the WGMM formula.
    pub fn swap_exact_in(
        ctx: Context<Swap>,
        input_asset_index: u8,
        output_asset_index: u8,
        in_amount: u64,
        min_out_amount: u64,
    ) -> Result<()> {
        swap::swap_exact_in(ctx, input_asset_index, output_asset_index, in_amount, min_out_amount)
    }

    /// Swap input tokens to receive an exact amount of output tokens.
    ///
    /// The caller must be the designated trader.
    pub fn swap_exact_out(
        ctx: Context<Swap>,
        input_asset_index: u8,
        output_asset_index: u8,
        out_amount: u64,
        max_in_amount: u64,
    ) -> Result<()> {
        swap::swap_exact_out(ctx, input_asset_index, output_asset_index, out_amount, max_in_amount)
    }

    // =========================================================================
    // State Update
    // =========================================================================

    /// Update alpha virtual balances and pool active status.
    ///
    /// Only the trader may call this. The alphas array must have 20 elements;
    /// elements beyond the configured number of assets should be 0.
    pub fn update_state(
        ctx: Context<UpdateState>,
        alphas_new: [u128; 20],
        is_active: bool,
        dynamic_fee_bps: u16,
        quote_nonce: u64,
        quote_expiry_slot: u64,
    ) -> Result<()> {
        update_state::handler(
            ctx,
            alphas_new,
            is_active,
            dynamic_fee_bps,
            quote_nonce,
            quote_expiry_slot,
        )
    }

    // =========================================================================
    // Fund Management
    // =========================================================================

    /// Deposit tokens from the admin account into a pool vault.
    ///
    /// Automatically adjusts the asset's alpha to preserve mid-price.
    pub fn add_funds(
        ctx: Context<ManageFunds>,
        asset_index: u8,
        amount: u64,
    ) -> Result<()> {
        manage_funds::add_funds(ctx, asset_index, amount)
    }

    /// Withdraw tokens from a pool vault to the admin account.
    ///
    /// Automatically adjusts alpha and enforces the min_balance constraint.
    pub fn remove_funds(
        ctx: Context<ManageFunds>,
        asset_index: u8,
        amount: u64,
    ) -> Result<()> {
        manage_funds::remove_funds(ctx, asset_index, amount)
    }

    // =========================================================================
    // Emergency Controls
    // =========================================================================

    /// Immediately freeze the pool, halting all swaps.
    ///
    /// Can be called by either the `emergency_authority` or the `admin`.
    pub fn emergency_pause(ctx: Context<EmergencyPause>) -> Result<()> {
        emergency::emergency_pause(ctx)
    }

    /// Lift the emergency freeze.
    ///
    /// Only the admin may resume. The pool starts as inactive after resume;
    /// the trader must call `update_state` with `is_active = true` to restart.
    pub fn emergency_resume(ctx: Context<EmergencyResume>) -> Result<()> {
        emergency::emergency_resume(ctx)
    }

    // =========================================================================
    // Configuration Updates (admin only)
    // =========================================================================

    /// Update the swap fee rate (in basis points).
    pub fn update_fee_rate(ctx: Context<UpdateConfig>, new_fee_rate_bps: u16) -> Result<()> {
        update_config::update_fee_rate(ctx, new_fee_rate_bps)
    }

    /// Update the account that receives collected fees.
    pub fn update_fee_destination(
        ctx: Context<UpdateConfig>,
        new_fee_destination: Pubkey,
    ) -> Result<()> {
        update_config::update_fee_destination(ctx, new_fee_destination)
    }

    /// Update the price oracle for a specific asset.
    pub fn update_oracle(
        ctx: Context<UpdateConfig>,
        asset_index: u8,
        new_oracle: Pubkey,
    ) -> Result<()> {
        update_config::update_oracle(ctx, asset_index, new_oracle)
    }

    /// Update the trader keypair.
    pub fn update_trader(ctx: Context<UpdateConfig>, new_trader: Pubkey) -> Result<()> {
        update_config::update_trader(ctx, new_trader)
    }

    /// Update the emergency authority keypair.
    pub fn update_emergency_authority(
        ctx: Context<UpdateConfig>,
        new_emergency_authority: Pubkey,
    ) -> Result<()> {
        update_config::update_emergency_authority(ctx, new_emergency_authority)
    }

    /// Transfer admin ownership to a new keypair.
    pub fn update_admin(ctx: Context<UpdateConfig>, new_admin: Pubkey) -> Result<()> {
        update_config::update_admin(ctx, new_admin)
    }

    /// Update minimum balance and maximum single-trade limits for an asset.
    pub fn update_asset_limits(
        ctx: Context<UpdateConfig>,
        asset_index: u8,
        new_min_balance: u64,
        new_max_single_trade: u64,
    ) -> Result<()> {
        update_config::update_asset_limits(ctx, asset_index, new_min_balance, new_max_single_trade)
    }
}
