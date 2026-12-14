//! F-5 (InternalReview-2): the f_a premise. `pump::lp_locked_bps` counts LP burned at
//! migration as "locked": it assumes PumpSwap `withdraw` pays an LP holder pro rata to
//! `pool.lp_supply` (every LP token the pool ever issued, burned ones included), not to
//! the LP mint's live supply. If it paid against the mint supply, the 0.6% of LP still
//! outstanding on a canonical pool would own the whole pool and recapture every lp fee.
//!
//! Checked on the mainnet pump AMM binary and the mainnet ANSEM pool (fixtures from
//! scripts/fetch-fixtures.sh, slot 475519213), where 0.61% of the LP is outstanding: a
//! holder of *all* outstanding LP withdraws, and receives 0.61% of the reserves.
mod common;
use anchor_lang::prelude::Pubkey;
use anchor_lang::solana_program::instruction::{AccountMeta, Instruction};
use common::*;
use solana_signer::Signer;
use vouch::constants::*;
use vouch::pump::ata;

fn u64_at(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().unwrap())
}

fn ix_withdraw(fx: &Fx, user: &Pubkey, lp_program: &Pubkey, lp_in: u64) -> Instruction {
    let mut data = vec![183, 18, 70, 156, 148, 109, 161, 34];
    for v in [lp_in, 0, 0] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    Instruction {
        program_id: PUMP_AMM,
        accounts: vec![
            AccountMeta::new(fx.pool, false),
            AccountMeta::new_readonly(AMM_GLOBAL_CONFIG, false),
            AccountMeta::new_readonly(*user, true),
            AccountMeta::new_readonly(fx.mint, false),
            AccountMeta::new_readonly(WSOL, false),
            AccountMeta::new(fx.lp_mint, false),
            AccountMeta::new(ata(user, &fx.mint, &fx.mint_owner), false),
            AccountMeta::new(ata(user, &WSOL, &SPL_TOKEN), false),
            AccountMeta::new(ata(user, &fx.lp_mint, lp_program), false),
            AccountMeta::new(fx.base_vault, false),
            AccountMeta::new(fx.quote_vault, false),
            AccountMeta::new_readonly(SPL_TOKEN, false),
            AccountMeta::new_readonly(TOKEN_2022, false),
            AccountMeta::new_readonly(fx.event_auth, false),
            AccountMeta::new_readonly(PUMP_AMM, false),
        ],
        data,
    }
}

#[test]
fn f5_withdraw_pays_pro_rata_to_pool_lp_supply() {
    let mut env = Env::new();
    let fx = env.load_pump();
    let lp_program = env.svm.get_account(&fx.lp_mint).unwrap().owner;
    let pool0 = env.svm.get_account(&fx.pool).unwrap().data;
    let lp_supply = u64_at(&pool0, 203);
    let outstanding = u64_at(&env.svm.get_account(&fx.lp_mint).unwrap().data, 36);
    let (b0, q0) = (env.token_amount_of(&fx.base_vault), env.token_amount_of(&fx.quote_vault));
    let (pf, cf) = (u64_at(&pool0, 271), u64_at(&pool0, 279));
    assert!(outstanding > 0 && outstanding * 100 < lp_supply, "fixture: ~0.6% outstanding");

    // one holder owns every outstanding LP token (the mint supply stays consistent)
    let h = env.user(10);
    for (mint, prog) in [(fx.mint, fx.mint_owner), (WSOL, SPL_TOKEN), (fx.lp_mint, lp_program)] {
        let ix = ix_create_ata(&h.pubkey(), &h.pubkey(), &mint, &prog);
        env.ok(&[ix], &h, &[]);
    }
    let lp_ata = ata(&h.pubkey(), &fx.lp_mint, &lp_program);
    env.set_token_amount(&lp_ata, outstanding);
    env.next_slot();
    let ix = ix_withdraw(&fx, &h.pubkey(), &lp_program, outstanding);
    let m = env.ok(&[ix], &h, &[]);
    for l in &m.logs {
        if l.contains("Program log") || l.contains("Program data") {
            println!("{l}");
        }
    }

    let db = b0 - env.token_amount_of(&fx.base_vault);
    let dq = q0 - env.token_amount_of(&fx.quote_vault);
    assert_eq!(env.token_amount_of(&ata(&h.pubkey(), &fx.mint, &fx.mint_owner)), db);
    let pool1 = env.svm.get_account(&fx.pool).unwrap().data;
    println!(
        "lp_in {outstanding} of pool.lp_supply {lp_supply} ({:.4}%): base {db} of {b0} ({:.4}%), quote {dq} of {q0} ({:.4}%), \
         parked fees {pf}+{cf}; pool.lp_supply after {}, mint supply after {}",
        outstanding as f64 * 100.0 / lp_supply as f64,
        db as f64 * 100.0 / b0 as f64,
        dq as f64 * 100.0 / q0 as f64,
        u64_at(&pool1, 203),
        u64_at(&env.svm.get_account(&fx.lp_mint).unwrap().data, 36),
    );
    // pro rata to pool.lp_supply (burned LP included), rounded down
    let pro_rata = |r: u64| (r as u128 * outstanding as u128 / lp_supply as u128) as u64;
    assert!(db <= pro_rata(b0) && db + 1 >= pro_rata(b0), "base {db} vs {}", pro_rata(b0));
    // quote: pro rata to the reserve with or without the parked fees, never more
    assert!(dq <= pro_rata(q0) && dq + 1 >= pro_rata(q0 - pf - cf), "quote {dq} vs {}..{}", pro_rata(q0 - pf - cf), pro_rata(q0));
    // the burned LP stays counted: the pool did not hand the holder everything
    assert!(db * 100 < b0 && dq * 100 < q0);
    assert_eq!(u64_at(&pool1, 203), lp_supply - outstanding, "pool.lp_supply drops by the LP burned");
    assert_eq!(u64_at(&env.svm.get_account(&fx.lp_mint).unwrap().data, 36), 0, "the holder's LP was burned");
    assert_eq!(env.token_amount_of(&lp_ata), 0);
}
