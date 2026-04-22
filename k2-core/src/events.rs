use anchor_lang::prelude::*;

#[event]
pub struct SwapEvent {
    pub pool_id: u64,
    pub input_asset_index: u8,
    pub output_asset_index: u8,
    pub in_amount: u64,
    pub out_amount: u64,
    pub fee_amount: u64,
    pub slot: u64,
    pub timestamp: i64,
}

#[event]
pub struct StateUpdateEvent {
    pub pool_id: u64,
    pub alphas: Vec<u128>,
    pub is_active: bool,
    pub dynamic_fee_bps: u16,
    pub quote_nonce: u64,
    pub quote_expiry_slot: u64,
    pub slot: u64,
    pub timestamp: i64,
}

#[event]
pub struct FundsEvent {
    pub pool_id: u64,
    pub asset_index: u8,
    pub amount: u64,
    pub is_add: bool,
    pub slot: u64,
}

#[event]
pub struct EmergencyEvent {
    pub pool_id: u64,
    pub is_paused: bool,
    pub authority: Pubkey,
    pub slot: u64,
}
