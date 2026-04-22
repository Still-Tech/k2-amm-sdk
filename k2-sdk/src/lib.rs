pub mod accounts;
pub mod instructions;
pub mod pda;
pub mod jupiter;
pub mod jupiter_amm;
pub mod wgmm_math;

use spl_token::solana_program::program_pack::Pack;

pub use accounts::{AssetInfo, PoolConfig, PoolState};
pub use jupiter_amm::{amm_factory, K2JupiterAmm};
pub use pda::{find_pool_config_pda, find_pool_state_pda};

anchor_lang::declare_id!("7LuEiMHNiYu6WhDts32rJkYPHycmgLcqFmqjkAn4tAHb");

/// k2-core program id (deployed on mainnet).
pub const K2_CORE_PROGRAM_ID: solana_sdk::pubkey::Pubkey =
    solana_sdk::pubkey!("7LuEiMHNiYu6WhDts32rJkYPHycmgLcqFmqjkAn4tAHb");

// -------------------------------------------------------------------------
// K2Amm — Jupiter-compatible AMM wrapper
// -------------------------------------------------------------------------

/// A Jupiter-compatible AMM wrapper around a k2-core pool.
///
/// Holds cached copies of `PoolConfig` and `PoolState` so that quote
/// calculations can be performed without additional RPC calls.  Call
/// `get_accounts_to_update` to learn which accounts need to be fetched and
/// then pass the raw account data to `update` before calling `quote`.
#[derive(Clone)]
pub struct K2Amm {
    pub pool_config_address: solana_sdk::pubkey::Pubkey,
    pub pool_state_address: solana_sdk::pubkey::Pubkey,
    pub pool_config: Option<accounts::PoolConfig>,
    pub pool_state: Option<accounts::PoolState>,
    /// SPL vault `amount` per asset index after `update_from_map` (None if vault not in map).
    pub vault_amounts: [Option<u64>; 20],
}

impl K2Amm {
    /// Construct a new `K2Amm` from the two PDA addresses.
    pub fn new(
        pool_config_address: solana_sdk::pubkey::Pubkey,
        pool_state_address: solana_sdk::pubkey::Pubkey,
    ) -> Self {
        Self {
            pool_config_address,
            pool_state_address,
            pool_config: None,
            pool_state: None,
            vault_amounts: std::array::from_fn(|_| None),
        }
    }

    pub fn label(&self) -> String {
        "K2".to_string()
    }

    pub fn program_id(&self) -> solana_sdk::pubkey::Pubkey {
        K2_CORE_PROGRAM_ID
    }

    /// The canonical key for this AMM instance (pool_state address).
    pub fn key(&self) -> solana_sdk::pubkey::Pubkey {
        self.pool_state_address
    }

    /// Return the mint addresses of all configured assets.
    pub fn get_reserve_mints(&self) -> Vec<solana_sdk::pubkey::Pubkey> {
        match &self.pool_config {
            Some(cfg) => cfg.assets.iter().map(|a| a.mint).collect(),
            None => vec![],
        }
    }

    /// Accounts to fetch: `pool_config`, `pool_state`, and each asset vault (when config known).
    ///
    /// When `pool_config` is not loaded yet, returns only the two PDAs (first Metis fetch);
    /// after `update_from_map`, the next call includes vaults — set `has_dynamic_accounts` when
    /// implementing `jupiter-amm-interface::Amm`.
    pub fn get_accounts_to_update(&self) -> Vec<solana_sdk::pubkey::Pubkey> {
        let mut v = vec![self.pool_config_address, self.pool_state_address];
        if let Some(cfg) = &self.pool_config {
            for a in &cfg.assets {
                v.push(a.vault);
            }
        }
        v
    }

    /// Deserialize accounts from an RPC batch (Anchor token accounts: raw SPL layout, no extra discriminator).
    pub fn update_from_map(
        &mut self,
        fetched: &std::collections::HashMap<solana_sdk::pubkey::Pubkey, Vec<u8>>,
    ) -> anyhow::Result<()> {
        use anchor_lang::AccountDeserialize;

        self.vault_amounts = std::array::from_fn(|_| None);

        let cfg_bytes = fetched
            .get(&self.pool_config_address)
            .ok_or_else(|| anyhow::anyhow!("missing pool_config account in map"))?;
        let st_bytes = fetched
            .get(&self.pool_state_address)
            .ok_or_else(|| anyhow::anyhow!("missing pool_state account in map"))?;

        let mut config_slice = cfg_bytes.as_slice();
        let config = accounts::PoolConfig::try_deserialize(&mut config_slice)
            .map_err(|e| anyhow::anyhow!("PoolConfig deserialize error: {}", e))?;
        self.pool_config = Some(config);

        let state = accounts::PoolState::deserialize_from_bytes(st_bytes)?;
        self.pool_state = Some(state);

        if let Some(cfg) = &self.pool_config {
            for (i, a) in cfg.assets.iter().enumerate().take(20) {
                if let Some(raw) = fetched.get(&a.vault) {
                    let amt = spl_token_account_amount(raw.as_slice())?;
                    self.vault_amounts[i] = Some(amt);
                }
            }
        }

        Ok(())
    }

    /// Back-compat: only config + state (vault balances stay unknown).
    ///
    /// # Deprecated
    /// This method does **not** fetch vault balances, so a subsequent call to
    /// [`K2Amm::quote`] will always return an error for the missing vault
    /// amounts.  Use [`K2Amm::update_from_map`] with pool_config + pool_state
    /// + each asset vault account instead.
    #[deprecated(note = "vault balances not fetched; quote() will error — use update_from_map")]
    pub fn update(&mut self, pool_config_data: &[u8], pool_state_data: &[u8]) -> anyhow::Result<()> {
        let mut m = std::collections::HashMap::new();
        m.insert(self.pool_config_address, pool_config_data.to_vec());
        m.insert(self.pool_state_address, pool_state_data.to_vec());
        self.update_from_map(&m)
    }

    /// Quote aligned with on-chain `swap_exact_in` / `swap_exact_out` (fixed-point WGMM + same fee/liquidity checks).
    ///
    /// Requires vault balances in `update_from_map`. Pass `current_slot` to enforce `quote_expiry_slot`.
    pub fn quote(
        &self,
        params: &jupiter::QuoteParams,
    ) -> anyhow::Result<jupiter::Quote> {
        let empty = |p: &jupiter::QuoteParams| jupiter::Quote {
            not_enough_liquidity: true,
            min_in_amount: None,
            min_out_amount: None,
            in_amount: 0,
            out_amount: 0,
            fee_amount: 0,
            fee_mint: p.output_mint,
            fee_pct: 0.0,
        };

        let config = self
            .pool_config
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("PoolConfig not loaded; call update_from_map first"))?;
        let state = self
            .pool_state
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("PoolState not loaded; call update_from_map first"))?;

        if !state.is_active || state.is_frozen {
            return Ok(empty(params));
        }

        if let (Some(slot), expiry) = (params.current_slot, state.quote_expiry_slot) {
            if expiry > 0 && slot > expiry {
                return Ok(empty(params));
            }
        }

        let in_idx = config
            .assets
            .iter()
            .position(|a| a.mint == params.input_mint)
            .ok_or_else(|| anyhow::anyhow!("input_mint not found in pool"))?;
        let out_idx = config
            .assets
            .iter()
            .position(|a| a.mint == params.output_mint)
            .ok_or_else(|| anyhow::anyhow!("output_mint not found in pool"))?;

        if in_idx == out_idx {
            return Err(anyhow::anyhow!("input and output mints must differ"));
        }

        let asset_in = &config.assets[in_idx];
        let asset_out = &config.assets[out_idx];

        let x_in = match self.vault_amounts[in_idx] {
            Some(v) => v as u128,
            None => {
                return Err(anyhow::anyhow!(
                    "missing vault balance for input asset; include vault in fetch map"
                ));
            }
        };
        let x_out = match self.vault_amounts[out_idx] {
            Some(v) => v as u128,
            None => {
                return Err(anyhow::anyhow!(
                    "missing vault balance for output asset; include vault in fetch map"
                ));
            }
        };

        let alpha_in = state.alphas[in_idx];
        let alpha_out = state.alphas[out_idx];
        let y_in = x_in
            .checked_add(alpha_in)
            .ok_or_else(|| anyhow::anyhow!("y_in overflow"))?;
        let y_out = x_out
            .checked_add(alpha_out)
            .ok_or_else(|| anyhow::anyhow!("y_out overflow"))?;

        if y_in == 0 || y_out == 0 {
            return Ok(empty(params));
        }

        let effective_fee_bps = if state.dynamic_fee_bps > 0 {
            state.dynamic_fee_bps
        } else {
            config.fee_rate_bps
        };
        let fee_pct = effective_fee_bps as f64 / 100.0;

        match params.swap_mode {
            jupiter::SwapMode::ExactIn => {
                if params.amount == 0 || params.amount > asset_in.max_single_trade {
                    return Ok(empty(params));
                }
                let gross_out = match wgmm_math::calculate_swap_exact_in(
                    y_in,
                    y_out,
                    asset_in.weight,
                    asset_out.weight,
                    params.amount,
                ) {
                    Ok(g) => g,
                    Err(_) => return Ok(empty(params)),
                };

                let fee_amount = (gross_out as u128)
                    .checked_mul(effective_fee_bps as u128)
                    .and_then(|x| x.checked_div(10_000))
                    .ok_or_else(|| anyhow::anyhow!("fee overflow"))? as u64;

                let net_out = gross_out.checked_sub(fee_amount).ok_or_else(|| {
                    anyhow::anyhow!("net_out underflow")
                })?;

                if x_out < gross_out as u128 {
                    return Ok(empty(params));
                }
                if x_out
                    .checked_sub(gross_out as u128)
                    .map(|r| r < asset_out.min_balance as u128)
                    .unwrap_or(true)
                {
                    return Ok(empty(params));
                }

                Ok(jupiter::Quote {
                    not_enough_liquidity: false,
                    min_in_amount: None,
                    min_out_amount: Some(net_out),
                    in_amount: params.amount,
                    out_amount: net_out,
                    fee_amount,
                    fee_mint: params.output_mint,
                    fee_pct,
                })
            }

            jupiter::SwapMode::ExactOut => {
                let out_amount = params.amount;
                if out_amount == 0 {
                    return Ok(empty(params));
                }

                let fee_bps = effective_fee_bps as u64;
                let gross_out = if fee_bps == 0 {
                    out_amount
                } else {
                    let denom = 10_000u64.checked_sub(fee_bps).ok_or_else(|| {
                        anyhow::anyhow!("fee_bps")
                    })?;
                    ((out_amount as u128)
                        .checked_mul(10_000)
                        .ok_or_else(|| anyhow::anyhow!("gross overflow"))?
                        .checked_add(denom as u128 - 1)
                        .ok_or_else(|| anyhow::anyhow!("gross overflow"))?
                        / denom as u128) as u64
                };

                let fee_amount = gross_out
                    .checked_sub(out_amount)
                    .ok_or_else(|| anyhow::anyhow!("fee_amount"))?;

                let required_in = match wgmm_math::calculate_swap_exact_out(
                    y_in,
                    y_out,
                    asset_in.weight,
                    asset_out.weight,
                    gross_out,
                ) {
                    Ok(r) => r,
                    Err(_) => return Ok(empty(params)),
                };

                if required_in > asset_in.max_single_trade {
                    return Ok(empty(params));
                }

                if x_out < gross_out as u128 {
                    return Ok(empty(params));
                }
                if x_out
                    .checked_sub(gross_out as u128)
                    .map(|r| r < asset_out.min_balance as u128)
                    .unwrap_or(true)
                {
                    return Ok(empty(params));
                }

                Ok(jupiter::Quote {
                    not_enough_liquidity: false,
                    min_in_amount: Some(required_in),
                    min_out_amount: None,
                    in_amount: required_in,
                    out_amount,
                    fee_amount,
                    fee_mint: params.output_mint,
                    fee_pct,
                })
            }
        }
    }

    /// Build the `AccountMeta` list required for a swap instruction.
    ///
    /// The order mirrors the `Swap` accounts struct in k2-core.
    pub fn get_swap_account_metas(
        &self,
        params: &jupiter::SwapParams,
    ) -> anyhow::Result<Vec<solana_sdk::instruction::AccountMeta>> {
        use solana_sdk::instruction::AccountMeta;

        let config = self
            .pool_config
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("PoolConfig not loaded; call update() first"))?;

        // Locate asset indices.
        let in_idx = config
            .assets
            .iter()
            .position(|a| a.mint == params.source_mint)
            .ok_or_else(|| anyhow::anyhow!("source_mint not found in pool"))?;
        let out_idx = config
            .assets
            .iter()
            .position(|a| a.mint == params.destination_mint)
            .ok_or_else(|| anyhow::anyhow!("destination_mint not found in pool"))?;

        let vault_in = config.assets[in_idx].vault;
        let vault_out = config.assets[out_idx].vault;

        // Derive the ATA for fee collection (output mint, owned by fee_destination)
        let fee_account = spl_associated_token_account::get_associated_token_address(
            &config.fee_destination,
            &params.destination_mint,
        );

        // Account order matches programs/k2-core/src/instructions/swap.rs `Swap`.
        //
        // 0: signer (trader) — writable signer
        // 1: pool_config — readonly (PDA, no signer)
        // 2: pool_state — writable (PDA, no signer)
        // 3: vault_in — writable
        // 4: vault_out — writable
        // 5: user_token_in — writable
        // 6: user_token_out — writable
        // 7: fee_account — writable (ATA for output mint owned by fee_destination)
        // 8: token_program — readonly
        let metas = vec![
            AccountMeta::new(params.token_transfer_authority, true),
            AccountMeta::new_readonly(self.pool_config_address, false),
            AccountMeta::new(self.pool_state_address, false),
            AccountMeta::new(vault_in, false),
            AccountMeta::new(vault_out, false),
            AccountMeta::new(params.source_token_account, false),
            AccountMeta::new(params.destination_token_account, false),
            AccountMeta::new(fee_account, false),
            AccountMeta::new_readonly(spl_token::id(), false),
        ];

        Ok(metas)
    }
}

fn spl_token_account_amount(data: &[u8]) -> anyhow::Result<u64> {
    spl_token::state::Account::unpack(data)
        .map(|a| a.amount)
        .map_err(|e| anyhow::anyhow!("SPL token account unpack: {:?}", e))
}
