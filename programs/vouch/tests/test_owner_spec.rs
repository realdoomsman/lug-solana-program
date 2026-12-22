//! Owner spec 2026-12-14 (ops/lug/OWNER-SPEC.md): no coin-age gate and no wait after listing,
//! the screener reference price at listing (fail closed), one terms set with 83% LTV, and the
//! young-coin FreshBudget (gate, counter, funding instructions, insurance tie).
mod common;
use anchor_lang::{InstructionData, ToAccountMetas};
use common::*;
use anchor_lang::solana_program::instruction::Instruction;
use solana_signer::Signer;
use vouch::constants::*;

/// `Oracle.p_stable_q64`: after the market key, the 64-entry ring and `last`/`prior`.
fn oracle_stable(env: &Env, fx: &Fx) -> u128 {
    let o = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    let off = 8 + 32 + 64 * 48 + 32 + 32;
    u128::from_le_bytes(o[off..off + 16].try_into().unwrap())
}

fn list(env: &mut Env, fx: &Fx, args: vouch::ListArgs) {
    let ix = env.ix_list_market(fx, args);
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
}

fn fresh_ix(who: &anchor_lang::prelude::Pubkey, sweep: bool, amount: u64) -> Instruction {
    let accounts = vouch::accounts::FreshTreasury {
        authority: *who,
        config: config_pda(),
        pool: pool_pda(),
        treasury: treasury_pda(),
        fresh_budget: fresh_budget_pda(),
        system_program: anchor_lang::system_program::ID,
    }
    .to_account_metas(None);
    let data = if sweep { vouch::instruction::SweepToFresh { amount }.data() } else { vouch::instruction::WithdrawFresh { amount }.data() };
    Instruction::new_with_bytes(vouch::ID, &data, accounts)
}

fn set_sweep_ix(who: &anchor_lang::prelude::Pubkey, bps: u16) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::SetFreshSweep { bps }.data(),
        vouch::accounts::SetFreshSweep { admin: *who, config: config_pda(), pool: pool_pda() }.to_account_metas(None),
    )
}

#[test]
fn listing_reference_price_fails_closed_and_tier_is_single() {
    let mut env = Env::new();
    let fx = env.setup_unlisted();
    let admin = env.admin.insecure_clone();
    let base = env.list_args(2);
    for (args, err) in [
        (vouch::ListArgs { ref_price_q64: 0, ..base.clone() }, "ParamOutOfBounds"),
        (vouch::ListArgs { ref_ts: env.now - MAX_REF_AGE_S - 1, ..base.clone() }, "StaleOracle"),
        (vouch::ListArgs { ref_ts: env.now + 1, ..base.clone() }, "StaleOracle"),
        (vouch::ListArgs { tier: 1, ..base.clone() }, "ParamOutOfBounds"),
        (vouch::ListArgs { ltv0_bps: MAX_LTV0_BPS + 1, ..base.clone() }, "ParamOutOfBounds"),
        (vouch::ListArgs { lt_full_bps: base.lt_bps - 1, ..base.clone() }, "ParamOutOfBounds"),
    ] {
        let ix = env.ix_list_market(&fx, args);
        env.fails(&[ix], &admin, &[], err);
    }
    // a reference exactly MAX_REF_AGE_S old and lt_full == lt (whole-position sale) list fine;
    // X above the old 40% insider ceiling is no longer ineligible
    let ref_ts = env.now - MAX_REF_AGE_S;
    list(&mut env, &fx, vouch::ListArgs { ref_ts, insider_bps: 6_000, ..base });
    let m = env.market(&fx);
    assert_eq!((m.tier, m.lt_bps, m.lt_full_bps, m.ltv0_bps), (TIER_ID, 9_000, 9_000, 8_300));
}

#[test]
fn stable_price_starts_at_the_reference_and_caps_borrowing() {
    let mut env = Env::new();
    let fx = env.setup_unlisted();
    // the coin was pumped 2× just before the listing: the screener's reference is half of spot
    let mut args = env.list_args(2);
    let p_mid = {
        let a = env.svm.get_account(&fx.pool).unwrap();
        let vqr = i128::from_le_bytes(a.data[245..261].try_into().unwrap());
        let q = env.token_amount_of(&fx.quote_vault) as i128 + vqr;
        let b = env.token_amount_of(&fx.base_vault) as u128;
        ((q as u128) << 64) / b
    };
    args.ref_price_q64 = p_mid / 2;
    list(&mut env, &fx, args);
    let stable = oracle_stable(&env, &fx);
    assert_eq!(stable, p_mid / 2, "stable price starts at min(spot, reference)");
    // no wait: the next slot can borrow, but only against the reference price
    env.next_slot();
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 4 * SOL);
    env.fund_tokens(&fx, &b, c);
    // 83% of the 4 SOL exit value would be ≈ 3.3 SOL; at the reference it is ≈ 1.6 SOL
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.fails(&[ix], &b, &[], "BorrowLimit");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 3 * SOL / 2, 7);
    env.ok(&[ix], &b, &[]);
}

#[test]
fn young_coin_borrows_in_the_slot_after_listing_from_the_fresh_budget() {
    let mut env = Env::new();
    let fx = env.setup_unlisted();
    // graduated one minute ago, listed now, no seasoning
    let mut args = env.list_args(2);
    args.graduated_at = env.now - 60;
    list(&mut env, &fx, args);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    env.next_slot();
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 4 * SOL);
    env.fund_tokens(&fx, &b, c);
    // empty FreshBudget: young-coin loans are paused
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "FreshBudget");
    // 2 SOL of budget backs up to 2 SOL of young debt
    env.fund_fresh(2 * SOL);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 3 * SOL / 2, 7);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.pool().young_debt, 3 * SOL / 2);
    // a second young loan that would push young debt past the budget is refused
    env.next_slot();
    let b2 = env.user(10);
    env.fund_tokens(&fx, &b2, c);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b2, &[], "FreshBudget");
    // once the coin is 7 d old its new loans no longer need the budget (only young opens are
    // blocked); the first loan still counts as young debt until it is repaid
    env.warp(YOUNG_COIN_AGE_S);
    env.crank(&fx);
    env.next_slot();
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c, SOL, 7);
    env.ok(&[ix], &b2, &[]);
    assert_eq!(env.pool().young_debt, 3 * SOL / 2);
    // repaying the young loan releases its young debt
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), 3 * SOL);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.pool().young_debt, 0);
    env.assert_vault_invariant();
}

#[test]
fn opening_ltv_is_83_percent_of_the_exit_value() {
    let mut env = Env::new();
    let fx = env.setup_market(2);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    // 2.5 SOL: 83% of it stays under the per-loan manipulation cap (≈ 2.4 SOL at k = 0.8)
    let v = 5 * SOL / 2;
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, v);
    env.fund_tokens(&fx, &b, c);
    let max_ok = |env: &mut Env| {
        let (mut lo, mut hi) = (MIN_PRINCIPAL, v);
        while hi - lo > 1_000 {
            let mid = (lo + hi) / 2;
            let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, mid, 7);
            if env.simulate(&[ix], &b, &[]) { lo = mid } else { hi = mid }
        }
        lo
    };
    let max = max_ok(&mut env);
    // 83% of a bag whose exit value is a little under 2.5 SOL (impact + fees, worst creator fee)
    assert!(max > v * 78 / 100 && max <= v * 83 / 100, "max {max}");
}

#[test]
fn fresh_budget_admin_paths() {
    let mut env = Env::new();
    env.setup_market(2);
    let admin = env.admin.insecure_clone();
    let keeper = env.keeper.insecure_clone();
    let stranger = env.user(5);
    // sweep share bounded, admin only
    env.fails(&[set_sweep_ix(&admin.pubkey(), FRESH_SWEEP_MAX_BPS + 1)], &admin, &[], "ParamOutOfBounds");
    env.fails(&[set_sweep_ix(&stranger.pubkey(), 5_000)], &stranger, &[], "Unauthorized");
    env.ok(&[set_sweep_ix(&admin.pubkey(), 5_000)], &admin, &[]);
    // treasury holds 10 SOL of fees
    let mut t = env.svm.get_account(&treasury_pda()).unwrap();
    t.lamports += 10 * SOL;
    env.set(treasury_pda(), t);
    // a keeper may sweep ≤ 50% of the spendable treasury, once a day; strangers never
    env.fails(&[fresh_ix(&stranger.pubkey(), true, SOL)], &stranger, &[], "Unauthorized");
    env.fails(&[fresh_ix(&keeper.pubkey(), true, 5 * SOL + 1)], &keeper, &[], "InsufficientLiquidity");
    env.ok(&[fresh_ix(&keeper.pubkey(), true, 5 * SOL)], &keeper, &[]);
    env.next_slot();
    env.fails(&[fresh_ix(&admin.pubkey(), true, SOL)], &admin, &[], "ParamOutOfBounds");
    env.warp(FRESH_SWEEP_SPACING_S);
    env.ok(&[fresh_ix(&admin.pubkey(), true, SOL)], &admin, &[]);
    // the budget never pulls from insurance or LP equity: insurance unchanged by all of this
    let ins = env.lamports(&insurance_pda());
    // withdrawal: admin only, never below young debt (0 here, so the whole spendable budget)
    let budget = env.lamports(&fresh_budget_pda());
    assert!(budget >= 6 * SOL);
    env.fails(&[fresh_ix(&keeper.pubkey(), false, SOL)], &keeper, &[], "Unauthorized");
    env.ok(&[fresh_ix(&admin.pubkey(), false, SOL)], &admin, &[]);
    assert_eq!(env.lamports(&insurance_pda()), ins);
    env.assert_vault_invariant();
}

#[test]
fn withdrawal_never_goes_below_young_debt() {
    let mut env = Env::new();
    let fx = env.setup_unlisted();
    let mut args = env.list_args(2);
    args.graduated_at = env.now - 3_600;
    list(&mut env, &fx, args);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    env.fund_fresh(3 * SOL);
    env.next_slot();
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 4 * SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.ok(&[ix], &b, &[]);
    let admin = env.admin.insecure_clone();
    // 3 SOL spendable (the top-up paid the rent on top), 2 SOL of young debt: 1 SOL can leave
    let spend = env.lamports(&fresh_budget_pda()) - env.svm.minimum_balance_for_rent_exemption(0);
    let free = spend - 2 * SOL;
    env.fails(&[fresh_ix(&admin.pubkey(), false, free + 1)], &admin, &[], "InsufficientLiquidity");
    env.ok(&[fresh_ix(&admin.pubkey(), false, free)], &admin, &[]);
}

#[test]
fn insurance_backs_at_least_45_percent_of_the_insured_book() {
    let mut env = Env::new();
    let fx = env.setup_market(2);
    // cut insurance to 2 SOL: the insured book may reach 2 / 0.45 ≈ 4.44 SOL
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let mut a = env.svm.get_account(&insurance_pda()).unwrap();
    a.lamports = rent + 2 * SOL;
    env.set(insurance_pda(), a);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let mut opened = 0u64;
    for i in 0..4 {
        let b = env.user(10);
        let c = env.tokens_for_value(&fx, 3 * SOL);
        env.fund_tokens(&fx, &b, c);
        let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
        if opened + 2 * SOL <= 2 * SOL * BPS / DEFAULT_INSURANCE_BOOK_MIN_BPS as u64 {
            env.ok(&[ix], &b, &[]);
            opened += 2 * SOL;
        } else {
            env.fails(&[ix], &b, &[], "BookCap");
            assert!(i >= 2, "two 2 SOL loans fit, the third does not");
        }
        // the next hour: the per-coin growth window (25% of the cap per hour) is not what binds
        env.warp(HOUR);
        env.crank(&fx);
        env.next_slot();
    }
    assert_eq!(opened, 4 * SOL);
}

/// Review 9 follow-up (pump held through a listing): the pool is pumped +44% along its constant
/// product before the listing, the screener reference is the pre-pump price, and a borrower
/// opens in the next slot. The open-time manipulation cap sizes on the reserve at
/// min(spot, TWAP30, stable price) = the reference, i.e. the pre-pump R, not the pumped one
/// (+20% R). TWAP30 alone is the pumped listing sample here.
#[test]
fn manipulation_cap_after_a_pumped_listing_sizes_on_the_reference_price() {
    let mut env = Env::new();
    let fx = env.setup_unlisted();
    let (base0, quote0) = (env.token_amount_of(&fx.base_vault), env.token_amount_of(&fx.quote_vault));
    let p = env.svm.get_account(&fx.pool).unwrap();
    let vqr = i128::from_le_bytes(p.data[245..261].try_into().unwrap());
    let p_ref = ((quote0 as i128 + vqr) as u128) * vouch::math::Q64 / base0 as u128;
    // the borrower's bag, priced before the pump: ≈ 4 SOL at the reference
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 4 * SOL);
    env.fund_tokens(&fx, &b, c);
    // pump: quote × 1.2, base ÷ 1.2 (price × 1.44), held through the listing
    env.move_price(&fx, 120, 100);
    env.set_token_amount(&fx.base_vault, (base0 as u128 * 100 / 120) as u64);
    let mut args = env.list_args(2);
    args.ref_price_q64 = p_ref;
    list(&mut env, &fx, args);
    env.next_slot();
    let fc = env.svm.get_account(&AMM_FEE_CONFIG).unwrap().data;
    let f_a = vouch::pump::attack_fee_bps(&fc, BPS).unwrap();
    // per-loan share (25%) of k·f_a·R at the default k; R ≤ the vault, so these are upper bounds
    let per_loan = |r: u64| vouch::risk::manipulation_cap(r, f_a, DEFAULT_MANIP_K_BPS).unwrap() / 4;
    let (at_ref, pumped) = (per_loan(quote0), per_loan(env.token_amount_of(&fx.quote_vault)));
    let max_ok = |env: &mut Env| {
        let (mut lo, mut hi) = (MIN_PRINCIPAL, 5 * SOL);
        while hi - lo > 100_000 {
            let mid = (lo + hi) / 2;
            let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, mid, 7);
            if env.simulate(&[ix], &b, &[]) { lo = mid } else { hi = mid }
        }
        lo
    };
    let max = max_ok(&mut env);
    // the LTV limit (83% of ≈ 4 SOL at the reference) is above both caps: the cap binds
    assert!(max <= at_ref, "cap sized above the reference-price R: {max} > {at_ref}");
    assert!(max > at_ref * 9 / 10, "the cap, not something else, binds: {max} vs {at_ref}");
    assert!(max * 110 / 100 < pumped, "pumped R would allow {pumped}, got {max}");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, max + 200_000, 7);
    env.fails(&[ix], &b, &[], "LoanCap");
}
