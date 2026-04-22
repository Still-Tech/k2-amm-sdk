use solana_sdk::pubkey::Pubkey;

use crate::K2_CORE_PROGRAM_ID;

/// Derive the `PoolConfig` PDA for the given pool ID.
///
/// Seeds: `["pool_config", pool_id.to_le_bytes()]`
pub fn find_pool_config_pda(pool_id: u64) -> (Pubkey, u8) {
    let pool_id_bytes = pool_id.to_le_bytes();
    Pubkey::find_program_address(
        &[b"pool_config", &pool_id_bytes],
        &K2_CORE_PROGRAM_ID,
    )
}

/// Derive the `PoolState` PDA for the given `PoolConfig` public key.
///
/// Seeds: `["pool_state", pool_config.key()]`
pub fn find_pool_state_pda(pool_config: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[b"pool_state", pool_config.as_ref()],
        &K2_CORE_PROGRAM_ID,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smoke-test: both helpers must return a valid (non-default) pubkey and a
    /// bump in [0, 255].
    #[test]
    fn test_find_pool_config_pda_smoke() {
        let (addr, bump) = find_pool_config_pda(1);
        assert_ne!(addr, Pubkey::default());
        assert!(bump <= 255);
    }

    #[test]
    fn test_find_pool_state_pda_smoke() {
        let (config_addr, _) = find_pool_config_pda(1);
        let (state_addr, bump) = find_pool_state_pda(&config_addr);
        assert_ne!(state_addr, Pubkey::default());
        assert!(bump <= 255);
    }

    /// Different pool IDs must produce different PDAs.
    #[test]
    fn test_unique_pdas() {
        let (addr1, _) = find_pool_config_pda(1);
        let (addr2, _) = find_pool_config_pda(2);
        assert_ne!(addr1, addr2);
    }
}
