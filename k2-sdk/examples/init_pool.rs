/**
 * Initialize K2 Pool on mainnet
 * Run with: cargo run -p k2-sdk --example init_pool --features client
 */

use anchor_client::{
    solana_sdk::{
        commitment_config::CommitmentConfig,
        pubkey::Pubkey,
        signature::{read_keypair_file, Signer},
    },
    Client, Cluster,
};
use anchor_spl::associated_token::get_associated_token_address;
use std::rc::Rc;
use std::str::FromStr;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("🚀 K2 Pool 初始化工具");
    println!("{}", "=".repeat(60));

    // 1. 配置
    let rpc_url = std::env::var("SOLANA_RPC_URL")
        .unwrap_or_else(|_| "https://mainnet.helius-rpc.com/?api-key=5ecb89a4-f7f2-409d-b09e-3cc14a723cd5".to_string());
    let keypair_path = std::env::var("KEYPAIR_PATH")
        .unwrap_or_else(|_| "./deployer-keypair.json".to_string());

    println!("\n📡 RPC: {}", rpc_url.split('?').next().unwrap());
    println!("🔑 Keypair: {}", keypair_path);

    // 2. 加载 Keypair
    let payer = read_keypair_file(&keypair_path)
        .map_err(|e| format!("Failed to read keypair: {}", e))?;
    println!("   地址: {}", payer.pubkey());

    // 3. 创建 Anchor Client
    let cluster = Cluster::Custom(rpc_url.clone(), rpc_url.clone());
    let client = Client::new_with_options(
        cluster,
        Rc::new(payer),
        CommitmentConfig::confirmed(),
    );

    // 4. Program ID
    let program_id = Pubkey::from_str("7LuEiMHNiYu6WhDts32rJkYPHycmgLcqFmqjkAn4tAHb")?;
    let program = client.program(program_id)?;

    println!("\n📦 Program ID: {}", program_id);

    // 5. 计算 PDAs
    let pool_id: u64 = 1;
    let (pool_config_pda, _pool_config_bump) = Pubkey::find_program_address(
        &[b"pool_config".as_ref(), &pool_id.to_le_bytes()],
        &program_id,
    );
    let (pool_state_pda, _pool_state_bump) = Pubkey::find_program_address(
        &[b"pool_state", pool_config_pda.as_ref()],
        &program_id,
    );

    println!("\n🔍 PDA 地址:");
    println!("   PoolConfig: {}", pool_config_pda);
    println!("   PoolState:  {}", pool_state_pda);

    // 6. Token Mints and Vaults
    let sol_mint = Pubkey::from_str("So11111111111111111111111111111111111111112")?;
    let usdc_mint = Pubkey::from_str("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v")?;

    let sol_vault = get_associated_token_address(&pool_config_pda, &sol_mint);
    let usdc_vault = get_associated_token_address(&pool_config_pda, &usdc_mint);

    println!("\n💰 Vault 地址:");
    println!("   SOL Vault:  {}", sol_vault);
    println!("   USDC Vault: {}", usdc_vault);

    // 7. Check if already initialized
    match program.rpc().get_account(&pool_config_pda) {
        Ok(_) => {
            println!("\n⚠️  Pool 已存在！");
            print_config(pool_config_pda, pool_state_pda, sol_vault, usdc_vault, program.payer());
            return Ok(());
        }
        Err(_) => {
            println!("\n🆕 Pool 尚未初始化，准备创建...");
        }
    }

    // 8. Initialize Pool Parameters
    println!("\n⚙️  初始化参数:");
    println!("   Pool ID: {}", pool_id);
    println!("   Weight 0 (SOL): 5000 bps (50%)");
    println!("   Weight 1 (USDC): 5000 bps (50%)");
    println!("   Fee Rate: 30 bps (0.3%)");

    println!("\n📤 发送交易...");
    println!("   (这可能需要几秒钟...)");

    // Note: This requires the k2_core IDL to be available
    // For now, print the information needed for manual initialization
    println!("\n⚠️  由于需要完整的 Anchor IDL 支持，请使用以下地址手动初始化:");
    print_config(pool_config_pda, pool_state_pda, sol_vault, usdc_vault, program.payer());

    println!("\n📝 初始化参数（JSON 格式）:");
    println!("{{");
    println!("  \"poolId\": {},", pool_id);
    println!("  \"feeRateBps\": 30,");
    println!("  \"assets\": [");
    println!("    {{");
    println!("      \"mint\": \"{}\",", sol_mint);
    println!("      \"vault\": \"{}\",", sol_vault);
    println!("      \"weight\": 5000,");
    println!("      \"decimals\": 9,");
    println!("      \"minBalance\": 1000000000,");
    println!("      \"oracle\": \"11111111111111111111111111111111\",");
    println!("      \"maxSingleTrade\": 10000000000000");
    println!("    }},");
    println!("    {{");
    println!("      \"mint\": \"{}\",", usdc_mint);
    println!("      \"vault\": \"{}\",", usdc_vault);
    println!("      \"weight\": 5000,");
    println!("      \"decimals\": 6,");
    println!("      \"minBalance\": 1000000,");
    println!("      \"oracle\": \"11111111111111111111111111111111\",");
    println!("      \"maxSingleTrade\": 1000000000000");
    println!("    }}");
    println!("  ]");
    println!("}}");

    Ok(())
}

fn print_config(
    pool_config: Pubkey,
    pool_state: Pubkey,
    sol_vault: Pubkey,
    usdc_vault: Pubkey,
    fee_destination: Pubkey,
) {
    println!("\n📝 请将以下地址更新到 config/k2-bot.toml:");
    println!("\n[pool]");
    println!("pool_config_pubkey = \"{}\"", pool_config);
    println!("pool_state_pubkey = \"{}\"", pool_state);
    println!("fee_destination = \"{}\"", fee_destination);
    println!("\n[[assets.list]]  # SOL");
    println!("vault = \"{}\"", sol_vault);
    println!("\n[[assets.list]]  # USDC");
    println!("vault = \"{}\"", usdc_vault);
}
