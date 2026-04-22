//! Types aligned with how [`crate::K2Amm`] quotes and builds swap metas.
//!
//! Metis / Jupiter routing uses [`jupiter_amm_interface::Amm`] — see
//! [`crate::jupiter_amm::K2JupiterAmm`] and [`crate::jupiter_amm::amm_factory`].
//! This module keeps `QuoteParams`, `SwapParams`, etc. on `solana_sdk::Pubkey` so
//! `K2Amm` stays free of split `solana-pubkey` types; the Jupiter wrapper converts
//! at the boundary.

use solana_sdk::pubkey::Pubkey;

// -------------------------------------------------------------------------
// Quote types
// -------------------------------------------------------------------------

/// Parameters for a price quote request.
#[derive(Debug, Clone)]
pub struct QuoteParams {
    /// Amount of tokens to swap (input for `ExactIn`, output for `ExactOut`).
    pub amount: u64,
    /// Mint of the token being sold (input side).
    pub input_mint: Pubkey,
    /// Mint of the token being bought (output side).
    pub output_mint: Pubkey,
    /// Whether `amount` refers to the input or output side.
    pub swap_mode: SwapMode,
    /// Current slot for `quote_expiry_slot` checks (from `AmmContext` when wired to Metis).
    pub current_slot: Option<u64>,
}

/// Determines which side of the swap the `amount` is fixed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwapMode {
    /// The caller provides exactly `amount` input tokens.
    ExactIn,
    /// The caller wants exactly `amount` output tokens.
    ExactOut,
}

/// Result of a price quote.
#[derive(Debug, Clone)]
pub struct Quote {
    /// `true` when the pool cannot satisfy the requested amount.
    pub not_enough_liquidity: bool,
    /// Minimum input amount (only set for `ExactOut` quotes).
    pub min_in_amount: Option<u64>,
    /// Minimum output amount (only set for `ExactIn` quotes).
    pub min_out_amount: Option<u64>,
    /// Actual input amount used in this quote.
    pub in_amount: u64,
    /// Actual output amount computed for this quote.
    pub out_amount: u64,
    /// Fee deducted from the output (denominated in `fee_mint`).
    pub fee_amount: u64,
    /// Mint in which the fee is charged (typically the output mint).
    pub fee_mint: Pubkey,
    /// Total fee as a percentage (e.g. 0.30 for 30 BPS).
    pub fee_pct: f64,
}

// -------------------------------------------------------------------------
// Swap types
// -------------------------------------------------------------------------

/// Parameters required to build a swap transaction.
#[derive(Debug, Clone)]
pub struct SwapParams {
    /// Input token amount agreed upon in the quote.
    pub in_amount: u64,
    /// Output token amount agreed upon in the quote.
    pub out_amount: u64,
    /// Mint of the source (input) token.
    pub source_mint: Pubkey,
    /// Mint of the destination (output) token.
    pub destination_mint: Pubkey,
    /// Token account that will be debited.
    pub source_token_account: Pubkey,
    /// Token account that will be credited.
    pub destination_token_account: Pubkey,
    /// Authority that signs the source-side transfer.
    pub token_transfer_authority: Pubkey,
    /// Optional open-order address (for order-book-style AMMs; unused by K2).
    pub open_order_address: Option<Pubkey>,
    /// Optional referrer mapping (mint → referrer token account).
    pub quote_mint_to_referrer: Option<std::collections::HashMap<Pubkey, Pubkey>>,
    /// Jupiter aggregator program ID (may be used for CPI authority).
    pub jupiter_program_id: Pubkey,
}

// -------------------------------------------------------------------------
// SwapAndAccountMetas
// -------------------------------------------------------------------------

/// The swap type tag and associated account metas returned by an AMM.
pub struct SwapAndAccountMetas {
    /// Discriminates the swap route type for Jupiter routing.
    pub swap: SwapType,
    /// Ordered account metas to append to the swap instruction.
    pub account_metas: Vec<solana_sdk::instruction::AccountMeta>,
}

/// Tag for the swap execution path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwapType {
    /// Standard SPL token swap (used by K2).
    Spl,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quote_fields() {
        let mint = Pubkey::new_unique();
        let q = Quote {
            not_enough_liquidity: false,
            min_in_amount: None,
            min_out_amount: Some(900_000),
            in_amount: 1_000_000,
            out_amount: 990_000,
            fee_amount: 10_000,
            fee_mint: mint,
            fee_pct: 0.30,
        };
        assert!(!q.not_enough_liquidity);
        assert_eq!(q.in_amount, 1_000_000);
        assert_eq!(q.fee_mint, mint);
    }

    #[test]
    fn test_swap_mode_equality() {
        assert_eq!(SwapMode::ExactIn, SwapMode::ExactIn);
        assert_ne!(SwapMode::ExactIn, SwapMode::ExactOut);
    }
}
