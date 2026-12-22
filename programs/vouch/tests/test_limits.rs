//! Admin-set borrow limits (`set_limits`, `state::Limits`): the launch defaults apply until
//! the Limits PDA exists, `set_limits` is admin-only and bounded, only the PDA may be passed
//! as `limits`, and each limit gates open_loan.
mod common;
use anchor_lang::prelude::Pubkey;
use common::*;
use solana_keypair::Keypair;
use solana_signer::Signer;
use vouch::constants::*;

fn fresh(env: &mut Env, fx: &Fx) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
}

fn hour(env: &mut Env, fx: &Fx) {
    env.warp(HOUR);
    env.crank(fx);
    env.next_slot();
}

/// `Env::setup_market(2)` (TIER terms, 83% LTV0) on an LP pool of `senior + junior` SOL.
fn setup_pool(env: &mut Env, senior: u64, junior: u64) -> Fx {
    env.initialize();
    env.open_outside_lp();
    let fx = env.load_pump();
    let lp = env.user(senior + junior + 10);
    for (t, amt) in [(0u8, senior * SOL), (1, junior * SOL)] {
        let ix = env.ix_deposit(&lp.pubkey(), t, amt);
        env.ok(&[ix], &lp, &[]);
    }
    let ins = insurance_pda();
    let mut acc = env.svm.get_account(&ins).unwrap();
    acc.lamports += 100 * SOL;
    env.set(ins, acc);
    env.create_seller_accounts(&fx);
    let ix = env.ix_list_market(&fx, env.list_args(2));
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    env.warp(72 * HOUR);
    env.crank(&fx);
    env.crank_for(&fx, 35 * 60);
    fx
}

/// A borrower holding collateral worth ≈ `value` lamports at spot.
fn borrower(env: &mut Env, fx: &Fx, value: u64) -> (Keypair, u64) {
    let b = env.user(10);
    let c = env.tokens_for_value(fx, value);
    env.fund_tokens(fx, &b, c);
    (b, c)
}

fn limits(f: impl FnOnce(&mut vouch::LimitsArgs)) -> vouch::LimitsArgs {
    let mut a = Env::default_limits();
    f(&mut a);
    a
}

#[test]
fn defaults_until_set_then_admin_only_and_bounded() {
    let mut env = Env::new();
    let fx = env.setup_market(2);
    assert!(!env.exists(&limits_pda()));
    // anyone may send lamports to the PDA address: it stays a system account, defaults apply
    let donor = env.user(5);
    let ix = anchor_lang::solana_program::system_instruction::transfer(&donor.pubkey(), &limits_pda(), SOL);
    env.ok(&[ix], &donor, &[]);
    fresh(&mut env, &fx);
    let (b, c) = borrower(&mut env, &fx, 4 * SOL);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.ok(&[ix], &b, &[]);

    // admin only
    let x = env.user(10);
    let ix = env.ix_set_limits(Env::default_limits(), &x.pubkey());
    env.fails(&[ix], &x, &[], "Unauthorized");
    // every field is bounded
    let admin = env.admin.insecure_clone();
    for bad in [
        limits(|a| a.token_cap_equity_bps = MIN_TOKEN_CAP_EQUITY_BPS - 1),
        limits(|a| a.token_cap_equity_bps = MAX_TOKEN_CAP_EQUITY_BPS + 1),
        limits(|a| a.per_loan_cap_bps = MIN_PER_LOAN_CAP_BPS - 1),
        limits(|a| a.per_loan_cap_bps = MAX_PER_LOAN_CAP_BPS + 1),
        limits(|a| a.growth_window_bps = MIN_GROWTH_WINDOW_BPS - 1),
        limits(|a| a.growth_window_bps = MAX_GROWTH_WINDOW_BPS + 1),
        limits(|a| a.cap_start_r_bps = MIN_CAP_START_R_BPS - 1),
        limits(|a| a.cap_max_r_bps = MAX_CAP_MAX_R_BPS + 1),
        limits(|a| {
            a.cap_start_r_bps = 150;
            a.cap_max_r_bps = 100;
        }),
        limits(|a| a.insurance_book_min_bps = MIN_INSURANCE_BOOK_MIN_BPS - 1),
        limits(|a| a.insurance_book_min_bps = MAX_INSURANCE_BOOK_MIN_BPS + 1),
    ] {
        let ix = env.ix_set_limits(bad, &admin.pubkey());
        env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    }
    assert!(!env.exists(&limits_pda()) || env.svm.get_account(&limits_pda()).unwrap().data.is_empty());

    // the first call takes over the pre-funded address and stores the values
    let a = limits(|a| {
        a.token_cap_equity_bps = 1_500;
        a.cap_start_r_bps = 100;
    });
    env.set_limits(a.clone());
    let l: vouch::Limits = env.account(&limits_pda());
    assert_eq!(l.version, 1);
    assert_eq!(l.bump, Pubkey::find_program_address(&[SEED_LIMITS], &vouch::ID).1);
    assert_eq!((l.token_cap_equity_bps, l.per_loan_cap_bps, l.growth_window_bps), (1_500, 2_500, 2_500));
    assert_eq!((l.cap_start_r_bps, l.cap_max_r_bps, l.insurance_book_min_bps), (100, 200, 4_500));
    // later calls update in place
    env.next_slot();
    env.set_limits(Env::default_limits());
    let l: vouch::Limits = env.account(&limits_pda());
    assert_eq!(l.token_cap_equity_bps, DEFAULT_TOKEN_CAP_EQUITY_BPS);
    assert_eq!(l.cap_start_r_bps, DEFAULT_CAP_START_R_BPS);
}

#[test]
fn only_the_limits_pda_is_accepted() {
    let mut env = Env::new();
    let fx = env.setup_market(2);
    fresh(&mut env, &fx);
    let (b, c) = borrower(&mut env, &fx, 4 * SOL);
    let with_limits = |env: &Env, k: Pubkey| {
        let mut ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
        ix.accounts.last_mut().unwrap().pubkey = k;
        ix
    };
    // an empty account elsewhere cannot stand in for the (absent) PDA: the seeds constraint
    let ix = with_limits(&env, Pubkey::new_unique());
    env.fails(&[ix], &b, &[], "ConstraintSeeds");
    // nor another program account
    let ix = with_limits(&env, config_pda());
    env.fails(&[ix], &b, &[], "ConstraintSeeds");
    // a client built for the earlier layout (no `limits`) is refused, not given defaults
    let mut ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    ix.accounts.pop();
    env.fails(&[ix], &b, &[], "AccountNotEnoughKeys");
    // once the PDA exists the admin's values apply, and an empty stand-in is still refused
    env.set_limits(limits(|a| a.per_loan_cap_bps = MIN_PER_LOAN_CAP_BPS));
    let ix = with_limits(&env, Pubkey::new_unique());
    env.fails(&[ix], &b, &[], "ConstraintSeeds");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "LoanCap");
}

/// The owner's case: raising the equity share lets a loan open above the old per-coin cap.
#[test]
fn raised_equity_cap_opens_a_loan_beyond_the_old_cap() {
    let mut env = Env::new();
    // 100 SOL of LP capital: the 7.5% equity cap (7.5 SOL) binds below k·f_a·R (≈ 9.5 SOL)
    let fx = setup_pool(&mut env, 60, 40);
    let equity = env.pool().total_assets();
    let old_cap = (equity * DEFAULT_TOKEN_CAP_EQUITY_BPS as u128 / BPS as u128) as u64;
    fresh(&mut env, &fx);
    let (b, c) = borrower(&mut env, &fx, 9 * SOL);
    // 2 SOL > 25% of the 7.5 SOL coin cap
    let p = 2 * SOL;
    assert!(p > old_cap / 4);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, p, 7);
    env.fails(&[ix], &b, &[], "LoanCap");
    env.set_limits(limits(|a| a.token_cap_equity_bps = 1_500));
    env.next_slot();
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, p, 7);
    env.ok(&[ix], &b, &[]);
    let m = env.market(&fx);
    assert_eq!(m.total_debt, p);
    assert!(m.debt_cap > old_cap, "coin cap {} not above the old equity cap {old_cap}", m.debt_cap);
    assert_eq!(env.pool().largest_token_cap, m.debt_cap, "insurance target follows the larger cap");
    // the admin can also lower it: 1% of 100 SOL is below the 2 SOL already lent
    env.set_limits(limits(|a| a.token_cap_equity_bps = MIN_TOKEN_CAP_EQUITY_BPS));
    hour(&mut env, &fx);
    let (b2, c2) = borrower(&mut env, &fx, 2 * SOL);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, SOL / 2, 7);
    env.fails(&[ix], &b2, &[], "DebtCap");
}

#[test]
fn per_loan_share_and_growth_window_follow_limits() {
    let mut env = Env::new();
    let fx = env.setup_market(2);
    fresh(&mut env, &fx);
    // 3 SOL > 25% of the coin cap (k·f_a·R ≈ 9.5 SOL on this fixture)
    let (b1, c1) = borrower(&mut env, &fx, 4 * SOL);
    let ix = env.ix_open(&fx, &b1.pubkey(), &b1.pubkey(), 0, c1, 3 * SOL, 7);
    env.fails(&[ix], &b1, &[], "LoanCap");
    env.set_limits(limits(|a| {
        a.per_loan_cap_bps = 5_000;
        a.growth_window_bps = 5_000;
    }));
    env.next_slot();
    let ix = env.ix_open(&fx, &b1.pubkey(), &b1.pubkey(), 0, c1, 3 * SOL, 7);
    env.ok(&[ix], &b1, &[]);
    let cap = env.market(&fx).debt_cap;
    assert!(3 * SOL > cap / 4 && 3 * SOL <= cap / 2, "cap {cap}");
    // the hourly window holds 50% of the cap: 3 SOL are in it
    let room = cap / 2 - 3 * SOL;
    let (b2, c2) = borrower(&mut env, &fx, 5 * SOL / 2);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, room + SOL / 10, 7);
    env.fails(&[ix], &b2, &[], "GrowthWindow");
    hour(&mut env, &fx);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, room + SOL / 10, 7);
    env.ok(&[ix], &b2, &[]);
    // lowered per-loan share: 1 SOL > 10% of the cap
    env.set_limits(limits(|a| a.per_loan_cap_bps = MIN_PER_LOAN_CAP_BPS));
    hour(&mut env, &fx);
    let (b3, c3) = borrower(&mut env, &fx, 3 * SOL / 2);
    let ix = env.ix_open(&fx, &b3.pubkey(), &b3.pubkey(), 0, c3, SOL, 7);
    env.fails(&[ix], &b3, &[], "LoanCap");
    let ix = env.ix_open(&fx, &b3.pubkey(), &b3.pubkey(), 0, c3, cap / 10, 7);
    env.ok(&[ix], &b3, &[]);
}

/// The young gate only decides which young-coin borrows must fit in the FreshBudget; the
/// loans stay young (young debt, FreshBudget-first write-offs) by the 7-day constant.
#[test]
fn young_gate_follows_limits_without_reclassifying_loans() {
    let mut env = Env::new();
    let fx = env.setup_unlisted();
    // graduated one minute ago, listed now
    let mut args = env.list_args(2);
    args.graduated_at = env.now - 60;
    let ix = env.ix_list_market(&fx, args);
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    env.next_slot();
    let (b, c) = borrower(&mut env, &fx, 4 * SOL);
    // empty FreshBudget, default gate (7 d): young-coin loans wait for the budget
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "FreshBudget");
    // gate off: the loan opens from the main book and still counts as young debt
    env.set_limits(limits(|a| a.young_gate_s = 0));
    env.next_slot();
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.pool().young_debt, SOL);
    // extending it is not gated either
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let ix = env.ix_extend(&fx, &b.pubkey(), &loan, 7);
    env.ok(&[ix], &b, &[]);
    // a 1-hour gate: gated until the coin is an hour old, young (budget-first) after that
    env.set_limits(limits(|a| a.young_gate_s = HOUR as u32));
    env.next_slot();
    let (b2, c2) = borrower(&mut env, &fx, 3 * SOL);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, SOL, 7);
    env.fails(&[ix], &b2, &[], "FreshBudget");
    hour(&mut env, &fx);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, SOL, 7);
    env.ok(&[ix], &b2, &[]);
    let young = env.pool().young_debt;
    assert!(young >= 2 * SOL, "both loans are young debt: {young}");
    // repaying in full releases the young debt the loan was counted with
    let b_principal = env.loan(&loan).principal;
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), 2 * SOL);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
    assert_eq!(env.pool().young_debt, young - b_principal);
    env.assert_vault_invariant();
}

/// A young coin listed `age` seconds after graduation, at the k ceiling (no seasoning: young coins
/// borrow right after listing).
fn young_market(env: &mut Env, age: i64) -> Fx {
    let fx = env.setup_unlisted();
    let mut args = env.list_args(2);
    args.graduated_at = env.now - age;
    let ix = env.ix_list_market(&fx, args);
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    env.next_slot();
    fx
}

fn set_insurance(env: &mut Env, spendable: u64) {
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let mut a = env.svm.get_account(&insurance_pda()).unwrap();
    a.lamports = rent + spendable;
    env.set(insurance_pda(), a);
}

/// R10-L1(a): young debt let in past the FreshBudget while the gate was off stays insured after
/// the gate is widened back to 7 d: only the young debt the budget covers is left out of the
/// insured book.
#[test]
fn unbacked_young_debt_stays_insured_after_the_gate_is_widened() {
    let mut env = Env::new();
    let fx = young_market(&mut env, 60);
    env.fund_fresh(SOL);
    set_insurance(&mut env, SOL);
    // gate off: 3 SOL of young debt against 1 SOL of budget (insured book 2 SOL × 45% ≤ 1 SOL)
    env.set_limits(limits(|a| a.young_gate_s = 0));
    for i in 0..2 {
        if i > 0 {
            hour(&mut env, &fx);
        }
        let (b, c) = borrower(&mut env, &fx, 3 * SOL);
        let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 3 * SOL / 2, 30);
        env.ok(&[ix], &b, &[]);
    }
    assert_eq!(env.pool().young_debt, 3 * SOL);
    // the coin is now ≥ 7 d old and the gate back at 7 d
    env.warp(YOUNG_COIN_AGE_S);
    env.crank(&fx);
    env.next_slot();
    env.set_limits(Env::default_limits());
    env.next_slot();
    // a non-young 1 SOL open: insured book 4 − min(3, 1) = 3 SOL × 45% > ≈ 1 SOL of insurance.
    // Leaving all young debt out (the release's rule) would see 1 SOL and let it through
    let (b, c) = borrower(&mut env, &fx, 2 * SOL);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "BookCap");
    // the budget topped up to cover the young book: the same open passes
    env.fund_fresh(2 * SOL);
    env.next_slot();
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.ok(&[ix], &b, &[]);
}

/// R10-L1(b): a gated young loan can still extend after ungated young loans overdrew the budget;
/// the extension that would itself push a covered young book past the budget is still refused.
#[test]
fn gated_young_loan_extends_while_others_overdraw_the_budget() {
    let mut env = Env::new();
    let fx = young_market(&mut env, 2 * HOUR);
    env.fund_fresh(SOL);
    env.set_limits(limits(|a| a.young_gate_s = DAY as u32));
    env.next_slot();
    // A: gated (coin 2 h old), fits the 1 SOL budget
    let (a, ca) = borrower(&mut env, &fx, 2 * SOL);
    let ix = env.ix_open(&fx, &a.pubkey(), &a.pubkey(), 0, ca, SOL / 2, 7);
    env.ok(&[ix], &a, &[]);
    // past the 1-day gate (still young): B borrows past the budget, ungated
    env.warp(DAY);
    env.crank(&fx);
    env.next_slot();
    let (b, cb) = borrower(&mut env, &fx, 3 * SOL);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, cb, 3 * SOL / 2, 7);
    env.ok(&[ix], &b, &[]);
    let fresh = env.lamports(&fresh_budget_pda()) - env.svm.minimum_balance_for_rent_exemption(0);
    assert!(env.pool().young_debt > fresh, "the budget is overdrawn by ungated young debt");
    // A extends (the release refused every gated young extension while the budget was overdrawn)
    let loan_a = loan_pda(&a.pubkey(), &fx.mint, 0);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let ix = env.ix_extend(&fx, &a.pubkey(), &loan_a, 7);
    env.ok(&[ix], &a, &[]);
    assert!(env.loan(&loan_a).principal > SOL / 2, "interest capitalised");
}

/// R10-L1(b), the other side: with the young book covered, an extension whose capitalised interest
/// pushes it past the budget is refused (R9-L2), as in the release.
#[test]
fn extension_that_overdraws_the_budget_is_refused() {
    let mut env = Env::new();
    let fx = young_market(&mut env, 60);
    env.fund_fresh(SOL);
    // a young loan of exactly the budget (default gate): any capitalised interest overdraws it
    let (a, ca) = borrower(&mut env, &fx, 2 * SOL);
    let fresh = env.lamports(&fresh_budget_pda()) - env.svm.minimum_balance_for_rent_exemption(0);
    let ix = env.ix_open(&fx, &a.pubkey(), &a.pubkey(), 0, ca, fresh, 7);
    env.ok(&[ix], &a, &[]);
    let loan_a = loan_pda(&a.pubkey(), &fx.mint, 0);
    env.warp(DAY);
    env.crank(&fx);
    env.next_slot();
    let ix = env.ix_extend(&fx, &a.pubkey(), &loan_a, 7);
    env.fails(&[ix], &a, &[], "FreshBudget");
}

#[test]
fn insurance_floor_follows_limits() {
    let mut env = Env::new();
    let fx = env.setup_market(2);
    // 2 SOL of spendable insurance: at 45% the insured book may reach ≈ 4.44 SOL, at 30% ≈ 6.67
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let mut a = env.svm.get_account(&insurance_pda()).unwrap();
    a.lamports = rent + 2 * SOL;
    env.set(insurance_pda(), a);
    fresh(&mut env, &fx);
    for _ in 0..2 {
        let (b, c) = borrower(&mut env, &fx, 3 * SOL);
        let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
        env.ok(&[ix], &b, &[]);
        hour(&mut env, &fx);
    }
    let (b, c) = borrower(&mut env, &fx, 3 * SOL);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.fails(&[ix], &b, &[], "BookCap");
    env.set_limits(limits(|a| a.insurance_book_min_bps = MIN_INSURANCE_BOOK_MIN_BPS));
    env.next_slot();
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.pool().total_principal, 6 * SOL as u128);
}
