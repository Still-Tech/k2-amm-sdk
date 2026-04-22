use anchor_lang::prelude::*;

#[error_code]
pub enum K2Error {
    #[msg("Pool is not active")]
    PoolInactive,
    #[msg("Pool is frozen")]
    PoolFrozen,
    #[msg("Unauthorized")]
    Unauthorized,
    #[msg("Slippage exceeded")]
    SlippageExceeded,
    #[msg("Insufficient liquidity")]
    InsufficientLiquidity,
    #[msg("Exceeds maximum single trade size")]
    ExceedsMaxTrade,
    #[msg("Invalid asset index")]
    InvalidAssetIndex,
    #[msg("Invalid weight")]
    InvalidWeight,
    #[msg("Arithmetic overflow")]
    ArithmeticOverflow,
    #[msg("Invalid alpha value")]
    InvalidAlpha,
    #[msg("Stale oracle data")]
    StaleOracle,
    #[msg("Invalid fee rate")]
    InvalidFeeRate,
    #[msg("Invalid pool ID")]
    InvalidPoolId,
    #[msg("Too many assets")]
    TooManyAssets,
    #[msg("Zero amount")]
    ZeroAmount,
    #[msg("Invalid mint")]
    InvalidMint,
}
