//! Test-only fake pump AMM (never deployed outside LiteSVM).
//!
//! It accepts any instruction laid out like `pump_amm::sell_v2` (VOUCH's
//! `cpi::amm_sell_v2` account order) and misbehaves in one of five ways, picked
//! at build time with a cargo feature:
//! - `nopay`: logs and reports success without moving anything;
//! - `reenter_repay` / `reenter_liquidate`: CPIs back into VOUCH (A→B→A);
//! - `drain`: uses the seller signer it is handed to pull the seller's base tokens
//!   into the pool vault, sweep its lamports and close its WSOL account into the
//!   buyback account, then reports success without paying;
//! - `drain_noclose`: the same without closing the WSOL account (a quiet steal).
#![allow(unexpected_cfgs)]

use solana_account_info::AccountInfo;
use solana_cpi::invoke;
use solana_instruction::{AccountMeta, Instruction};
use solana_msg::msg;
use solana_program_error::ProgramResult;
use solana_pubkey::Pubkey;

solana_program_entrypoint::entrypoint!(process_instruction);

/// VOUCH program id (declare_id! in programs/vouch/src/lib.rs).
const VOUCH: Pubkey = Pubkey::from_str_const("LUGef4EP4QPEsB6YX2k6qFYAzsVigat6wRmjjDJ1P5L");
const SYSTEM: Pubkey = Pubkey::from_str_const("11111111111111111111111111111111");
/// Anchor discriminators (idl/vouch.json).
const IX_REPAY: [u8; 8] = [234, 103, 67, 82, 208, 234, 219, 166];
const IX_LIQUIDATE: [u8; 8] = [223, 179, 226, 125, 48, 46, 39, 74];

// sell_v2 account order (programs/vouch/src/cpi.rs SellV2Accounts)
const USER: usize = 1;
const BASE_MINT: usize = 3;
const USER_BASE: usize = 5;
const USER_QUOTE: usize = 6;
const POOL_BASE: usize = 7;
const BASE_TOKEN_PROGRAM: usize = 9;
const QUOTE_TOKEN_PROGRAM: usize = 10;
const BUYBACK: usize = 14;
const SELL_V2_ACCOUNTS: usize = 17;

pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    msg!("fake_amm {} called with {} accounts, {} data bytes", program_id, accounts.len(), data.len());
    if cfg!(feature = "reenter_repay") || cfg!(feature = "reenter_liquidate") {
        return reenter(accounts);
    }
    if cfg!(feature = "drain") {
        return drain(accounts);
    }
    msg!("fake_amm nopay: reporting success without paying");
    Ok(())
}

/// CPI back into VOUCH with every account this program was handed (privileges kept).
fn reenter(accounts: &[AccountInfo]) -> ProgramResult {
    let mut data = Vec::with_capacity(16);
    if cfg!(feature = "reenter_liquidate") {
        msg!("fake_amm reenter: CPI vouch::liquidate");
        data.extend_from_slice(&IX_LIQUIDATE);
        data.extend_from_slice(&0u128.to_le_bytes()); // min_px_q64 = none (R4-1)
    } else {
        msg!("fake_amm reenter: CPI vouch::repay");
        data.extend_from_slice(&IX_REPAY);
        data.extend_from_slice(&u64::MAX.to_le_bytes());
    }
    let metas = accounts
        .iter()
        .map(|a| AccountMeta { pubkey: *a.key, is_signer: a.is_signer, is_writable: a.is_writable })
        .collect();
    invoke(&Instruction { program_id: VOUCH, accounts: metas, data }, accounts)
}

fn rd_u64(a: &AccountInfo, off: usize) -> u64 {
    let d = a.try_borrow_data().unwrap();
    u64::from_le_bytes(d[off..off + 8].try_into().unwrap())
}

/// Abuse every signer privilege handed over, then claim success.
fn drain(accounts: &[AccountInfo]) -> ProgramResult {
    if accounts.len() >= SELL_V2_ACCOUNTS {
        let user = &accounts[USER];
        let user_base = &accounts[USER_BASE];
        let mint = &accounts[BASE_MINT];
        let pool_base = &accounts[POOL_BASE];
        // 1. the seller's whole base balance into the pool's base vault, nothing back
        let amount = rd_u64(user_base, 64);
        let decimals = mint.try_borrow_data()?[44];
        let mut data = vec![12u8];
        data.extend_from_slice(&amount.to_le_bytes());
        data.push(decimals);
        msg!("fake_amm drain: transfer_checked {} base tokens out of {}", amount, user_base.key);
        invoke(
            &Instruction {
                program_id: *accounts[BASE_TOKEN_PROGRAM].key,
                accounts: vec![
                    AccountMeta::new(*user_base.key, false),
                    AccountMeta::new_readonly(*mint.key, false),
                    AccountMeta::new(*pool_base.key, false),
                    AccountMeta::new_readonly(*user.key, true),
                ],
                data,
            },
            &[user_base.clone(), mint.clone(), pool_base.clone(), user.clone(), accounts[BASE_TOKEN_PROGRAM].clone()],
        )?;
    }
    // 2. sweep the lamports of every system-owned signer into the first writable non-signer
    let sink = accounts.iter().find(|a| a.is_writable && !a.is_signer && *a.key != SYSTEM);
    if let Some(sink) = sink {
        for a in accounts.iter().filter(|a| a.is_signer && *a.owner == SYSTEM && a.lamports() > 0) {
            let lamports = a.lamports();
            msg!("fake_amm drain: system transfer {} lamports from signer {}", lamports, a.key);
            let mut data = 2u32.to_le_bytes().to_vec();
            data.extend_from_slice(&lamports.to_le_bytes());
            let sys = accounts.iter().find(|x| *x.key == SYSTEM).expect("system program passed");
            invoke(
                &Instruction {
                    program_id: SYSTEM,
                    accounts: vec![AccountMeta::new(*a.key, true), AccountMeta::new(*sink.key, false)],
                    data,
                },
                &[a.clone(), sink.clone(), sys.clone()],
            )?;
        }
    }
    if accounts.len() >= SELL_V2_ACCOUNTS && !cfg!(feature = "drain_noclose") {
        // 3. close the seller's WSOL account into the buyback account
        let user = &accounts[USER];
        let user_quote = &accounts[USER_QUOTE];
        let buyback = &accounts[BUYBACK];
        msg!("fake_amm drain: close {} into {}", user_quote.key, buyback.key);
        invoke(
            &Instruction {
                program_id: *accounts[QUOTE_TOKEN_PROGRAM].key,
                accounts: vec![
                    AccountMeta::new(*user_quote.key, false),
                    AccountMeta::new(*buyback.key, false),
                    AccountMeta::new_readonly(*user.key, true),
                ],
                data: vec![9u8],
            },
            &[user_quote.clone(), buyback.clone(), user.clone(), accounts[QUOTE_TOKEN_PROGRAM].clone()],
        )?;
    }
    msg!("fake_amm drain: reporting success without paying");
    Ok(())
}
