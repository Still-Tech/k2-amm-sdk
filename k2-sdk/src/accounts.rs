use anchor_lang::prelude::*;
use serde::{Deserialize, Serialize};

// -------------------------------------------------------------------------
// AssetInfo
// -------------------------------------------------------------------------

/// Per-asset configuration stored inside `PoolConfig`.
///
/// Mirrors `programs/k2-core/src/state/pool_config.rs::AssetInfo`.
#[derive(
    Debug, Clone, PartialEq, Serialize, Deserialize, AnchorSerialize, AnchorDeserialize,
)]
pub struct AssetInfo {
    /// SPL token mint address.
    pub mint: Pubkey,
    /// Token vault PDA that holds the pool's tokens for this asset.
    pub vault: Pubkey,
    /// Normalised weight in WEIGHT_SCALE units (1 × 10⁹ = 1.0).
    /// E.g., 500_000_000 = 0.5 (50 % weight in a two-asset pool).
    pub weight: u64,
    /// Price oracle account (e.g. Pyth).  May be `Pubkey::default()` if unused.
    pub oracle: Pubkey,
    /// Token decimals (e.g. 9 for SOL, 6 for USDC).
    pub decimals: u8,
    /// Minimum vault balance that must remain after any withdrawal or swap.
    pub min_balance: u64,
    /// Maximum token amount permitted in a single swap.
    pub max_single_trade: u64,
}

impl AssetInfo {
    /// Byte length of one serialised `AssetInfo` (matches the on-chain constant).
    pub const LEN: usize =
        32 + // mint
        32 + // vault
         8 + // weight
        32 + // oracle
         1 + // decimals
         8 + // min_balance
         8;  // max_single_trade  → 121 bytes
}

// -------------------------------------------------------------------------
// PoolConfig
// -------------------------------------------------------------------------

/// Static pool configuration.
///
/// PDA seeds: `["pool_config", pool_id.to_le_bytes()]`
///
/// Mirrors `programs/k2-core/src/state/pool_config.rs::PoolConfig`.
/// The `#[account]` macro generates `AccountDeserialize` / `AccountSerialize`
/// which include the 8-byte Anchor discriminator.
#[account]
#[derive(Debug)]
pub struct PoolConfig {
    /// Admin keypair (authorised for fund management and config updates).
    pub admin: Pubkey,
    /// Emergency authority (authorised for pause / freeze).
    pub emergency_authority: Pubkey,
    /// Trader keypair (authorised for swaps and state updates).
    pub trader: Pubkey,
    /// Unique numeric pool identifier.
    pub pool_id: u64,
    /// PDA bump seed.
    pub bump: u8,
    /// Swap fee in basis points (e.g. 30 = 0.30 %).
    pub fee_rate_bps: u16,
    /// Destination account for collected swap fees.
    pub fee_destination: Pubkey,
    /// Unix timestamp at pool creation.
    pub created_at: i64,
    /// Asset configurations (up to 20 assets).
    pub assets: Vec<AssetInfo>,
}

impl PoolConfig {
    /// Maximum number of assets in a single pool.
    pub const MAX_ASSETS: usize = 20;

    /// Required account space for a pool with `num_assets` assets.
    pub fn space(num_assets: usize) -> usize {
        8 +                          // Anchor discriminator
        32 +                         // admin
        32 +                         // emergency_authority
        32 +                         // trader
         8 +                         // pool_id
         1 +                         // bump
         2 +                         // fee_rate_bps
        32 +                         // fee_destination
         8 +                         // created_at
         4 +                         // Vec length prefix
        num_assets * AssetInfo::LEN
    }
}

// -------------------------------------------------------------------------
// PoolState
// -------------------------------------------------------------------------

/// Dynamic pool state (zero-copy on-chain, plain struct off-chain).
///
/// PDA seeds: `["pool_state", pool_config.key()]`
///
/// On-chain this is a `#[account(zero_copy)] #[repr(C)]` struct.  Off-chain
/// we deserialise directly from the raw account bytes using
/// `PoolState::deserialize_from_bytes`.
#[derive(Debug, Clone)]
pub struct PoolState {
    /// Reference to the associated `PoolConfig` PDA.
    pub config: Pubkey,
    /// `true` if the pool is accepting swaps.
    pub is_active: bool,
    /// `true` if the pool is frozen (emergency halt).
    pub is_frozen: bool,
    /// PDA bump seed.
    pub bump: u8,
    /// Dynamic fee rate in basis points, pushed by the off-chain bot.
    /// If > 0, swap instructions use this instead of PoolConfig.fee_rate_bps.
    pub dynamic_fee_bps: u16,
    /// Virtual balance offsets per asset (token smallest units).
    /// Virtual balance = real vault balance + alpha.
    /// Unused slots are 0.
    pub alphas: [u128; 20],
    /// Solana slot of the last state update.
    pub last_updated_slot: u64,
    /// Unix timestamp of the last state update.
    pub last_updated_unix: i64,
    /// Cumulative input volume per asset (token smallest units).
    pub cumulative_volume_in: [u64; 20],
    /// Cumulative output volume per asset (token smallest units).
    pub cumulative_volume_out: [u64; 20],
    /// Quote refresh nonce (trader-written).
    pub quote_nonce: u64,
    /// Quote expiry slot; `0` = no slot-based expiry.
    pub quote_expiry_slot: u64,
}

impl PoolState {
    /// Deserialise a `PoolState` from raw account bytes.
    ///
    /// The on-chain layout is:
    /// ```text
    /// [0..8]   — Anchor discriminator (skipped)
    /// [8..]    — zero-copy #[repr(C)] struct fields in declaration order:
    ///              config                : [u8; 32]      offset  0..32
    ///              is_active             : u8             offset 32
    ///              is_frozen             : u8             offset 33
    ///              bump                  : u8             offset 34
    ///              dynamic_fee_bps_le    : [u8; 2]        offset 35..37
    ///              _padding              : [u8; 11]       offset 37..48
    ///              alphas                : [u128; 20]     offset 48..368
    ///              last_updated_slot     : u64            offset 368..376
    ///              last_updated_unix     : i64            offset 376..384
    ///              cumulative_volume_in  : [u64; 20]      offset 384..544
    ///              cumulative_volume_out : [u64; 20]      offset 544..704
    ///              quote_nonce           : u64            offset 704..712
    ///              quote_expiry_slot     : u64            offset 712..720
    /// ```
    pub fn deserialize_from_bytes(data: &[u8]) -> anyhow::Result<Self> {
        if data.len() < 8 {
            return Err(anyhow::anyhow!(
                "Data too short ({} bytes); expected at least 8-byte discriminator",
                data.len()
            ));
        }
        let data = &data[8..]; // skip discriminator

        let mut offset = 0usize;

        let config = read_pubkey(data, &mut offset)?;
        let is_active = read_bool(data, &mut offset)?;
        let is_frozen = read_bool(data, &mut offset)?;
        let bump = read_u8(data, &mut offset)?;
        // dynamic_fee_bps_le: [u8; 2] (little-endian u16)
        let dynamic_fee_bps = read_u16(data, &mut offset)?;
        // _padding: [u8; 11]
        read_skip(data, &mut offset, 11)?;

        let mut alphas = [0u128; 20];
        for a in alphas.iter_mut() {
            *a = read_u128(data, &mut offset)?;
        }

        let last_updated_slot = read_u64(data, &mut offset)?;
        let last_updated_unix = read_i64(data, &mut offset)?;

        let mut cumulative_volume_in = [0u64; 20];
        for v in cumulative_volume_in.iter_mut() {
            *v = read_u64(data, &mut offset)?;
        }

        let mut cumulative_volume_out = [0u64; 20];
        for v in cumulative_volume_out.iter_mut() {
            *v = read_u64(data, &mut offset)?;
        }

        let quote_nonce = read_u64(data, &mut offset)?;
        let quote_expiry_slot = read_u64(data, &mut offset)?;

        Ok(Self {
            config,
            is_active,
            is_frozen,
            bump,
            dynamic_fee_bps,
            alphas,
            last_updated_slot,
            last_updated_unix,
            cumulative_volume_in,
            cumulative_volume_out,
            quote_nonce,
            quote_expiry_slot,
        })
    }
}

// -------------------------------------------------------------------------
// Private byte-reading helpers
// -------------------------------------------------------------------------

fn read_pubkey(data: &[u8], offset: &mut usize) -> anyhow::Result<Pubkey> {
    const LEN: usize = 32;
    if *offset + LEN > data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow reading Pubkey at offset {}",
            offset
        ));
    }
    let bytes: [u8; LEN] = data[*offset..*offset + LEN]
        .try_into()
        .expect("slice length is exactly 32");
    *offset += LEN;
    Ok(Pubkey::from(bytes))
}

fn read_bool(data: &[u8], offset: &mut usize) -> anyhow::Result<bool> {
    if *offset >= data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow reading bool at offset {}",
            offset
        ));
    }
    let val = data[*offset] != 0;
    *offset += 1;
    Ok(val)
}

fn read_u8(data: &[u8], offset: &mut usize) -> anyhow::Result<u8> {
    if *offset >= data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow reading u8 at offset {}",
            offset
        ));
    }
    let val = data[*offset];
    *offset += 1;
    Ok(val)
}

fn read_u16(data: &[u8], offset: &mut usize) -> anyhow::Result<u16> {
    const LEN: usize = 2;
    if *offset + LEN > data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow reading u16 at offset {}",
            offset
        ));
    }
    let val = u16::from_le_bytes(
        data[*offset..*offset + LEN]
            .try_into()
            .expect("slice length is exactly 2"),
    );
    *offset += LEN;
    Ok(val)
}

fn read_u64(data: &[u8], offset: &mut usize) -> anyhow::Result<u64> {
    const LEN: usize = 8;
    if *offset + LEN > data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow reading u64 at offset {}",
            offset
        ));
    }
    let val = u64::from_le_bytes(
        data[*offset..*offset + LEN]
            .try_into()
            .expect("slice length is exactly 8"),
    );
    *offset += LEN;
    Ok(val)
}

fn read_i64(data: &[u8], offset: &mut usize) -> anyhow::Result<i64> {
    const LEN: usize = 8;
    if *offset + LEN > data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow reading i64 at offset {}",
            offset
        ));
    }
    let val = i64::from_le_bytes(
        data[*offset..*offset + LEN]
            .try_into()
            .expect("slice length is exactly 8"),
    );
    *offset += LEN;
    Ok(val)
}

fn read_u128(data: &[u8], offset: &mut usize) -> anyhow::Result<u128> {
    const LEN: usize = 16;
    if *offset + LEN > data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow reading u128 at offset {}",
            offset
        ));
    }
    let val = u128::from_le_bytes(
        data[*offset..*offset + LEN]
            .try_into()
            .expect("slice length is exactly 16"),
    );
    *offset += LEN;
    Ok(val)
}

fn read_skip(data: &[u8], offset: &mut usize, n: usize) -> anyhow::Result<()> {
    if *offset + n > data.len() {
        return Err(anyhow::anyhow!(
            "Buffer underflow skipping {} bytes at offset {}",
            n,
            offset
        ));
    }
    *offset += n;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round-trip test for `PoolState::deserialize_from_bytes`.
    ///
    /// We manually encode a `PoolState` in its zero-copy layout (with an 8-byte
    /// discriminator prefix) and verify that the deserialiser recovers all fields
    /// correctly.
    #[test]
    fn test_pool_state_roundtrip() {
        // Build raw bytes: 8-byte discriminator + fields.
        let mut buf: Vec<u8> = vec![0xAA; 8]; // dummy discriminator

        // config: 32 zero bytes
        buf.extend_from_slice(&[0u8; 32]);
        // is_active = true
        buf.push(1u8);
        // is_frozen = false
        buf.push(0u8);
        // bump = 255
        buf.push(255u8);
        // dynamic_fee_bps_le: 42 BPS
        buf.extend_from_slice(&42u16.to_le_bytes());
        // _padding: 11 bytes
        buf.extend_from_slice(&[0u8; 11]);
        // alphas: 20 × 16 bytes  (all 1 for alpha[0], rest 0)
        buf.extend_from_slice(&1u128.to_le_bytes());
        for _ in 1..20 {
            buf.extend_from_slice(&0u128.to_le_bytes());
        }
        // last_updated_slot
        buf.extend_from_slice(&42u64.to_le_bytes());
        // last_updated_unix
        buf.extend_from_slice(&(-1i64).to_le_bytes());
        // cumulative_volume_in: 20 × 8 bytes
        for _ in 0..20 {
            buf.extend_from_slice(&100u64.to_le_bytes());
        }
        // cumulative_volume_out: 20 × 8 bytes
        for _ in 0..20 {
            buf.extend_from_slice(&50u64.to_le_bytes());
        }
        // quote_nonce, quote_expiry_slot
        buf.extend_from_slice(&7u64.to_le_bytes());
        buf.extend_from_slice(&99u64.to_le_bytes());

        let state = PoolState::deserialize_from_bytes(&buf).expect("deserialize should succeed");

        assert_eq!(state.config, Pubkey::default());
        assert!(state.is_active);
        assert!(!state.is_frozen);
        assert_eq!(state.bump, 255);
        assert_eq!(state.dynamic_fee_bps, 42);
        assert_eq!(state.alphas[0], 1u128);
        assert_eq!(state.alphas[1], 0u128);
        assert_eq!(state.last_updated_slot, 42u64);
        assert_eq!(state.last_updated_unix, -1i64);
        assert_eq!(state.cumulative_volume_in[0], 100u64);
        assert_eq!(state.cumulative_volume_out[19], 50u64);
        assert_eq!(state.quote_nonce, 7u64);
        assert_eq!(state.quote_expiry_slot, 99u64);
    }

    #[test]
    fn test_pool_state_too_short() {
        let buf = vec![0u8; 4]; // less than 8 bytes
        assert!(PoolState::deserialize_from_bytes(&buf).is_err());
    }
}
