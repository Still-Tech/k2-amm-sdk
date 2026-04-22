use anchor_lang::prelude::*;

/// Pool dynamic state account (zero-copy for efficient on-chain reads).
///
/// PDA Seeds: ["pool_state", pool_config.key()]
///
/// All fields use primitive types that satisfy `bytemuck::Pod + bytemuck::Zeroable`
/// (required by Anchor's zero_copy derive).
///
/// Boolean flags are stored as `u8` (0 = false, 1 = true) because `bool` is
/// not `bytemuck::Pod`.
///
/// Alpha values are stored in token smallest units (lamports / USDC atoms).
/// Using u128 to accommodate large virtual balances without overflow.
///
/// Memory layout (repr(C), all offsets from struct start):
///   0..32   config: Pubkey           (32 bytes, align 1)
///  32..33   is_active: u8            (1 byte)
///  33..34   is_frozen: u8            (1 byte)
///  34..35   bump: u8                 (1 byte)
///  35..37   dynamic_fee_bps_le: [u8;2](2 bytes LE, off-chain dynamic fee pushed by bot)
///  37..48   _padding: [u8; 11]       (11 bytes, brings us to offset 48 = 16-byte aligned)
///  48..368  alphas: [u128; 20]       (320 bytes, align 16)
/// 368..376  last_updated_slot        (8 bytes, align 8)
/// 376..384  last_updated_unix        (8 bytes, align 8)
/// 384..544  cumulative_volume_in     (160 bytes, align 8)
/// 544..704  cumulative_volume_out    (160 bytes, align 8)
/// 704..712  quote_nonce              (8 bytes, align 8)
/// 712..720  quote_expiry_slot        (8 bytes, align 8)
/// Total: 720 bytes
#[account(zero_copy)]
#[repr(C)]
pub struct PoolState {
    /// Reference to the associated PoolConfig PDA
    pub config: Pubkey,
    /// 1 if pool is active (accepting swaps), 0 otherwise
    pub is_active: u8,
    /// 1 if pool is frozen (emergency halt), 0 otherwise
    pub is_frozen: u8,
    /// PDA bump seed
    pub bump: u8,
    /// Dynamic fee rate in basis points (little-endian [u8; 2] to avoid alignment padding).
    /// Stored as two bytes; use `dynamic_fee_bps()` / `set_dynamic_fee_bps()` helpers.
    /// If > 0, swap instructions use this instead of PoolConfig.fee_rate_bps.
    /// If 0, falls back to the static fee in PoolConfig.
    pub dynamic_fee_bps_le: [u8; 2],
    /// Padding to align `alphas` to 16-byte boundary (offset 48 from struct start).
    /// Bytes 37..48 = 11 bytes of padding.
    pub _padding: [u8; 11],
    /// Virtual balance offsets per asset, in token smallest units.
    /// Virtual balance = real vault balance + alpha.
    /// Array sized for max 20 assets; unused slots are 0.
    pub alphas: [u128; 20],
    /// Solana slot of the last state update
    pub last_updated_slot: u64,
    /// Unix timestamp of the last state update
    pub last_updated_unix: i64,
    /// Cumulative input volume per asset (in token smallest units)
    pub cumulative_volume_in: [u64; 20],
    /// Cumulative output volume per asset (in token smallest units)
    pub cumulative_volume_out: [u64; 20],
    /// Monotonic nonce set by trader on each `update_state` (off-chain / Metis freshness).
    pub quote_nonce: u64,
    /// Quote invalid after this slot (exclusive). `0` means no expiry check on-chain.
    pub quote_expiry_slot: u64,
}

impl PoolState {
    /// Account space: discriminator (8) + struct size
    pub const LEN: usize = 8 + std::mem::size_of::<PoolState>();

    /// Returns true if the pool is active.
    #[inline]
    pub fn active(&self) -> bool {
        self.is_active != 0
    }

    /// Returns true if the pool is frozen.
    #[inline]
    pub fn frozen(&self) -> bool {
        self.is_frozen != 0
    }

    /// Read the dynamic fee rate in basis points.
    #[inline]
    pub fn dynamic_fee_bps(&self) -> u16 {
        u16::from_le_bytes(self.dynamic_fee_bps_le)
    }

    /// Write the dynamic fee rate in basis points.
    #[inline]
    pub fn set_dynamic_fee_bps(&mut self, bps: u16) {
        self.dynamic_fee_bps_le = bps.to_le_bytes();
    }
}
