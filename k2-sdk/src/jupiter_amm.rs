//! [`jupiter_amm_interface::Amm`] implementation for k2-core pools.
//!
//! Loader pattern mirrors Jupiter's `amm_factory` (see
//! [loader.rs](https://github.com/jup-ag/jupiter-amm-implementation/blob/main/jupiter-core/src/amms/loader.rs)):
//! map program owner → constructor. Use [`amm_factory`] from a static map in your Metis / jupiter-core fork.
//!
//! ## ⚠️ CRITICAL: Jupiter Integration Prerequisites
//!
//! Before integrating with Jupiter, the following MUST be completed:
//!
//! 1. **Mainnet Deployment**: K2 program must be deployed with a real program ID (not placeholder)
//! 2. **On-Chain Traction**: Demonstrated liquidity and trading volume on mainnet
//! 3. **Security Audit**: Third-party audit report required (OtterSec, Neodyme, Sec3, etc.)
//! 4. **Swap Type Confirmation**: Verify `Swap::TokenSwap` with Jupiter team (see line 244)
//! 5. **Integration Testing**: Full devnet/testnet validation before mainnet
//!
//! See README.md "Jupiter Integration Requirements" section for complete details.

use std::sync::atomic::Ordering;

use anchor_lang::AccountDeserialize;
use jupiter_amm_interface::{
    single_program_amm, AccountProvider, Amm, AmmContext, AmmError, AmmLabel, ClockRef,
    KeyedAccount, Quote, QuoteParams, SingleProgramAmm, Swap, SwapAndAccountMetas, SwapParams,
};
use rust_decimal::Decimal;
use solana_account::ReadableAccount;
use solana_instruction::AccountMeta as JupiterAccountMeta;
// `single_program_amm!` expands `Pubkey` unqualified; must be in scope at the call site.
use solana_pubkey::Pubkey;

use crate::accounts::PoolConfig;
use crate::jupiter;
use crate::pda::{find_pool_config_pda, find_pool_state_pda};
use crate::{K2Amm, K2_CORE_PROGRAM_ID};

// Program ID for [`SingleProgramAmm`] / static routing tables (same bytes as `declare_id!`).
const K2_PROGRAM_ID_JUP: Pubkey = Pubkey::new_from_array(K2_CORE_PROGRAM_ID.to_bytes());

single_program_amm!(K2JupiterAmm, K2_PROGRAM_ID_JUP, "K2");

/// Jupiter-facing wrapper; inner [`K2Amm`] uses `solana-sdk` pubkeys and local quote types.
#[derive(Clone)]
pub struct K2JupiterAmm {
    inner: K2Amm,
    /// Snapshot from [`AmmContext`] at construction — used for `quote_expiry_slot` checks.
    clock_ref: ClockRef,
}

impl K2JupiterAmm {
    #[inline]
    pub fn inner(&self) -> &K2Amm {
        &self.inner
    }

    #[inline]
    pub fn inner_mut(&mut self) -> &mut K2Amm {
        &mut self.inner
    }
}

fn sdk_pubkey_to_jup(pk: solana_sdk::pubkey::Pubkey) -> Pubkey {
    Pubkey::from(pk.to_bytes())
}

fn jup_pubkey_to_sdk(pk: Pubkey) -> solana_sdk::pubkey::Pubkey {
    solana_sdk::pubkey::Pubkey::from(pk.to_bytes())
}

fn sdk_metas_to_jup(metas: Vec<solana_sdk::instruction::AccountMeta>) -> Vec<JupiterAccountMeta> {
    metas
        .into_iter()
        .map(|m| JupiterAccountMeta {
            pubkey: sdk_pubkey_to_jup(m.pubkey),
            is_signer: m.is_signer,
            is_writable: m.is_writable,
        })
        .collect()
}

fn jupiter_quote_to_interface(
    q: jupiter::Quote,
    _input_mint: Pubkey,
    output_mint: Pubkey,
) -> Quote {
    let fee_mint = if q.not_enough_liquidity {
        output_mint
    } else {
        sdk_pubkey_to_jup(q.fee_mint)
    };
    let fee_pct = Decimal::from_f64_retain(q.fee_pct)
        .map(|d| d.round_dp(4))
        .unwrap_or(Decimal::ZERO);
    Quote {
        in_amount: q.in_amount,
        out_amount: q.out_amount,
        fee_amount: q.fee_amount,
        fee_mint,
        fee_pct,
    }
}

impl Amm for K2JupiterAmm {
    fn from_keyed_account(
        keyed_account: &KeyedAccount,
        amm_context: &AmmContext,
    ) -> Result<Self, AmmError>
    where
        Self: Sized,
    {
        if keyed_account.account.owner() != &K2_PROGRAM_ID_JUP {
            return Err(AmmError::Custom(format!(
                "unexpected owner {}, expected k2-core {}",
                keyed_account.account.owner(),
                K2_PROGRAM_ID_JUP
            )));
        }

        let key_jup = keyed_account.key;
        let key_sdk = jup_pubkey_to_sdk(key_jup);
        let data = keyed_account.account.data();

        // Prefer pool_state as the keyed account (canonical `key()` for this AMM).
        if let Ok(state) = crate::accounts::PoolState::deserialize_from_bytes(data) {
            let (expected_state, _) = find_pool_state_pda(&state.config);
            if expected_state != key_sdk {
                return Err(AmmError::Custom(
                    "pool_state PDA mismatch for keyed account".to_string(),
                ));
            }
            let mut inner = K2Amm::new(state.config, key_sdk);
            inner.pool_state = Some(state);
            return Ok(K2JupiterAmm {
                inner,
                clock_ref: amm_context.clock_ref.clone(),
            });
        }

        // Fallback: keyed account is `PoolConfig`.
        let mut rd = data;
        let config = PoolConfig::try_deserialize(&mut rd)
            .map_err(|e| AmmError::Custom(format!("PoolConfig try_deserialize: {}", e)))?;
        let (expected_cfg, _) = find_pool_config_pda(config.pool_id);
        if expected_cfg != key_sdk {
            return Err(AmmError::Custom(
                "pool_config PDA mismatch for keyed account".to_string(),
            ));
        }
        let (pool_state_pk, _) = find_pool_state_pda(&key_sdk);
        let mut inner = K2Amm::new(key_sdk, pool_state_pk);
        inner.pool_config = Some(config);
        Ok(K2JupiterAmm {
            inner,
            clock_ref: amm_context.clock_ref.clone(),
        })
    }

    fn label(&self) -> AmmLabel {
        "K2"
    }

    fn program_id(&self) -> Pubkey {
        K2_PROGRAM_ID_JUP
    }

    fn key(&self) -> Pubkey {
        sdk_pubkey_to_jup(self.inner.pool_state_address)
    }

    fn get_reserve_mints(&self) -> Vec<Pubkey> {
        self.inner
            .get_reserve_mints()
            .into_iter()
            .map(sdk_pubkey_to_jup)
            .collect()
    }

    fn get_accounts_to_update(&self) -> Vec<Pubkey> {
        self.inner
            .get_accounts_to_update()
            .into_iter()
            .map(sdk_pubkey_to_jup)
            .collect()
    }

    fn update(&mut self, account_provider: impl AccountProvider) -> Result<(), AmmError> {
        // Convert AccountProvider to HashMap for K2Amm
        let mut map = std::collections::HashMap::new();

        for pubkey in self.get_accounts_to_update() {
            if let Some(account) = account_provider.get(&pubkey) {
                map.insert(jup_pubkey_to_sdk(pubkey), account.data().to_vec());
            }
        }

        self.inner
            .update_from_map(&map)
            .map_err(|e| AmmError::Custom(format!("K2Amm::update_from_map: {}", e)))
    }

    fn quote(&self, quote_params: &QuoteParams) -> Result<Quote, AmmError> {
        let local = jupiter::QuoteParams {
            amount: quote_params.amount,
            input_mint: jup_pubkey_to_sdk(quote_params.input_mint),
            output_mint: jup_pubkey_to_sdk(quote_params.output_mint),
            swap_mode: match quote_params.swap_mode {
                jupiter_amm_interface::SwapMode::ExactIn => jupiter::SwapMode::ExactIn,
                jupiter_amm_interface::SwapMode::ExactOut => jupiter::SwapMode::ExactOut,
            },
            current_slot: Some(self.clock_ref.slot.load(Ordering::Relaxed)),
        };
        let q = self
            .inner
            .quote(&local)
            .map_err(|e| AmmError::Custom(e.to_string()))?;
        if q.not_enough_liquidity {
            return Err(AmmError::Custom("not enough liquidity".to_string()));
        }
        Ok(jupiter_quote_to_interface(
            q,
            quote_params.input_mint,
            quote_params.output_mint,
        ))
    }

    fn get_swap_and_account_metas(
        &self,
        swap_params: &SwapParams,
    ) -> Result<SwapAndAccountMetas, AmmError> {
        let local = jupiter::SwapParams {
            in_amount: swap_params.in_amount,
            out_amount: swap_params.out_amount,
            source_mint: jup_pubkey_to_sdk(swap_params.source_mint),
            destination_mint: jup_pubkey_to_sdk(swap_params.destination_mint),
            source_token_account: jup_pubkey_to_sdk(swap_params.source_token_account),
            destination_token_account: jup_pubkey_to_sdk(swap_params.destination_token_account),
            token_transfer_authority: jup_pubkey_to_sdk(swap_params.token_transfer_authority),
            open_order_address: None,
            quote_mint_to_referrer: swap_params.quote_mint_to_referrer.map(|m| {
                m.iter()
                    .map(|(k, v)| (jup_pubkey_to_sdk(*k), jup_pubkey_to_sdk(*v)))
                    .collect()
            }),
            jupiter_program_id: jup_pubkey_to_sdk(*swap_params.jupiter_program_id),
        };
        let metas = self
            .inner
            .get_swap_account_metas(&local)
            .map_err(|e| AmmError::Custom(e.to_string()))?;
        Ok(SwapAndAccountMetas {
            // ⚠️ IMPORTANT: K2 uses a custom Anchor swap instruction.
            // `Swap::TokenSwap` is used as the closest generic bucket, but this MUST be
            // confirmed with the Jupiter team during integration. Jupiter's routing engine
            // may require a dedicated swap type for K2, or custom CPI handling logic.
            // DO NOT proceed to production without explicit confirmation from Jupiter.
            swap: Swap::TokenSwap,
            account_metas: sdk_metas_to_jup(metas),
        })
    }

    fn has_dynamic_accounts(&self) -> bool {
        true
    }

    fn requires_update_for_reserve_mints(&self) -> bool {
        self.inner.pool_config.is_none()
    }

    fn supports_exact_out(&self) -> bool {
        true
    }

    fn get_accounts_len(&self) -> usize {
        9
    }

    fn is_active(&self) -> bool {
        match &self.inner.pool_state {
            Some(s) => s.is_active && !s.is_frozen,
            // ⚠️ Security: Return false if pool_state is not loaded.
            // Jupiter must call update() with pool_state account before using this AMM.
            None => false,
        }
    }
}

/// Factory for plugging into AMM discovery systems.
///
/// Returns `Ok(None)` if the account is not owned by k2-core (so other factories can run).
pub fn amm_factory(
    keyed_account: &KeyedAccount,
    amm_context: &AmmContext,
) -> Result<Option<K2JupiterAmm>, AmmError> {
    if keyed_account.account.owner() != &K2_PROGRAM_ID_JUP {
        return Ok(None);
    }
    let amm = K2JupiterAmm::from_keyed_account(keyed_account, amm_context)?;
    Ok(Some(amm))
}
