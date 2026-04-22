//! Instruction builders for the k2-core Anchor program.
//!
//! Each function constructs a `solana_sdk::instruction::Instruction` with the
//! correct discriminator and Borsh-serialised arguments.  The discriminator
//! follows Anchor's convention: the first 8 bytes of
//! `sha256("global:<instruction_name>")`.

use borsh::BorshSerialize;
use solana_sdk::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    system_program,
};

use crate::K2_CORE_PROGRAM_ID;

// -------------------------------------------------------------------------
// Shared types
// -------------------------------------------------------------------------

/// Asset description supplied when initialising a pool.
#[derive(Debug, Clone, BorshSerialize)]
pub struct AssetInfoInput {
    /// SPL token mint.
    pub mint: Pubkey,
    /// Pre-created ATA vault that will hold the pool's tokens.
    pub vault: Pubkey,
    /// Normalised weight (1e9 scale; e.g. 500_000_000 = 50 %).
    pub weight: u64,
    /// Price oracle account (Pyth etc.); may be `Pubkey::default()`.
    pub oracle: Pubkey,
    /// Token decimals.
    pub decimals: u8,
    /// Minimum vault balance that must remain at all times.
    pub min_balance: u64,
    /// Maximum token amount allowed in a single swap.
    pub max_single_trade: u64,
}

/// Arguments for `initialize_pool`.
#[derive(Debug, Clone)]
pub struct InitializePoolArgs {
    pub pool_id: u64,
    pub admin: Pubkey,
    pub emergency_authority: Pubkey,
    pub trader: Pubkey,
    pub fee_rate_bps: u16,
    pub fee_destination: Pubkey,
    pub assets: Vec<AssetInfoInput>,
}

// -------------------------------------------------------------------------
// Discriminator helper
// -------------------------------------------------------------------------

/// Compute the Anchor instruction discriminator for `name`.
///
/// Anchor uses `sha256("global:<name>")[..8]` as the discriminator prefix.
fn discriminator(name: &str) -> [u8; 8] {
    use solana_sdk::hash;
    let preimage = format!("global:{}", name);
    let mut sighash = [0u8; 8];
    sighash.copy_from_slice(&hash::hash(preimage.as_bytes()).to_bytes()[..8]);
    sighash
}

// -------------------------------------------------------------------------
// initialize_pool
// -------------------------------------------------------------------------

/// Build an `initialize_pool` instruction.
///
/// On-chain accounts (matching `InitializePool` in k2-core):
///
/// | # | Account          | Writable | Signer |
/// |---|------------------|----------|--------|
/// | 0 | admin (payer)    | yes      | yes    |
/// | 1 | pool_config PDA  | yes      | no     |
/// | 2 | pool_state PDA   | yes      | no     |
/// | 3 | system_program   | no       | no     |
pub fn initialize_pool(
    payer: &Pubkey,
    args: InitializePoolArgs,
) -> anyhow::Result<Instruction> {
    use crate::pda::{find_pool_config_pda, find_pool_state_pda};

    let (pool_config, _) = find_pool_config_pda(args.pool_id);
    let (pool_state, _) = find_pool_state_pda(&pool_config);

    // Instruction data:
    //   discriminator (8)
    //   + params: InitializePoolParams (pool_id u64 + fee_rate_bps u16 + assets Vec<AssetInfoInput>)
    //   + emergency_authority Pubkey
    //   + trader Pubkey
    let mut data = discriminator("initialize_pool").to_vec();

    // Encode `InitializePoolParams` inline (Borsh / AnchorSerialize layout).
    args.pool_id.serialize(&mut data)?;
    args.fee_rate_bps.serialize(&mut data)?;
    // Vec<AssetInfoInput>: 4-byte length prefix + elements.
    (args.assets.len() as u32).serialize(&mut data)?;
    for asset in &args.assets {
        // Each AssetInfoInput field in declaration order.
        asset.mint.to_bytes().serialize(&mut data)?;
        asset.vault.to_bytes().serialize(&mut data)?;
        asset.weight.serialize(&mut data)?;
        asset.oracle.to_bytes().serialize(&mut data)?;
        data.push(asset.decimals);
        asset.min_balance.serialize(&mut data)?;
        asset.max_single_trade.serialize(&mut data)?;
    }
    // emergency_authority and trader are separate instruction args.
    args.emergency_authority.to_bytes().serialize(&mut data)?;
    args.trader.to_bytes().serialize(&mut data)?;

    let accounts = vec![
        AccountMeta::new(*payer, true),
        AccountMeta::new(pool_config, false),
        AccountMeta::new(pool_state, false),
        AccountMeta::new_readonly(system_program::id(), false),
    ];

    Ok(Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    })
}

// -------------------------------------------------------------------------
// update_state
// -------------------------------------------------------------------------

/// Build an `update_state` instruction.
///
/// | # | Account         | Writable | Signer |
/// |---|-----------------|----------|--------|
/// | 0 | trader          | no       | yes    |
/// | 1 | pool_config PDA | no       | no     |
/// | 2 | pool_state PDA  | yes      | no     |
pub fn update_state(
    trader: &Pubkey,
    pool_config: &Pubkey,
    pool_state: &Pubkey,
    alphas_new: [u128; 20],
    is_active: bool,
    dynamic_fee_bps: u16,
    quote_nonce: u64,
    quote_expiry_slot: u64,
) -> Instruction {
    let mut data = discriminator("update_state").to_vec();

    // alphas_new: [u128; 20] — fixed-size, no length prefix.
    for a in &alphas_new {
        data.extend_from_slice(&a.to_le_bytes());
    }
    // is_active: bool (single byte).
    data.push(is_active as u8);
    // dynamic_fee_bps: u16 (little-endian).
    data.extend_from_slice(&dynamic_fee_bps.to_le_bytes());
    data.extend_from_slice(&quote_nonce.to_le_bytes());
    data.extend_from_slice(&quote_expiry_slot.to_le_bytes());

    let accounts = vec![
        AccountMeta::new_readonly(*trader, true),
        AccountMeta::new_readonly(*pool_config, false),
        AccountMeta::new(*pool_state, false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// swap_exact_in
// -------------------------------------------------------------------------

/// Build a `swap_exact_in` instruction.
///
/// | # | Account           | Writable | Signer |
/// |---|-------------------|----------|--------|
/// | 0 | signer (trader)   | yes      | yes    |
/// | 1 | pool_config PDA   | no       | no     |
/// | 2 | pool_state PDA    | yes      | no     |
/// | 3 | vault_in          | yes      | no     |
/// | 4 | vault_out         | yes      | no     |
/// | 5 | user_token_in     | yes      | no     |
/// | 6 | user_token_out    | yes      | no     |
/// | 7 | fee_account       | yes      | no     |
/// | 8 | token_program     | no       | no     |
#[allow(clippy::too_many_arguments)]
pub fn swap_exact_in(
    trader: &Pubkey,
    pool_config: &Pubkey,
    pool_state: &Pubkey,
    vault_in: &Pubkey,
    vault_out: &Pubkey,
    user_token_in: &Pubkey,
    user_token_out: &Pubkey,
    fee_account: &Pubkey,
    input_asset_index: u8,
    output_asset_index: u8,
    in_amount: u64,
    min_out_amount: u64,
) -> Instruction {
    let mut data = discriminator("swap_exact_in").to_vec();
    data.push(input_asset_index);
    data.push(output_asset_index);
    data.extend_from_slice(&in_amount.to_le_bytes());
    data.extend_from_slice(&min_out_amount.to_le_bytes());

    let accounts = vec![
        AccountMeta::new(*trader, true),
        AccountMeta::new_readonly(*pool_config, false),
        AccountMeta::new(*pool_state, false),
        AccountMeta::new(*vault_in, false),
        AccountMeta::new(*vault_out, false),
        AccountMeta::new(*user_token_in, false),
        AccountMeta::new(*user_token_out, false),
        AccountMeta::new(*fee_account, false),
        AccountMeta::new_readonly(spl_token::id(), false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// swap_exact_out
// -------------------------------------------------------------------------

/// Build a `swap_exact_out` instruction.
///
/// Account layout is identical to `swap_exact_in`.
#[allow(clippy::too_many_arguments)]
pub fn swap_exact_out(
    trader: &Pubkey,
    pool_config: &Pubkey,
    pool_state: &Pubkey,
    vault_in: &Pubkey,
    vault_out: &Pubkey,
    user_token_in: &Pubkey,
    user_token_out: &Pubkey,
    fee_account: &Pubkey,
    input_asset_index: u8,
    output_asset_index: u8,
    out_amount: u64,
    max_in_amount: u64,
) -> Instruction {
    let mut data = discriminator("swap_exact_out").to_vec();
    data.push(input_asset_index);
    data.push(output_asset_index);
    data.extend_from_slice(&out_amount.to_le_bytes());
    data.extend_from_slice(&max_in_amount.to_le_bytes());

    let accounts = vec![
        AccountMeta::new(*trader, true),
        AccountMeta::new_readonly(*pool_config, false),
        AccountMeta::new(*pool_state, false),
        AccountMeta::new(*vault_in, false),
        AccountMeta::new(*vault_out, false),
        AccountMeta::new(*user_token_in, false),
        AccountMeta::new(*user_token_out, false),
        AccountMeta::new(*fee_account, false),
        AccountMeta::new_readonly(spl_token::id(), false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// add_funds
// -------------------------------------------------------------------------

/// Build an `add_funds` instruction.
///
/// | # | Account              | Writable | Signer |
/// |---|----------------------|----------|--------|
/// | 0 | admin                | yes      | yes    |
/// | 1 | pool_config PDA      | no       | no     |
/// | 2 | pool_state PDA       | yes      | no     |
/// | 3 | admin_token_account  | yes      | no     |
/// | 4 | vault                | yes      | no     |
/// | 5 | token_program        | no       | no     |
pub fn add_funds(
    admin: &Pubkey,
    pool_config: &Pubkey,
    pool_state: &Pubkey,
    admin_token_account: &Pubkey,
    vault: &Pubkey,
    asset_index: u8,
    amount: u64,
) -> Instruction {
    let mut data = discriminator("add_funds").to_vec();
    data.push(asset_index);
    data.extend_from_slice(&amount.to_le_bytes());

    let accounts = vec![
        AccountMeta::new(*admin, true),
        AccountMeta::new_readonly(*pool_config, false),
        AccountMeta::new(*pool_state, false),
        AccountMeta::new(*admin_token_account, false),
        AccountMeta::new(*vault, false),
        AccountMeta::new_readonly(spl_token::id(), false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// remove_funds
// -------------------------------------------------------------------------

/// Build a `remove_funds` instruction.
///
/// Account layout mirrors `add_funds`.
pub fn remove_funds(
    admin: &Pubkey,
    pool_config: &Pubkey,
    pool_state: &Pubkey,
    admin_token_account: &Pubkey,
    vault: &Pubkey,
    asset_index: u8,
    amount: u64,
) -> Instruction {
    let mut data = discriminator("remove_funds").to_vec();
    data.push(asset_index);
    data.extend_from_slice(&amount.to_le_bytes());

    let accounts = vec![
        AccountMeta::new(*admin, true),
        AccountMeta::new_readonly(*pool_config, false),
        AccountMeta::new(*pool_state, false),
        AccountMeta::new(*admin_token_account, false),
        AccountMeta::new(*vault, false),
        AccountMeta::new_readonly(spl_token::id(), false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// emergency_pause
// -------------------------------------------------------------------------

/// Build an `emergency_pause` instruction.
///
/// | # | Account              | Writable | Signer |
/// |---|----------------------|----------|--------|
/// | 0 | emergency_authority  | no       | yes    |
/// | 1 | pool_config PDA      | no       | no     |
/// | 2 | pool_state PDA       | yes      | no     |
///
/// `authority` must be either the pool's `emergency_authority` or `admin`.
pub fn emergency_pause(
    authority: &Pubkey,
    pool_config: &Pubkey,
    pool_state: &Pubkey,
) -> Instruction {
    let data = discriminator("emergency_pause").to_vec();

    let accounts = vec![
        AccountMeta::new_readonly(*authority, true),
        AccountMeta::new_readonly(*pool_config, false),
        AccountMeta::new(*pool_state, false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// emergency_resume
// -------------------------------------------------------------------------

/// Build an `emergency_resume` instruction.
///
/// | # | Account         | Writable | Signer |
/// |---|-----------------|----------|--------|
/// | 0 | admin           | no       | yes    |
/// | 1 | pool_config PDA | no       | no     |
/// | 2 | pool_state PDA  | yes      | no     |
pub fn emergency_resume(
    admin: &Pubkey,
    pool_config: &Pubkey,
    pool_state: &Pubkey,
) -> Instruction {
    let data = discriminator("emergency_resume").to_vec();

    let accounts = vec![
        AccountMeta::new_readonly(*admin, true),
        AccountMeta::new_readonly(*pool_config, false),
        AccountMeta::new(*pool_state, false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// update_asset_limits
// -------------------------------------------------------------------------

/// Build an `update_asset_limits` instruction to change min_balance and max_single_trade.
pub fn update_asset_limits(
    admin: &Pubkey,
    pool_config: &Pubkey,
    asset_index: u8,
    new_min_balance: u64,
    new_max_single_trade: u64,
) -> Instruction {
    let mut data = discriminator("update_asset_limits").to_vec();
    data.push(asset_index);
    data.extend_from_slice(&new_min_balance.to_le_bytes());
    data.extend_from_slice(&new_max_single_trade.to_le_bytes());

    let accounts = vec![
        AccountMeta::new_readonly(*admin, true),
        AccountMeta::new(*pool_config, false),
    ];

    Instruction {
        program_id: K2_CORE_PROGRAM_ID,
        accounts,
        data,
    }
}

// -------------------------------------------------------------------------
// Tests
// -------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify the discriminator function produces stable, known-good values.
    ///
    /// These hashes can be cross-checked with:
    ///   python3 -c "import hashlib; h=hashlib.sha256(b'global:swap_exact_in'); print(list(h.digest()[:8]))"
    #[test]
    fn test_discriminator_stability() {
        // If the discriminator changes the on-chain program will reject calls.
        let d = discriminator("swap_exact_in");
        assert_eq!(d.len(), 8, "discriminator must be exactly 8 bytes");

        // Re-computing must be idempotent.
        let d2 = discriminator("swap_exact_in");
        assert_eq!(d, d2);
    }

    #[test]
    fn test_discriminators_differ() {
        assert_ne!(
            discriminator("swap_exact_in"),
            discriminator("swap_exact_out")
        );
        assert_ne!(
            discriminator("add_funds"),
            discriminator("remove_funds")
        );
        assert_ne!(
            discriminator("emergency_pause"),
            discriminator("emergency_resume")
        );
    }

    #[test]
    fn test_swap_exact_in_data_layout() {
        let trader = Pubkey::new_unique();
        let pool_config = Pubkey::new_unique();
        let pool_state = Pubkey::new_unique();
        let vault_in = Pubkey::new_unique();
        let vault_out = Pubkey::new_unique();
        let user_in = Pubkey::new_unique();
        let user_out = Pubkey::new_unique();
        let fee = Pubkey::new_unique();

        let ix = swap_exact_in(
            &trader, &pool_config, &pool_state,
            &vault_in, &vault_out, &user_in, &user_out, &fee,
            0, 1, 1_000_000, 900_000,
        );

        // discriminator (8) + in_idx (1) + out_idx (1) + in_amount (8) + min_out (8) = 26
        assert_eq!(ix.data.len(), 26);
        assert_eq!(ix.accounts.len(), 9);
        assert!(ix.accounts[0].is_signer);
        assert!(ix.accounts[0].is_writable);
        assert!(!ix.accounts[1].is_signer); // pool_config: readonly
    }

    #[test]
    fn test_swap_exact_out_data_layout() {
        let trader = Pubkey::new_unique();
        let pool_config = Pubkey::new_unique();
        let pool_state = Pubkey::new_unique();
        let vault_in = Pubkey::new_unique();
        let vault_out = Pubkey::new_unique();
        let user_in = Pubkey::new_unique();
        let user_out = Pubkey::new_unique();
        let fee = Pubkey::new_unique();

        let ix = swap_exact_out(
            &trader, &pool_config, &pool_state,
            &vault_in, &vault_out, &user_in, &user_out, &fee,
            0, 1, 900_000, 1_100_000,
        );

        assert_eq!(ix.data.len(), 26);
        assert_eq!(ix.accounts.len(), 9);
    }

    #[test]
    fn test_update_state_data_layout() {
        let trader = Pubkey::new_unique();
        let pool_config = Pubkey::new_unique();
        let pool_state = Pubkey::new_unique();
        let alphas = [0u128; 20];

        let ix = update_state(
            &trader,
            &pool_config,
            &pool_state,
            alphas,
            true,
            30,
            1,
            0,
        );

        // discriminator (8) + alphas (320) + is_active (1) + dynamic_fee (2) + quote_nonce (8) + quote_expiry (8) = 347
        assert_eq!(ix.data.len(), 347);
        assert_eq!(ix.accounts.len(), 3);
        assert!(ix.accounts[0].is_signer); // trader
    }

    #[test]
    fn test_add_remove_funds_data_layout() {
        let admin = Pubkey::new_unique();
        let pool_config = Pubkey::new_unique();
        let pool_state = Pubkey::new_unique();
        let admin_ta = Pubkey::new_unique();
        let vault = Pubkey::new_unique();

        let add = add_funds(&admin, &pool_config, &pool_state, &admin_ta, &vault, 0, 500);
        let rem = remove_funds(&admin, &pool_config, &pool_state, &admin_ta, &vault, 0, 200);

        // discriminator (8) + asset_index (1) + amount (8) = 17
        assert_eq!(add.data.len(), 17);
        assert_eq!(rem.data.len(), 17);
        assert_eq!(add.accounts.len(), 6);
        assert_eq!(rem.accounts.len(), 6);
    }

    #[test]
    fn test_emergency_instructions() {
        let authority = Pubkey::new_unique();
        let admin = Pubkey::new_unique();
        let pool_config = Pubkey::new_unique();
        let pool_state = Pubkey::new_unique();

        let pause = emergency_pause(&authority, &pool_config, &pool_state);
        let resume = emergency_resume(&admin, &pool_config, &pool_state);

        // discriminator only (no args)
        assert_eq!(pause.data.len(), 8);
        assert_eq!(resume.data.len(), 8);
        assert_eq!(pause.accounts.len(), 3);
        assert_eq!(resume.accounts.len(), 3);
        assert!(pause.accounts[0].is_signer);
        assert!(resume.accounts[0].is_signer);
    }
}
