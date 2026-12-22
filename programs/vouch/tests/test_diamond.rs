//! Diamond (SPEC §3.6): fixed term, never liquidated on price. One test per property,
//! on the real mainnet pump AMM binary and accounts (every sale is a real `sell_v2`).
mod common;
use anchor_lang::prelude::AccountMeta;
use anchor_lang::solana_program::instruction::Instruction;
use anchor_lang::{solana_program::system_program, InstructionData, ToAccountMetas};
use common::*;
use solana_signer::Signer;
use vouch::constants::*;

type Kp = solana_keypair::Keypair;
type Pk = anchor_lang::prelude::Pubkey;

/// 20 SOL of collateral value backs a 4 SOL Diamond loan (≈ 20% LTV, cap 25%).
const VALUE: u64 = 20 * SOL;
const PRINCIPAL: u64 = 4 * SOL;

fn market_with_diamond(env: &mut Env) -> Fx {
    let fx = env.setup_market(0);
    env.enable_diamond(&fx);
    fresh(env, &fx);
    fx
}

fn fresh(env: &mut Env, fx: &Fx) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
}

fn keeper(env: &Env) -> Kp {
    env.keeper.insecure_clone()
}

fn enter_wind_down(env: &mut Env) {
    let admin = env.admin.insecure_clone();
    let ix = Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::EnterWindDown {}.data(),
        vouch::accounts::AdminConfig { admin: admin.pubkey(), config: config_pda() }.to_account_metas(None),
    );
    env.ok(&[ix], &admin, &[]);
}

fn set_sell_disabled(env: &mut Env, on: bool) {
    let mut g = env.svm.get_account(&AMM_GLOBAL_CONFIG).unwrap();
    g.data[56] = if on { 1 << 4 } else { 0 };
    env.set(AMM_GLOBAL_CONFIG, g);
}

/// Past maturity plus grace, then mark the default.
fn default_loan(env: &mut Env, loan: &Pk) {
    let l = env.dloan(loan);
    let wait = l.term_end + DIAMOND_GRACE_S - env.now;
    env.warp(wait.max(0) + 1);
    let anyone = env.user(1);
    let ix = env.ix_mark_default(loan);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.dloan(loan).status, vouch::DiamondStatus::Defaulted);
}

/// Keeper slice with the CU limit keepers request (clients/ts LIQUIDATE_CU_LIMIT).
fn slice(env: &mut Env, fx: &Fx, loan: &Pk, borrower: &Pk) -> Result<litesvm::types::TransactionMetadata, String> {
    let k = keeper(env);
    let ix = env.ix_sell_slice(fx, &k.pubkey(), loan, borrower);
    env.send(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[])
}

/// Slice every DIAMOND_SLICE_SPACING_S (with the keeper's cranks) until the loan leaves
/// `Defaulted`.
fn slice_until_done(env: &mut Env, fx: &Fx, loan: &Pk, borrower: &Pk) -> u32 {
    let mut n = 0;
    while env.dloan(loan).status == vouch::DiamondStatus::Defaulted {
        env.warp(DIAMOND_SLICE_SPACING_S);
        env.crank(fx);
        env.keeper_samples(fx);
        slice(env, fx, loan, borrower).unwrap();
        env.assert_seller_clean(fx);
        n += 1;
        assert!(n < 60, "default sale did not finish");
    }
    n
}

fn err_of(r: Result<litesvm::types::TransactionMetadata, String>) -> String {
    r.err().expect("expected failure")
}

/// The per-token growth window (§3.7) allows 25% of the cap per hour: space opens out.
fn hour(env: &mut Env, fx: &Fx) {
    env.warp(HOUR);
    env.crank(fx);
    env.next_slot();
}
// ------------------------------------------------------------------------ eligibility

#[test]
fn diamond_is_off_by_default_l1_only_and_admin_raised() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    fresh(&mut env, &fx);
    let admin = env.admin.insecure_clone();
    // the book and the market's DiamondMarket do not exist: no Diamond loan can open
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, VALUE);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 7, u64::MAX);
    env.fails(&[ix], &b, &[], "AccountNotInitialized");
    // only the admin raise path enables it; guardian/attestor cannot
    for who in [env.guardian.insecure_clone(), env.attestor.insecure_clone()] {
        let ix = env.ix_raise_diamond(&fx, &who.pubkey(), env.diamond_args());
        env.fails(&[ix], &who, &[], "Unauthorized");
    }
    // R9-I2: no raise while Config.penalty_bps is above Diamond's 8% (the launch default is 10%)
    let ix = env.ix_set_diamond_book(&admin.pubkey(), DIAMOND_BOOK_MAX_BPS);
    env.ok(&[ix], &admin, &[]);
    assert!(env.account::<vouch::Config>(&config_pda()).penalty_bps > DIAMOND_MAX_PENALTY_BPS);
    let ix = env.ix_raise_diamond(&fx, &admin.pubkey(), env.diamond_args());
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    env.lower_penalty_for_diamond();
    // hard bounds: LTV ≤ 25%, term ≤ 7 d, fee ≥ 0.5%/7 d
    for bad in [
        vouch::DiamondArgs { ltv_bps: DIAMOND_MAX_LTV_BPS + 1, ..env.diamond_args() },
        vouch::DiamondArgs { max_term_days: DIAMOND_MAX_TERM_DAYS + 1, ..env.diamond_args() },
        vouch::DiamondArgs { fee_bps_7d: DIAMOND_FEE_FLOOR_BPS - 1, ..env.diamond_args() },
        vouch::DiamondArgs { fee_min_lamports: DIAMOND_FEE_MIN_LAMPORTS - 1, ..env.diamond_args() },
    ] {
        let ix = env.ix_raise_diamond(&fx, &admin.pubkey(), bad);
        env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    }
    // created but not enabled: still closed
    let ix = env.ix_raise_diamond(&fx, &admin.pubkey(), vouch::DiamondArgs { enabled: false, ..env.diamond_args() });
    env.ok(&[ix], &admin, &[]);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 7, u64::MAX);
    env.fails(&[ix], &b, &[], "DiamondDisabled");
    env.enable_diamond(&fx);
    // R9-I2: an open refuses while the default penalty is back above 8%
    let mut p = env.params();
    p.penalty_bps = DIAMOND_MAX_PENALTY_BPS + 1;
    let ix = env.ix_set_params(p, &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 7, u64::MAX);
    env.fails(&[ix], &b, &[], "ParamOutOfBounds");
    let mut p = env.params();
    p.penalty_bps = DIAMOND_MAX_PENALTY_BPS;
    let ix = env.ix_set_params(p, &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
    env.next_slot();
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 7, u64::MAX);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.dloan(&dloan_pda(&b.pubkey(), &fx.mint, 0)).penalty_bps, DIAMOND_MAX_PENALTY_BPS);

    // guardian can disable instantly (tighten-only); existing loans keep running
    let g = env.guardian.insecure_clone();
    let loosen = vouch::DiamondTightenArgs { fee_bps_7d: Some(DIAMOND_FEE_FLOOR_BPS - 1), ..Default::default() };
    let ix = env.ix_tighten_diamond(&fx, &g.pubkey(), loosen);
    env.fails(&[ix], &g, &[], "NotTightening");
    let ix = env.ix_tighten_diamond(&fx, &g.pubkey(), vouch::DiamondTightenArgs { disable: true, ..Default::default() });
    env.ok(&[ix], &g, &[]);
    let (b2, c2) = (env.user(10), env.tokens_for_value(&fx, VALUE));
    env.fund_tokens(&fx, &b2, c2);
    let ix = env.ix_open_diamond(&fx, &b2.pubkey(), 0, c2, PRINCIPAL, 7, u64::MAX);
    env.fails(&[ix], &b2, &[], "DiamondDisabled");
    assert_eq!(env.dloan(&dloan_pda(&b.pubkey(), &fx.mint, 0)).status, vouch::DiamondStatus::Active);
}

/// Owner spec 2026-12-14 (ops/lug/HIGH-LTV.md §1): the listing default k is 0.76 (Flex debt
/// ≈ 0.19% of R); the shared §3.7 R cap stays 0.5% → 2% (it binds only Diamond, off).
#[test]
fn listing_defaults_match_owner_spec() {
    assert_eq!(DEFAULT_MANIP_K_BPS, 7_600);
    assert_eq!((DEFAULT_CAP_START_R_BPS, DEFAULT_CAP_MAX_R_BPS), (50, 200));
    for tier in [0u8, 1, 2] {
        let mut env = Env::new();
        env.initialize();
        env.open_outside_lp();
        let fx = env.load_pump();
        env.create_seller_accounts(&fx);
        let admin = env.admin.insecure_clone();
        let ix = env.ix_list_market(&fx, env.list_args(tier));
        env.ok(&[ix], &admin, &[]);
        let raw = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
        let o: &vouch::Oracle = anchor_lang::__private::bytemuck::from_bytes(&raw[8..vouch::state::oracle::ORACLE_LEN]);
        assert_eq!(o.manip_k_bps, 7_600, "preset {tier}: listing k");
        // and no DiamondMarket exists after listing (off by default)
        assert!(!env.exists(&diamond_pda(&market_pda(&fx.mint))));
    }
}

// ------------------------------------------------------------------------ open / repay

#[test]
fn open_fee_split_and_full_repay_returns_all_collateral() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (ins0, tre0, vault0) = (env.lamports(&insurance_pda()), env.lamports(&treasury_pda()), env.lamports(&vault_pda()));
    let assets0 = env.pool().total_assets();
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 7);
    let l = env.dloan(&loan);
    let fee = 20_000_000; // 4 SOL × 0.5% × 7/7
    assert_eq!(l.fee_paid, fee);
    assert_eq!((l.principal, l.status), (PRINCIPAL, vouch::DiamondStatus::Active));
    // ≥ 85% of the fee to lenders, 10% insurance, 5% treasury (the Flex interest split)
    let (fl, fi, ft) = (fee * 85 / 100, fee / 10, fee / 20);
    assert_eq!(env.pool().total_assets(), assets0, "the lender 85% is earned over the term, not at open");
    assert_eq!(env.dbook().unearned, fl);
    assert_eq!(env.lamports(&insurance_pda()) - ins0, fi);
    assert_eq!(env.lamports(&treasury_pda()) - tre0, ft);
    assert_eq!(vault0 - env.lamports(&vault_pda()), PRINCIPAL - fl, "vault paid P − fee, kept the lender share");
    assert_eq!(env.pool().total_principal, PRINCIPAL as u128, "Diamond principal is pool principal (rate 0)");
    assert_eq!(env.pool().acc_a, 0, "no interest accrues on Diamond");
    env.assert_mixed_invariants(&fx, &[], &[loan]);
    // full repay any time → Repaid; close returns 100% of the collateral and the rent
    let c = l.collateral;
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.dloan(&loan).status, vouch::DiamondStatus::Repaid);
    assert_eq!(env.pool().total_assets() - assets0, fl as u128, "full repay books the rest of the lender share");
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.token_amount_of(&ata_of(&b.pubkey(), &fx)), c, "every token back");
    assert!(!env.exists(&loan) && !env.exists(&lock_pda(&market_pda(&fx.mint), &b.pubkey())));
    assert_eq!(env.pool().total_principal, 0);
    assert_eq!(env.market(&fx).total_collateral, 0);
    env.assert_mixed_invariants(&fx, &[], &[loan]);
}

#[test]
fn partial_repay_releases_no_collateral() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 3);
    let c = env.dloan(&loan).collateral;
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), SOL);
    env.ok(&[ix], &b, &[]);
    let l = env.dloan(&loan);
    assert_eq!((l.principal, l.collateral, l.status), (PRINCIPAL - SOL, c, vouch::DiamondStatus::Active));
    assert_eq!(env.dbook().principal, PRINCIPAL - SOL);
    // still open: close refuses, nothing leaves the vault
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    env.fails(&[ix], &b, &[], "DebtOutstanding");
    assert_eq!(env.token_amount_of(&l.vault), c);
    // over-payment is never taken
    let before = env.lamports(&b.pubkey());
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), 100 * SOL);
    env.ok(&[ix], &b, &[]);
    assert_eq!(before - env.lamports(&b.pubkey()), PRINCIPAL - SOL + 5_000, "paid the debt + tx fee only");
    env.assert_mixed_invariants(&fx, &[], &[loan]);
}

#[test]
fn fee_minimum_pro_rating_and_max_fee_guard() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    // 1-day minimum loan: the pro-rated fee is below the minimum fee
    let (_, loan) = env.open_diamond(&fx, SOL, MIN_PRINCIPAL, 1);
    assert_eq!(env.dloan(&loan).fee_paid, DIAMOND_FEE_MIN_LAMPORTS);
    // a 3-day 4 SOL loan pays 3/7 of the weekly fee, rounded up
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, VALUE);
    env.fund_tokens(&fx, &b, c);
    let fee3 = vouch::diamond_fee(PRINCIPAL, DIAMOND_FEE_FLOOR_BPS, DIAMOND_FEE_MIN_LAMPORTS, 3).unwrap();
    assert_eq!(fee3, 8_571_429);
    // the attestor raises the fee before the borrower's tx lands: max_fee protects
    let att = env.attestor.insecure_clone();
    let ix = env.ix_tighten_diamond(&fx, &att.pubkey(), vouch::DiamondTightenArgs { fee_bps_7d: Some(100), ..Default::default() });
    env.ok(&[ix], &att, &[]);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 3, fee3);
    env.fails(&[ix], &b, &[], "DiamondFee");
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 3, 2 * fee3);
    env.ok(&[ix], &b, &[]);
    // terms outside 1..=max_term_days and LTV above 25% are refused
    let (b2, c2) = (env.user(10), env.tokens_for_value(&fx, VALUE));
    env.fund_tokens(&fx, &b2, c2);
    for (term, p, err) in [(8u16, PRINCIPAL, "BadTerm"), (0, PRINCIPAL, "BadTerm"), (7, 6 * SOL, "BorrowLimit")] {
        let ix = env.ix_open_diamond(&fx, &b2.pubkey(), 0, c2, p, term, u64::MAX);
        env.fails(&[ix], &b2, &[], err);
    }
    // a guardian `tighten_market` that lowers LTV0 to 10% tightens Diamond too
    let g = env.guardian.insecure_clone();
    let ix = env.ix_tighten(&fx, &g.pubkey(), vouch::TightenArgs { ltv0_bps: Some(1_000), ..Default::default() });
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_open_diamond(&fx, &b2.pubkey(), 0, c2, PRINCIPAL, 7, u64::MAX);
    env.fails(&[ix], &b2, &[], "BorrowLimit");
    let ix = env.ix_open_diamond(&fx, &b2.pubkey(), 0, c2, 3 * SOL / 2, 7, u64::MAX);
    env.ok(&[ix], &b2, &[]);
}

/// D4-L2 / owner decision 6: the default penalty is fixed at open on both products. An
/// admin change of Config.penalty_bps reaches only loans opened after it.
#[test]
fn penalty_is_fixed_at_open_for_both_products() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    // enable_diamond lowered Config.penalty_bps to Diamond's 8% (R9-I2)
    let pen = DIAMOND_MAX_PENALTY_BPS;
    let (fb, flex) = env.open_std_loan(&fx, 7 * SOL, SOL, 30);
    hour(&mut env, &fx);
    let (b, d) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    assert_eq!(env.loan(&flex).penalty_bps, pen);
    assert_eq!(env.dloan(&d).penalty_bps, pen);
    let admin = env.admin.insecure_clone();
    let mut p = env.params();
    p.penalty_bps = 500;
    let ix = env.ix_set_params(p, &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
    // a later loan takes the new penalty; the live ones keep theirs
    hour(&mut env, &fx);
    let (_, d2) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    assert_eq!(env.dloan(&d2).penalty_bps, 500);
    assert_eq!(env.loan(&flex).penalty_bps, pen);
    // the defaulted loan settles at debt × (1 + 8%), not the 5% now in Config
    default_loan(&mut env, &d);
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &d, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    let l = env.dloan(&d);
    assert_eq!(l.status, vouch::DiamondStatus::Repaid);
    assert_eq!(l.penalty_collected, PRINCIPAL * pen as u64 / BPS);
    // the Flex loan, liquidated at expiry, keeps its 8% cap too
    let lf = env.loan(&flex);
    env.warp(lf.term_end + GRACE_S - env.now + 60);
    env.crank_for(&fx, 35 * 60);
    env.keeper_samples(&fx);
    let k = keeper(&env);
    let ix = env.ix_flag(&fx, &flex);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    let ix = env.ix_liquidate(&fx, &k.pubkey(), &flex, &fb.pubkey());
    let m = env.ok(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[]);
    let e: vouch::events::Liquidated = event(&m.logs);
    assert_eq!(e.kind, 4, "expiry sale");
    assert!(
        e.penalty > 0 && e.penalty * BPS <= e.debt_repaid * pen as u64 + BPS,
        "Flex penalty {} on {} repaid is above 8%",
        e.penalty,
        e.debt_repaid
    );
}

/// Owner decision 4: using the grace period costs 1.5× the daily fee rate on the remaining
/// principal, pro-rata, capped at the 24 h grace. It is paid first at repay and split like
/// interest (≥ 85% lenders).
#[test]
fn grace_fee_accrues_pro_rata_and_is_paid_first() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, d) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let l = env.dloan(&d);
    // before maturity nothing is due
    let half = vouch::diamond_grace_fee(PRINCIPAL, l.fee_bps_7d, 12 * 3600).unwrap();
    assert!(half > 0);
    env.warp(l.term_end + 12 * 3600 - env.now);
    // 12 h into the grace: a payment below the fee pays only the fee
    let assets0 = env.pool().total_assets();
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &d, &b.pubkey(), half / 2);
    env.ok(&[ix], &b, &[]);
    let l1 = env.dloan(&d);
    assert_eq!((l1.principal, l1.grace_fee_paid, l1.grace_fee_due), (PRINCIPAL, half / 2, half - half / 2));
    let (lender, _, _) = env.pool().split_interest(half / 2).unwrap();
    // past maturity the upfront fee's lender share is fully earned at this first touch
    assert_eq!(env.pool().total_assets() - assets0, (lender + l.fee_lender) as u128, "lender shares booked");
    // 6 h later a full repay pays the rest of the fee, the 6 h since, then the principal
    env.warp(6 * 3600);
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &d, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    let l2 = env.dloan(&d);
    assert_eq!(l2.status, vouch::DiamondStatus::Repaid);
    let six = vouch::diamond_grace_fee(PRINCIPAL, l.fee_bps_7d, 6 * 3600).unwrap();
    assert_eq!((l2.grace_fee_paid, l2.grace_fee_due), (half + six, 0));
    // a loan cured after its default pays the whole 24 h of grace (no more) plus the penalty
    hour(&mut env, &fx);
    let (b2, d2) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    default_loan(&mut env, &d2);
    env.warp(3 * DAY);
    let ix = env.ix_repay_diamond(&fx, &b2.pubkey(), &d2, &b2.pubkey(), u64::MAX);
    env.ok(&[ix], &b2, &[]);
    let l3 = env.dloan(&d2);
    assert_eq!(l3.status, vouch::DiamondStatus::Repaid);
    assert_eq!(l3.grace_fee_paid, vouch::diamond_grace_fee(PRINCIPAL, l3.fee_bps_7d, DIAMOND_GRACE_S).unwrap());
    assert_eq!(l3.penalty_collected, PRINCIPAL * DIAMOND_MAX_PENALTY_BPS as u64 / BPS);
}

/// Owner decision 3 / D4-L1: the lender share of the upfront fee is earned linearly over
/// the term (keepers may book it as it accrues) and the rest at full repay or maturity.
/// Opening a loan moves no share price, so a deposit just before a large open and a
/// withdrawal just after capture nothing; insurance and treasury are paid at open.
#[test]
fn upfront_fee_is_earned_over_the_term() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let a0 = env.pool().total_assets();
    let ins0 = env.lamports(&insurance_pda());
    let (b, d) = env.open_diamond(&fx, VALUE, PRINCIPAL, 4);
    let l = env.dloan(&d);
    let (fl, fi, _) = env.pool().split_interest(l.fee_paid).unwrap();
    assert_eq!((l.fee_lender, l.fee_lender_booked), (fl, 0));
    assert_eq!(env.pool().total_assets(), a0, "the open moves no share price");
    assert_eq!(env.dbook().unearned, fl);
    assert_eq!(env.lamports(&insurance_pda()) - ins0, fi, "insurance share paid at open");
    // a quarter of the term later anyone books a quarter
    env.warp(DAY);
    let anyone = env.user(1);
    let ix = env.ix_accrue_diamond_fee(&d);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.pool().total_assets() - a0, (fl / 4) as u128);
    assert_eq!(env.dbook().unearned, fl - fl / 4);
    // booking again a slot later adds at most that slot's share
    env.next_slot();
    let ix = env.ix_accrue_diamond_fee(&d);
    env.ok(&[ix], &anyone, &[]);
    assert!(env.dloan(&d).fee_lender_booked - fl / 4 <= fl / 100_000 + 1);
    // an early full repay books the rest
    env.warp(DAY);
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &d, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.pool().total_assets() - a0, fl as u128);
    assert_eq!((env.dbook().unearned, env.dloan(&d).fee_lender_booked), (0, fl));
    // a defaulted loan's fee is fully earned at the mark
    hour(&mut env, &fx);
    let (_, d2) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let fl2 = env.dloan(&d2).fee_lender;
    let a1 = env.pool().total_assets();
    default_loan(&mut env, &d2);
    assert_eq!(env.pool().total_assets() - a1, fl2 as u128);
    assert_eq!(env.dbook().unearned, 0);
}

#[test]
fn one_open_loan_per_wallet_per_market_across_products() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, _) = env.open_diamond(&fx, VALUE, PRINCIPAL, 7);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    let a = ata_of(&b.pubkey(), &fx);
    env.set_token_amount(&a, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 1, c, SOL, 7);
    env.fails(&[ix], &b, &[], "already in use");
}

// ------------------------------------------------------------------------ no price trigger

#[test]
fn no_liquidation_before_maturity_even_at_minus_99pct() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 7);
    let c = env.dloan(&loan).collateral;
    env.move_price(&fx, 1, 100);
    env.crank_dense(&fx, 130);
    env.crank_for(&fx, 2 * 3600);
    env.next_slot();
    let k = keeper(&env);
    let anyone = env.user(5);
    // no Diamond path can sell, flag or auction before maturity + grace
    let ix = env.ix_mark_default(&loan);
    env.fails(&[ix], &anyone, &[], "NotMatured");
    assert!(err_of(slice(&mut env, &fx, &loan, &b.pubkey())).contains("BadLoanStatus"));
    let ix = env.ix_start_diamond_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "BadLoanStatus");
    // no Flex path can even load a Diamond loan (distinct discriminator)
    let flex: Vec<(&str, Instruction, Kp)> = vec![
        ("flag", env.ix_flag(&fx, &loan), k.insecure_clone()),
        ("liquidate", env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey()), k.insecure_clone()),
        ("start_auction", env.ix_start_auction(&fx, &loan), k.insecure_clone()),
        ("execute_protection", env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 2), k.insecure_clone()),
        ("settle_bad_debt", env.ix_settle(&fx, &loan, &b.pubkey()), k.insecure_clone()),
        ("repay", env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), SOL), b.insecure_clone()),
    ];
    for (name, ix, signer) in flex {
        let e = env.send(&[ix_cu(400_000), ix], &signer, &[]).unwrap_err();
        assert!(e.contains("AccountDiscriminatorMismatch") || e.contains("ConstraintHasOne") || e.contains("ConstraintSeeds"), "{name}: {e}");
    }
    // one second before grace ends: still nothing
    let l = env.dloan(&loan);
    env.warp(l.term_end + DIAMOND_GRACE_S - env.now - 1);
    let ix = env.ix_mark_default(&loan);
    env.fails(&[ix], &anyone, &[], "NotMatured");
    // the borrower repays at −99% (principal plus the grace fee) and gets 100% back
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.token_amount_of(&ata_of(&b.pubkey(), &fx)), c);
    assert_eq!(env.pool().bad_debt_total, 0);
}

// ------------------------------------------------------------------------ caps

#[test]
fn diamond_book_cap_is_a_share_of_pool_capital() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let admin = env.admin.insecure_clone();
    let g = env.guardian.insecure_clone();
    // guardian may lower, never raise; admin bounded by 20%
    let ix = env.ix_set_diamond_book(&admin.pubkey(), DIAMOND_BOOK_MAX_BPS + 1);
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    let ix = env.ix_set_diamond_book(&g.pubkey(), DIAMOND_BOOK_MAX_BPS);
    env.ok(&[ix], &g, &[]); // equal is allowed (not a raise)
    // capital 4,000 SOL: 1 bps = 0.4 SOL of book; a 4 SOL loan needs 10 bps
    let ix = env.ix_set_diamond_book(&g.pubkey(), 9);
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_set_diamond_book(&g.pubkey(), 10);
    env.fails(&[ix], &g, &[], "NotTightening");
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, VALUE);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 7, u64::MAX);
    env.fails(&[ix], &b, &[], "DiamondBookCap");
    let ix = env.ix_set_diamond_book(&admin.pubkey(), 10);
    env.ok(&[ix], &admin, &[]);
    let cap = env.pool().total_assets() * 10 / 10_000;
    assert!(cap >= PRINCIPAL as u128);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL, 7, u64::MAX);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.dbook().principal, PRINCIPAL);
    // §3.6.5: the Diamond book is also ≤ 2 × spendable insurance
    let ins = insurance_pda();
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let mut acc = env.svm.get_account(&ins).unwrap();
    acc.lamports = rent + 4 * SOL;
    env.set(ins, acc);
    let ix = env.ix_set_diamond_book(&admin.pubkey(), DIAMOND_BOOK_MAX_BPS);
    env.ok(&[ix], &admin, &[]);
    hour(&mut env, &fx);
    let b2 = env.user(10);
    let c2 = env.tokens_for_value(&fx, VALUE);
    env.fund_tokens(&fx, &b2, c2);
    // 4 SOL on the book + 4.1 SOL > 2 × 4 SOL
    let ix = env.ix_open_diamond(&fx, &b2.pubkey(), 0, c2, PRINCIPAL + SOL / 10, 7, u64::MAX);
    env.fails(&[ix], &b2, &[], "DiamondBookCap");
    let ix = env.ix_open_diamond(&fx, &b2.pubkey(), 0, c2, PRINCIPAL, 7, u64::MAX);
    env.ok(&[ix], &b2, &[]);
    assert_eq!(env.dbook().principal, 2 * PRINCIPAL);
}

/// open_diamond reads the admin's Limits too: the per-loan share of the shared §3.7 cap.
#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins mainnet cap values that devnet-gates scales")]
fn diamond_follows_the_limits_per_loan_share() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_tighten(&fx, &g.pubkey(), vouch::TightenArgs { base_debt_cap: Some(9 * SOL), ..Default::default() });
    env.ok(&[ix], &g, &[]);
    // 10% of the 9 SOL cap
    let mut a = Env::default_limits();
    a.per_loan_cap_bps = MIN_PER_LOAN_CAP_BPS;
    env.set_limits(a);
    env.next_slot();
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 12 * SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, SOL, 7, u64::MAX);
    env.fails(&[ix], &b, &[], "LoanCap");
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, 9 * SOL / 10, 7, u64::MAX);
    env.ok(&[ix], &b, &[]);
}

/// SPEC §3.7: Flex and Diamond draw on the same Market totals, so together they never pass
/// the §3.7 cap; Flex alone is also held under k·f_a·R, which Diamond debt does not use up.
#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins mainnet cap values that devnet-gates scales")]
fn flex_and_diamond_share_the_market_caps() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    // shared cap: base cap 9 SOL (below the 0.5%-of-R tier cap)
    let g = env.guardian.insecure_clone();
    let ix = env.ix_tighten(&fx, &g.pubkey(), vouch::TightenArgs { base_debt_cap: Some(9 * SOL), ..Default::default() });
    env.ok(&[ix], &g, &[]);
    // per-loan ≤ 25% of the cap = 2.25 SOL, and ≤ 2.25 SOL of new Diamond debt per hour
    let (_, d1) = env.open_diamond(&fx, 12 * SOL, 2 * SOL, 7);
    hour(&mut env, &fx);
    let (_, d2) = env.open_diamond(&fx, 12 * SOL, 2 * SOL, 7);
    // Diamond's growth window is its own: in the same hour a second Diamond borrow fails,
    // but a Flex borrow still opens (Market's window counts Flex only)
    let bw = env.user(10);
    let cw = env.tokens_for_value(&fx, 12 * SOL);
    env.fund_tokens(&fx, &bw, cw);
    let ix = env.ix_open_diamond(&fx, &bw.pubkey(), 0, cw, SOL, 7, u64::MAX);
    env.fails(&[ix], &bw, &[], "GrowthWindow");
    // Flex bags stay inside the market's Flex collateral bound (k·f_a·R/LTV0 ≈ 11.5 SOL of
    // spot value at the k ceiling 0.8)
    let (fb, f1) = env.open_std_loan(&fx, 7 * SOL, 2 * SOL, 7);
    assert_eq!(env.dmarket(&fx).window_new_debt, 2 * SOL);
    assert_eq!(env.market(&fx).window_new_debt, 2 * SOL);
    assert_eq!(env.market(&fx).total_debt, 6 * SOL);
    hour(&mut env, &fx);
    let (_, d3) = env.open_diamond(&fx, 12 * SOL, 2 * SOL, 7);
    hour(&mut env, &fx);
    // 8 SOL on the books: neither product may take the market past 9 SOL
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 12 * SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, 2 * SOL, 7, u64::MAX);
    env.fails(&[ix], &b, &[], "DebtCap");
    let cf = env.tokens_for_value(&fx, 38 * SOL / 10);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, cf, 11 * SOL / 10, 7);
    env.fails(&[ix], &b, &[], "DebtCap");
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, SOL, 7, u64::MAX);
    env.ok(&[ix], &b, &[]);
    let m = env.market(&fx);
    assert_eq!(m.total_debt, 9 * SOL);
    assert_eq!(env.dmarket(&fx).debt, 7 * SOL);
    let bd = dloan_pda(&b.pubkey(), &fx.mint, 0);
    env.assert_mixed_invariants(&fx, &[f1], &[d1, d2, d3, bd]);

    // The Flex manipulation cap counts Flex debt and collateral only. At k = 0.38 it is
    // ≈ 4.5 SOL of debt here, below the 7 SOL of Diamond debt and the ≈ 48 SOL of Diamond
    // collateral already on the market; a new Flex loan still opens.
    let ix = env.ix_repay(&fx, &fb.pubkey(), &f1, &fb.pubkey(), u64::MAX);
    env.ok(&[ix], &fb, &[]);
    let ix = env.ix_close(&fx, &fb.pubkey(), &f1, &fb.pubkey());
    env.ok(&[ix], &fb, &[]);
    let admin = env.admin.insecure_clone();
    // half the listing k (0.38): a Flex cap of ≈ 4.5 SOL here, below the 7 SOL of Diamond
    // debt, so the open below proves the Flex cap ignores it (at the full 0.76 the cap is
    // ≈ 9 SOL and the check would pass either way)
    env.set_manip_k(&fx, DEFAULT_MANIP_K_BPS / 2);
    let ix = env.ix_raise(&fx, vouch::RaiseArgs {
        tier: 0,
        ltv0_bps: m.ltv0_bps,
        warn_bps: m.warn_bps,
        lt_bps: m.lt_bps,
        lt_full_bps: m.lt_full_bps,
        max_term_days: m.max_term_days,
        base_debt_cap: 18 * SOL,
        insider_bps: m.insider_bps,
        status: vouch::MarketStatus::Active,
    });
    env.ok(&[ix], &admin, &[]);
    hour(&mut env, &fx);
    let b2 = env.user(10);
    let c2 = env.tokens_for_value(&fx, 5 * SOL);
    env.fund_tokens(&fx, &b2, c2);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, SOL, 7);
    env.ok(&[ix], &b2, &[]);
    let manip = env.market(&fx).debt_cap;
    assert!(manip > SOL && manip < 7 * SOL, "k·f_a·R binds for Flex (cap {manip}) and ignores the Diamond debt");
    // the shared §3.7 cap still counts everything: 7 + 1 SOL on an 18 SOL cap
    assert_eq!(env.market(&fx).total_debt, 8 * SOL);
    let f2 = loan_pda(&b2.pubkey(), &fx.mint, 0);
    env.assert_mixed_invariants(&fx, &[f1, f2], &[d1, d2, d3, bd]);
}

// ------------------------------------------------------------------------ default

#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins mainnet sale-window sizes that devnet-gates scales")]
fn grace_then_default_then_braked_spaced_slices() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    // listing default k: the forced-sale window is small enough that the default sale
    // takes several slices
    env.set_manip_k(&fx, DEFAULT_MANIP_K_BPS);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let c0 = env.dloan(&loan).collateral;
    // maturity passes: grace is free, nothing can happen yet
    let l = env.dloan(&loan);
    env.warp(l.term_end + DIAMOND_GRACE_S - env.now - 5);
    let anyone = env.user(1);
    let ix = env.ix_mark_default(&loan);
    env.fails(&[ix], &anyone, &[], "NotMatured");
    env.warp(6);
    let ix = env.ix_mark_default(&loan);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.dbook().loans_defaulted, 1);
    // a fresh 20% dump: the brake stops the sale instead of feeding it
    env.crank_for(&fx, 40 * 60);
    env.move_price(&fx, 80, 100);
    env.warp(3);
    env.crank(&fx);
    env.next_slot();
    assert!(err_of(slice(&mut env, &fx, &loan, &b.pubkey())).contains("DislocationBrake"));
    // non-keepers cannot slice
    let ix = env.ix_sell_slice(&fx, &anyone.pubkey(), &loan, &b.pubkey());
    env.fails(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &anyone, &[], "Unauthorized");
    // the slow anchor follows a held price; then slices run, one per 600 s per market
    env.crank_for(&fx, 3 * 3600);
    env.keeper_samples(&fx);
    let ins0 = env.lamports(&insurance_pda());
    let k0 = env.lamports(&env.keeper.pubkey());
    let m = slice(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    println!("CU sell_diamond_slice: {}", m.compute_units_consumed);
    assert!(m.compute_units_consumed * 10 <= LIQUIDATE_CU_LIMIT as u64 * 7);
    let l1 = env.dloan(&loan);
    assert!(l1.tokens_sold > 0 && l1.principal < PRINCIPAL, "first slice repaid debt");
    assert_eq!(l1.status, vouch::DiamondStatus::Defaulted, "first slice is window-capped, not the whole debt");
    assert!(env.lamports(&env.keeper.pubkey()) + 5_000 >= k0 + 1_000_000, "keeper fee (1/5 of the slice penalty) paid");
    assert!(env.lamports(&insurance_pda()) > ins0, "insurance share of the penalty");
    env.assert_mixed_invariants(&fx, &[], &[loan]);
    env.next_slot();
    assert!(err_of(slice(&mut env, &fx, &loan, &b.pubkey())).contains("SliceSpacing"));
    let n = 1 + slice_until_done(&mut env, &fx, &loan, &b.pubkey());
    assert!(n >= 2, "sale spread over {n} slices");
    let l = env.dloan(&loan);
    assert_eq!((l.status, l.principal, l.collateral), (vouch::DiamondStatus::Repaid, 0, 0));
    // debt × (1 + π) was sold, everything else went straight back to the borrower
    let back = env.token_amount_of(&ata_of(&b.pubkey(), &fx));
    assert_eq!(back + l.tokens_sold, c0);
    assert!(back > c0 / 2, "most tokens returned ({back} of {c0})");
    assert!(l.penalty_collected > 0);
    env.assert_mixed_invariants(&fx, &[], &[loan]);
    let ix = env.ix_close_diamond(&fx, &anyone.pubkey(), &b.pubkey(), &loan);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.pool().bad_debt_total, 0);
}

/// R7-I2: the grace fee is accrued at the default and the settling slice pays it out of the
/// borrower's surplus (split like interest), not only `repay_diamond`.
#[test]
fn default_sale_returns_surplus_sol_and_rest_to_borrower() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    // half the standard loan: its debt × (1 + π) fits one Diamond share of the sale window
    // (25% of k·f_a·R/LTV0 at the k ceiling 0.8)
    let principal = PRINCIPAL / 2;
    let (b, loan) = env.open_diamond(&fx, VALUE / 2, principal, 2);
    let c0 = env.dloan(&loan).collateral;
    default_loan(&mut env, &loan);
    let grace = env.dloan(&loan).grace_fee_due;
    assert!(grace > 0, "R7-I2: the grace fee is accrued at the default");
    env.crank_for(&fx, 35 * 60);
    env.keeper_samples(&fx);
    let sol0 = env.lamports(&b.pubkey());
    let assets0 = env.pool().total_assets();
    let ins0 = env.lamports(&insurance_pda());
    slice(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    let l = env.dloan(&loan);
    assert_eq!(l.status, vouch::DiamondStatus::Repaid, "a wide window clears the debt in one slice");
    assert_eq!((l.grace_fee_due, l.grace_fee_paid), (0, grace), "R7-I2: the settling slice paid the grace fee");
    // proceeds = debt + penalty + grace fee (+ any surplus SOL, paid to the borrower)
    let surplus = env.lamports(&b.pubkey()) - sol0;
    let pen = principal * DIAMOND_MAX_PENALTY_BPS as u64 / BPS;
    assert_eq!(l.proceeds_total, principal + pen + grace + surplus);
    let p = env.pool();
    let (gl, gi) = (grace * p.lender_share_bps as u64 / 10_000, grace * p.insurance_share_bps as u64 / 10_000);
    let lender_pen = pen - pen / 5 - pen * 2 / 5;
    assert_eq!(p.total_assets() - assets0, (lender_pen + gl) as u128, "lenders: 2/5 of the 8% penalty and their grace share");
    assert_eq!(env.lamports(&insurance_pda()) - ins0, pen * 2 / 5 + gi, "insurance: its penalty and grace shares");
    assert_eq!(env.token_amount_of(&ata_of(&b.pubkey(), &fx)), c0 - l.tokens_sold, "unsold rest returned in the same tx");
    env.assert_mixed_invariants(&fx, &[], &[loan]);
    env.assert_seller_clean(&fx);
}

#[test]
fn post_default_repay_cures_with_the_penalty() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let c0 = env.dloan(&loan).collateral;
    default_loan(&mut env, &loan);
    let ins0 = env.lamports(&insurance_pda());
    let sol0 = env.lamports(&b.pubkey());
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    let pen = PRINCIPAL * DIAMOND_MAX_PENALTY_BPS as u64 / BPS;
    let grace = vouch::diamond_grace_fee(PRINCIPAL, DIAMOND_FEE_FLOOR_BPS, DIAMOND_GRACE_S).unwrap();
    assert_eq!(sol0 - env.lamports(&b.pubkey()), PRINCIPAL + pen + grace + 5_000);
    let (_, gi, _) = env.pool().split_interest(grace).unwrap();
    assert_eq!(env.lamports(&insurance_pda()) - ins0, pen / 5 + pen * 2 / 5 + gi, "keeper fifth goes to insurance");
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.token_amount_of(&ata_of(&b.pubkey(), &fx)), c0);
}

/// A crash to `pct`% of the price, held through the whole default: the floor refuses every
/// slice and every auction fill below the payoff price (D4-H1), the auction opens only once
/// the slice sale has stalled (D4-L3), the final round never goes below the floor (D4-M1),
/// and at the termination bound `settle_diamond` surrenders the unsold lot.
fn crash_and_surrender(env: &mut Env, fx: &Fx, loan: &Pk, b: &Kp, pct: u64) {
    let d0 = env.dloan(loan).defaulted_at;
    env.move_price(fx, pct, 100);
    // the brake holds until the clamped TWAP30 has followed (≈ 6 h at −90%)
    env.crank_for(fx, 6 * 3600 + 1800);
    env.next_slot();
    assert!(err_of(slice(env, fx, loan, &b.pubkey())).contains("DiamondFloor"), "no slice below the payoff price");
    env.crank_for(fx, d0 + DIAMOND_AUCTION_AFTER_S - env.now + 60);
    env.next_slot();
    let anyone = env.user(100);
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    let ix = env.ix_start_diamond_auction(fx, loan);
    env.ok(&[ix], &anyone, &[]);
    // a bid at the crashed market price (under half the floor) is refused in every round
    let l = env.dloan(loan);
    let t = l.collateral / 100;
    let cheap = vouch::floor_proceeds(t, l.floor_q64().unwrap()).unwrap() / 2;
    for _ in 0..2 {
        env.warp(AUCTION_TAIL_S);
        env.crank(fx);
        env.next_slot();
        let ix = env.ix_bid_diamond(fx, &anyone.pubkey(), loan, &b.pubkey(), t, cheap);
        env.fails(&[ix], &anyone, &[], "AuctionPrice");
    }
    // the final round (from 7 d after the default) is floored too
    env.warp(d0 + DIAMOND_FINAL_AFTER_S - 35 * 60 - env.now);
    env.crank_for(fx, 35 * 60);
    env.next_slot();
    let ix = env.ix_bid_diamond(fx, &anyone.pubkey(), loan, &b.pubkey(), t, cheap);
    env.fails(&[ix], &anyone, &[], "AuctionPrice");
    let ix = env.ix_settle_diamond(fx, loan, &b.pubkey());
    env.fails(&[ix], &anyone, &[], "DebtOutstanding");
    // the termination bound: no more fills or slices, settle surrenders the lot
    env.warp(env.dloan(loan).default_ends_at() - env.now);
    env.crank(fx);
    env.next_slot();
    let ix = env.ix_bid_diamond(fx, &anyone.pubkey(), loan, &b.pubkey(), u64::MAX, u64::MAX);
    env.fails(&[ix], &anyone, &[], "AuctionOver");
    let ix = env.ix_settle_diamond(fx, loan, &b.pubkey());
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.dloan(loan).status, vouch::DiamondStatus::Surrendered);
}

/// Recovery slices of a surrendered lot until it is sold out (or `max` tries).
fn recover_until_done(env: &mut Env, fx: &Fx, loan: &Pk, b: &Pk, max: u32) -> u32 {
    let mut n = 0;
    while env.dloan(loan).collateral > 0 && n < max {
        env.warp(DIAMOND_SLICE_SPACING_S);
        env.crank(fx);
        env.keeper_samples(fx);
        slice(env, fx, loan, b).unwrap();
        n += 1;
    }
    n
}

/// D4-H1 (the round-4 exploit): a defaulter holds a −90% dump through the whole default.
/// Nothing sells below the payoff price, so the dumper cannot buy the lot back cheaply;
/// the lot is surrendered, insurance carries the write-off and lenders lose nothing. When
/// the dump unwinds, recovery slices sell the lot at ≥ the frozen floor, all to insurance,
/// which ends up whole (plus the penalty's worth). The borrower never gets a token back.
#[test]
fn held_dump_never_sells_below_the_payoff_and_the_lot_goes_to_insurance() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let c0 = env.dloan(&loan).collateral;
    default_loan(&mut env, &loan);
    let (ins0, p0) = (env.lamports(&insurance_pda()), env.pool());
    crash_and_surrender(&mut env, &fx, &loan, &b, 10);
    let l = env.dloan(&loan);
    assert_eq!((l.principal, l.collateral, l.recover_senior, l.recover_junior), (0, c0, 0, 0));
    let payoff = vouch::diamond_payoff(PRINCIPAL, l.penalty_bps as u64).unwrap();
    assert_eq!(l.recovery_floor_q64, vouch::diamond_floor_q64(payoff, c0).unwrap());
    let p1 = env.pool();
    assert_eq!((p1.tranches[0].assets, p1.tranches[1].assets), (p0.tranches[0].assets, p0.tranches[1].assets), "lenders lose nothing");
    assert_eq!(ins0 - env.lamports(&insurance_pda()), PRINCIPAL, "insurance carries the write-off");
    assert_eq!((env.dmarket(&fx).debt, env.dmarket(&fx).collateral), (0, c0), "the lot stays in the totals");
    assert_eq!(env.token_amount_of(&ata_of(&b.pubkey(), &fx)), 0);
    // no cheap way back for the defaulter
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.fails(&[ix], &b, &[], "BadLoanStatus");
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    env.fails(&[ix], &b, &[], "DebtOutstanding");
    env.assert_mixed_invariants(&fx, &[], &[loan]);
    // the dump unwinds: recovery sells the lot at ≥ the floor, everything to insurance
    env.move_price(&fx, 1_000, 100);
    env.crank_for(&fx, 35 * 60);
    let n = recover_until_done(&mut env, &fx, &loan, &b.pubkey(), 40);
    let l = env.dloan(&loan);
    assert_eq!(l.collateral, 0, "sold out in {n} recovery slices");
    assert!(l.recovered as u128 * vouch::math::Q64 >= c0 as u128 * l.recovery_floor_q64, "never below the floor");
    assert!(env.lamports(&insurance_pda()) >= ins0 + payoff - PRINCIPAL, "insurance whole, plus the penalty's worth");
    let p2 = env.pool();
    assert_eq!((p2.tranches[0].assets, p2.tranches[1].assets), (p0.tranches[0].assets, p0.tranches[1].assets));
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.token_amount_of(&ata_of(&b.pubkey(), &fx)), 0, "the borrower never gets the lot back");
    env.assert_seller_clean(&fx);
}

/// A real crash that stays down (Main's sizing case): no sale recovers anything, the
/// waterfall writes the loan off, insurance holds the tokens, and every recovery slice is
/// refused while the price stays under the frozen floor. A later partial rebound above the
/// floor lets keepers sell the lot (braked, spaced, within the shares) into insurance.
#[test]
fn genuine_crash_that_stays_down_surrenders_and_recovers_only_above_the_floor() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let c0 = env.dloan(&loan).collateral;
    default_loan(&mut env, &loan);
    let (ins0, p0) = (env.lamports(&insurance_pda()), env.pool());
    crash_and_surrender(&mut env, &fx, &loan, &b, 15);
    assert_eq!(env.pool().bad_debt_total - p0.bad_debt_total, PRINCIPAL as u128);
    assert_eq!(env.dbook().losses_total, PRINCIPAL);
    // weeks later, still down: every keeper attempt is refused, the lot stays with insurance
    for _ in 0..3 {
        env.warp(7 * DAY);
        env.crank_for(&fx, 35 * 60);
        env.next_slot();
        assert!(err_of(slice(&mut env, &fx, &loan, &b.pubkey())).contains("DiamondFloor"));
    }
    assert_eq!(env.dloan(&loan).collateral, c0);
    let ins1 = env.lamports(&insurance_pda());
    assert_eq!(ins0 - ins1, PRINCIPAL);
    let p1 = env.pool();
    assert_eq!((p1.tranches[0].assets, p1.tranches[1].assets), (p0.tranches[0].assets, p0.tranches[1].assets));
    // a partial rebound to 40% of the old price (the floor is ≈ 21%): recovery sells
    env.move_price(&fx, 40, 15);
    env.crank_for(&fx, 35 * 60);
    recover_until_done(&mut env, &fx, &loan, &b.pubkey(), 40);
    let l = env.dloan(&loan);
    assert_eq!(l.collateral, 0);
    assert_eq!(env.lamports(&insurance_pda()) - ins1, l.recovered, "all recovery to insurance");
    env.assert_mixed_invariants(&fx, &[], &[loan]);
}

/// D4-H1, insurance short: the write-off reaches junior, and recovery restores junior
/// before insurance gets anything.
#[test]
fn surrender_with_short_insurance_restores_the_tranches_first() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    default_loan(&mut env, &loan);
    let ins = insurance_pda();
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let mut acc = env.svm.get_account(&ins).unwrap();
    acc.lamports = rent + SOL;
    env.set(ins, acc);
    let p0 = env.pool();
    crash_and_surrender(&mut env, &fx, &loan, &b, 10);
    let l = env.dloan(&loan);
    assert_eq!((l.recover_senior, l.recover_junior), (0, PRINCIPAL - SOL), "junior took what insurance could not");
    assert_eq!(p0.tranches[1].assets - env.pool().tranches[1].assets, (PRINCIPAL - SOL) as u128);
    assert_eq!(env.lamports(&ins), rent);
    env.move_price(&fx, 1_000, 100);
    env.crank_for(&fx, 35 * 60);
    recover_until_done(&mut env, &fx, &loan, &b.pubkey(), 40);
    let l = env.dloan(&loan);
    assert_eq!((l.collateral, l.recover_junior), (0, 0));
    assert_eq!(env.pool().tranches[1].assets, p0.tranches[1].assets, "junior restored first");
    assert_eq!(env.lamports(&ins) - rent, l.recovered - (PRINCIPAL - SOL), "the rest to insurance");
    env.assert_mixed_invariants(&fx, &[], &[loan]);
}

#[test]
fn auction_fallback_when_sell_disabled_and_after_the_stuck_bound() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    // quarter-size loans: a fill of debt × (1 + π) at the half-decayed price fits one Diamond
    // share of the sale window (25% of k·f_a·R/LTV0 at the k ceiling 0.8)
    let principal = PRINCIPAL / 4;
    let (b, loan) = env.open_diamond(&fx, VALUE / 4, principal, 1);
    hour(&mut env, &fx);
    let (b2, loan2) = env.open_diamond(&fx, VALUE / 4, principal, 1);
    default_loan(&mut env, &loan);
    default_loan(&mut env, &loan2);
    let anyone = env.user(100);
    env.crank_for(&fx, 35 * 60);
    env.next_slot();
    // too early for the keeperless path while the venue works
    let ix = env.ix_start_diamond_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "AuctionNotReady");
    // pump's sell flag: slices stop, the auction opens at once (F-2)
    set_sell_disabled(&mut env, true);
    assert!(err_of(slice(&mut env, &fx, &loan, &b.pubkey())).contains("VenueDisabled"));
    let ix = env.ix_start_diamond_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    let l = env.dloan(&loan);
    assert_eq!((l.status, l.auction_final), (vouch::DiamondStatus::Auction, false));
    // no bid in the start slot; then a bidder covers debt × (1 + π) and the rest goes home
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    let ix = env.ix_bid_diamond(&fx, &anyone.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    env.fails(&[ix], &anyone, &[], "SameSlot");
    env.warp(AUCTION_TAIL_S / 2);
    let paid0 = env.lamports(&anyone.pubkey());
    let ix = env.ix_bid_diamond(&fx, &anyone.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    env.ok(&[ix], &anyone, &[]);
    let l = env.dloan(&loan);
    assert_eq!(l.status, vouch::DiamondStatus::Repaid);
    let paid = paid0 - env.lamports(&anyone.pubkey());
    assert!(paid >= principal * 108 / 100 && paid < principal * 113 / 100, "paid {paid}");
    assert!(env.token_amount_of(&ata_of(&b.pubkey(), &fx)) > 0, "rest of the lot back to the borrower");
    set_sell_disabled(&mut env, false);
    // stuck bound: 12 h after its default the second loan can be auctioned with the venue up
    let since = env.now - env.dloan(&loan2).defaulted_at;
    env.warp(DIAMOND_AUCTION_AFTER_S - since - 30);
    env.crank(&fx);
    env.next_slot();
    let ix = env.ix_start_diamond_auction(&fx, &loan2);
    env.fails(&[ix], &anyone, &[], "AuctionNotReady");
    env.warp(31);
    env.crank(&fx);
    env.next_slot();
    let ix = env.ix_start_diamond_auction(&fx, &loan2);
    env.ok(&[ix], &anyone, &[]);
    // slices stop once the auction runs
    assert!(err_of(slice(&mut env, &fx, &loan2, &b2.pubkey())).contains("BadLoanStatus"));
    env.next_slot();
    let ix = env.ix_bid_diamond(&fx, &anyone.pubkey(), &loan2, &b2.pubkey(), u64::MAX, 50 * SOL);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.dloan(&loan2).status, vouch::DiamondStatus::Repaid);
    env.assert_mixed_invariants(&fx, &[], &[loan, loan2]);
}

/// Internal review 8, R8-I1: a 1-token bid 1 s before 7 d resets an expired round. That round
/// used to be non-final, which left a 1 s window (7 d + 599 s) to open the final round before
/// the bound let the loan be surrendered. The round that straddles 7 d is now the final one:
/// it runs its full 600 s, takes bids to its end, and only then is the lot surrendered.
#[test]
fn the_round_straddling_seven_days_is_the_final_round() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    default_loan(&mut env, &loan);
    let d0 = env.dloan(&loan).defaulted_at;
    env.crank_for(&fx, 35 * 60);
    env.next_slot();
    // the venue stops selling: the auction opens at once and nobody bids for a week
    set_sell_disabled(&mut env, true);
    let anyone = env.user(100);
    let ix = env.ix_start_diamond_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    assert!(!env.dloan(&loan).auction_final);
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    env.warp(d0 + DIAMOND_FINAL_AFTER_S - 1 - env.now);
    env.crank(&fx);
    env.next_slot();
    let bid1 = |env: &mut Env| {
        let ix = env.ix_bid_diamond(&fx, &anyone.pubkey(), &loan, &b.pubkey(), 1, 10 * SOL);
        env.send(&[ix], &anyone, &[])
    };
    bid1(&mut env).unwrap();
    let l = env.dloan(&loan);
    assert_eq!(l.auction.start_ts, d0 + DIAMOND_FINAL_AFTER_S - 1, "the expired round was reset");
    assert!(l.auction_final, "the round straddling 7 d must be the final one");
    // it runs its full 600 s: still biddable 1 s before its end, no surrender before the bound
    env.warp(AUCTION_TAIL_S - 2);
    env.next_slot();
    let ix = env.ix_settle_diamond(&fx, &loan, &b.pubkey());
    env.fails(&[ix], &anyone, &[], "DebtOutstanding");
    bid1(&mut env).unwrap();
    assert_eq!(env.dloan(&loan).auction.start_ts, d0 + DIAMOND_FINAL_AFTER_S - 1, "the final round never resets");
    // past its end and the bound: no more bids, the lot is surrendered
    env.warp(d0 + DIAMOND_FINAL_AFTER_S + AUCTION_TAIL_S - env.now);
    env.next_slot();
    assert!(err_of(bid1(&mut env)).contains("AuctionOver"));
    let ix = env.ix_settle_diamond(&fx, &loan, &b.pubkey());
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.dloan(&loan).status, vouch::DiamondStatus::Surrendered);
    set_sell_disabled(&mut env, false);
}

/// D4-L3: the keeperless auction does not take over a slice sale that is progressing; it
/// opens only once no slice of the loan has landed for DIAMOND_STALL_S.
#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins mainnet sale-window sizes that devnet-gates scales")]
fn auction_waits_until_the_slice_sale_stalls() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    env.set_manip_k(&fx, DEFAULT_MANIP_K_BPS);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    default_loan(&mut env, &loan);
    let d0 = env.dloan(&loan).defaulted_at;
    // a slice lands 11 h after the default (window-capped: the debt is not yet paid)
    env.crank_for(&fx, d0 + 11 * 3600 - env.now);
    env.keeper_samples(&fx);
    slice(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    assert_eq!(env.dloan(&loan).status, vouch::DiamondStatus::Defaulted);
    // 12 h: past the stuck bound, but the sale is progressing
    env.crank_for(&fx, 3600 + 60);
    env.next_slot();
    let anyone = env.user(10);
    let ix = env.ix_start_diamond_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "AuctionNotReady");
    // two hours without a slice: stalled, the auction may open
    env.crank_for(&fx, DIAMOND_STALL_S - 3600);
    env.next_slot();
    let ix = env.ix_start_diamond_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.dloan(&loan).status, vouch::DiamondStatus::Auction);
}

/// D4-I1: the auction starts from this lot's own exit, not the market's: other collateral
/// on the market (here a Flex loan) does not lower the start price.
#[test]
fn auction_starts_from_the_lots_own_exit() {
    let start = |keep_flex: bool| -> u128 {
        let mut env = Env::new();
        let fx = market_with_diamond(&mut env);
        // same timeline either way; only whether the Flex collateral stays differs
        let (fb, flex) = env.open_std_loan(&fx, 10 * SOL, SOL, 30);
        if !keep_flex {
            let ix = env.ix_repay(&fx, &fb.pubkey(), &flex, &fb.pubkey(), u64::MAX);
            env.ok(&[ix], &fb, &[]);
            let ix = env.ix_close(&fx, &fb.pubkey(), &flex, &fb.pubkey());
            env.ok(&[ix], &fb, &[]);
        }
        hour(&mut env, &fx);
        let (_, d) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
        default_loan(&mut env, &d);
        set_sell_disabled(&mut env, true);
        env.crank_for(&fx, 35 * 60);
        env.next_slot();
        let anyone = env.user(1);
        let ix = env.ix_start_diamond_auction(&fx, &d);
        env.ok(&[ix], &anyone, &[]);
        assert!(env.market(&fx).total_collateral > env.dloan(&d).collateral || !keep_flex);
        env.dloan(&d).auction.start_price_q64
    };
    assert_eq!(start(true), start(false));
}

// ------------------------------------------------------------------------ pause / wind-down

#[test]
fn pauses_match_flex_and_repay_paths_never_pause() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_ALL, 0, false);
    env.ok(&[ix], &g, &[]);
    let b2 = env.user(10);
    let c2 = env.tokens_for_value(&fx, VALUE);
    env.fund_tokens(&fx, &b2, c2);
    let ix = env.ix_open_diamond(&fx, &b2.pubkey(), 0, c2, PRINCIPAL, 1, u64::MAX);
    env.fails(&[ix], &b2, &[], "Paused");
    // default marking and repayment are never paused; selling is (LIQUIDATE)
    default_loan(&mut env, &loan);
    env.crank_for(&fx, 35 * 60);
    env.next_slot();
    let pause = env.account::<vouch::Config>(&config_pda()).liq_pause_until;
    if env.now < pause {
        assert!(err_of(slice(&mut env, &fx, &loan, &b.pubkey())).contains("Paused"));
    }
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    env.ok(&[ix], &b, &[]);
    // the LIQUIDATE scope covers the Diamond sale and auction while armed
    let (b3, loan3) = {
        let ix = env.ix_set_pause(&g.pubkey(), 0, PAUSE_BORROW, false);
        env.ok(&[ix], &g, &[]);
        env.open_diamond(&fx, VALUE, PRINCIPAL, 1)
    };
    default_loan(&mut env, &loan3);
    env.crank_for(&fx, 35 * 60);
    env.next_slot();
    // a second LIQUIDATE activation needs the admin (the guardian's is one-shot, §6.2)
    let admin = env.admin.insecure_clone();
    let ix = env.ix_set_pause(&admin.pubkey(), PAUSE_LIQUIDATE, 0, false);
    env.ok(&[ix], &admin, &[]);
    assert!(err_of(slice(&mut env, &fx, &loan3, &b3.pubkey())).contains("Paused"));
    set_sell_disabled(&mut env, true);
    let anyone = env.user(1);
    let ix = env.ix_start_diamond_auction(&fx, &loan3);
    env.fails(&[ix], &anyone, &[], "Paused");
}

#[test]
fn wind_down_blocks_opens_and_keeps_every_exit() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    hour(&mut env, &fx);
    let (b2, loan2) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    enter_wind_down(&mut env);
    let admin = env.admin.insecure_clone();
    let ix = env.ix_raise_diamond(&fx, &admin.pubkey(), env.diamond_args());
    env.fails(&[ix], &admin, &[], "WindDown");
    let b3 = env.user(10);
    let c3 = env.tokens_for_value(&fx, VALUE);
    env.fund_tokens(&fx, &b3, c3);
    let ix = env.ix_open_diamond(&fx, &b3.pubkey(), 0, c3, PRINCIPAL, 1, u64::MAX);
    env.fails(&[ix], &b3, &[], "WindDown");
    // distribution waits for Diamond principal (it is pool principal)
    let distribute = Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::WindDownDistribute {}.data(),
        vouch::accounts::WindDownDistribute {
            config: config_pda(),
            pool: pool_pda(),
            pool_vault: vault_pda(),
            insurance: insurance_pda(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    let anyone = env.user(1);
    env.fails(&[distribute.clone()], &anyone, &[], "NotDistributing");
    // one borrower repays, the other defaults and is sold down: both exits still work
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    default_loan(&mut env, &loan2);
    env.crank_for(&fx, 35 * 60);
    env.next_slot();
    slice_until_done(&mut env, &fx, &loan2, &b2.pubkey());
    assert_eq!(env.dloan(&loan2).status, vouch::DiamondStatus::Repaid);
    for (bw, l) in [(&b, &loan), (&b2, &loan2)] {
        let ix = env.ix_close_diamond(&fx, &bw.pubkey(), &bw.pubkey(), l);
        env.ok(&[ix], bw, &[]);
    }
    assert_eq!(env.pool().total_principal, 0);
    env.ok(&[distribute], &anyone, &[]);
}

/// Account-substitution: a Diamond loan of another market, a foreign DiamondMarket, a
/// fake book, a non-canonical borrower ATA on a third-party close.
#[test]
fn substituted_diamond_accounts_are_rejected() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (b, loan) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    let anyone = env.user(5);
    // a book at another address: seeds
    let fake = Pk::new_unique();
    let mut ix = env.ix_mark_default(&loan);
    ix.accounts[0] = AccountMeta::new(fake, false);
    env.fails(&[ix], &anyone, &[], "AccountNotInitialized");
    // a vouch-owned copy of the DiamondMarket (Diamond debt and collateral would loosen Flex
    // if subtracted) at another address: Flex refuses it on seeds
    let dm = diamond_pda(&market_pda(&fx.mint));
    let copy = env.svm.get_account(&dm).unwrap();
    env.svm.set_account(fake, copy).unwrap();
    let fl = env.user(10);
    let cf = env.tokens_for_value(&fx, 5 * SOL);
    env.fund_tokens(&fx, &fl, cf);
    let mut ix = env.ix_open(&fx, &fl.pubkey(), &fl.pubkey(), 0, cf, SOL, 7);
    for a in ix.accounts.iter_mut().filter(|a| a.pubkey == dm) {
        a.pubkey = fake;
    }
    env.fails(&[ix], &fl, &[], "ConstraintSeeds");
    // repay with the DiamondMarket swapped for the Market account
    let mut ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), SOL);
    for a in ix.accounts.iter_mut() {
        if a.pubkey == dm {
            a.pubkey = market_pda(&fx.mint);
        }
    }
    assert!(env.send(&[ix], &b, &[]).is_err());
    // third-party close must pay the borrower's canonical ATA
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], &b, &[]);
    let other = Kp::new();
    let ix = ix_create_ata(&anyone.pubkey(), &other.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    let mut ix = env.ix_close_diamond(&fx, &anyone.pubkey(), &b.pubkey(), &loan);
    let canon = ata_of(&b.pubkey(), &fx);
    for a in ix.accounts.iter_mut() {
        if a.pubkey == canon {
            a.pubkey = ata_of(&other.pubkey(), &fx);
        }
    }
    env.fails(&[ix], &anyone, &[], "BadAddress");
}

/// E-1 / F-1 for Diamond: a default slice and a Flex SOFT-2 land in the same dislocated
/// window. The slice takes at most DIAMOND_SALE_SHARE_BPS of the gated dislocation budget
/// (and of the sale window), so the SOFT-2 that follows still passes.
#[test]
fn diamond_slice_leaves_flex_soft2_its_budget_in_the_same_window() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let k = keeper(&env);
    let fb = env.user(10);
    let fc = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &fb, fc);
    // LTV ≈ 18% at open; ≈ 53% (soft band) after the −63% and −5% legs below
    let ix = env.ix_open(&fx, &fb.pubkey(), &fb.pubkey(), 0, fc, 18 * SOL / 10, 30);
    env.ok(&[ix], &fb, &[]);
    let flex = loan_pda(&fb.pubkey(), &fx.mint, 0);
    hour(&mut env, &fx);
    let (db, dl) = env.open_diamond(&fx, VALUE, PRINCIPAL, 1);
    default_loan(&mut env, &dl);
    env.crank_for(&fx, 40 * 60);
    // a sustained crash the slow anchor follows, then a further 5% leg it has not yet
    // followed: dislocated (TWAP30 > spot) but inside the 10% brake
    env.move_price(&fx, 37, 100);
    env.crank_for(&fx, 4 * 3600);
    env.move_price(&fx, 95, 100);
    env.crank_dense(&fx, 130);
    let ix = env.ix_flag(&fx, &flex);
    env.ok(&[ix], &k, &[]);
    assert_eq!(env.loan(&flex).breach_kind, vouch::BreachKind::Soft);
    // put the Flex loan into round 2 (SOFT-2: TWAP_2m confirmation, gated budget)
    let mut l = env.loan(&flex);
    l.liq_rounds = 1;
    l.last_liq_slot = env.slot;
    write_acc(&mut env, &flex, &l);
    env.crank_dense(&fx, 30);
    let ix = env.ix_flag(&fx, &flex);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    let o = |env: &Env| -> (i64, u64) {
        let raw = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
        let o: &vouch::Oracle = anchor_lang::__private::bytemuck::from_bytes(&raw[8..vouch::state::oracle::ORACLE_LEN]);
        (o.budget_start_ts, o.budget_used)
    };
    let d0 = env.dloan(&dl);
    slice(&mut env, &fx, &dl, &db.pubkey()).unwrap();
    let d1 = env.dloan(&dl);
    assert!(d1.tokens_sold > d0.tokens_sold, "the slice sold");
    // clipped to its share of the gated budget: unclipped, this one slice covers the payoff
    assert_eq!(d1.status, vouch::DiamondStatus::Defaulted, "the slice was clipped by its share");
    let (w0, used0) = o(&env);
    assert!(used0 > 0, "dislocated: the slice booked a gain");
    let c0 = env.loan(&flex).collateral;
    let ix = env.ix_liquidate(&fx, &k.pubkey(), &flex, &fb.pubkey());
    env.ok(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[]);
    let (w1, used1) = o(&env);
    assert_eq!(w0, w1, "same dislocation window");
    assert!(used1 > used0, "SOFT-2 booked its gain in the same window");
    assert!(env.loan(&flex).collateral < c0, "SOFT-2 sold");
    env.assert_mixed_invariants(&fx, &[flex], &[dl]);
    env.assert_seller_clean(&fx);
}

fn event<T: anchor_lang::AnchorDeserialize + anchor_lang::Discriminator>(logs: &[String]) -> T {
    use base64::Engine;
    let d = logs
        .iter()
        .filter_map(|l| l.strip_prefix("Program data: "))
        .filter_map(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .find(|d| d.starts_with(T::DISCRIMINATOR))
        .expect("event in the logs");
    T::deserialize(&mut &d[8..]).unwrap()
}

fn flagged_ltv(logs: &[String]) -> u64 {
    event::<vouch::events::Flagged>(logs).ltv_spot_bps
}

/// DIA-4: Flex health, P_orig and the auction price value a Flex loan against the exit of
/// the Flex collateral only. A large Diamond loan on the same coin moves the market's total
/// collateral (and so the exit impact the old code charged every Flex loan) but must not
/// move a Flex loan's LTV, or anyone could push healthy Flex loans over LT with no price move.
#[test]
fn diamond_collateral_does_not_move_flex_health() {
    let mut env = Env::new();
    let fx = market_with_diamond(&mut env);
    let (_fb, flex) = env.open_std_loan(&fx, 7 * SOL, 2 * SOL, 30);
    // −35%: the Flex loan sits at ≈ 45% LTV, inside the warn band and under LT (50%)
    env.move_price(&fx, 65, 100);
    env.crank_for(&fx, 2 * 3600);
    env.next_slot();
    let k = keeper(&env);
    let flag = |env: &mut Env| -> u64 {
        let ix = env.ix_flag(&fx, &flex);
        let m = env.ok(&[ix], &k, &[]);
        env.next_slot();
        flagged_ltv(&m.logs)
    };
    let before = flag(&mut env);
    assert!((4_000..5_000).contains(&before), "Flex LTV {before} bps");
    let c0 = env.market(&fx).total_collateral;
    // the largest Diamond loan one wallet may open here (≈ 25% of the shared cap)
    let (_, d) = env.open_diamond(&fx, 20 * SOL, 4 * SOL, 7);
    let dc = env.dloan(&d).collateral;
    assert_eq!(env.market(&fx).total_collateral, c0 + dc);
    assert!(dc > 2 * c0, "the Diamond collateral dwarfs the Flex book");
    let after = flag(&mut env);
    assert_eq!(after, before, "Diamond collateral moved the Flex LTV");
    let l = env.loan(&flex);
    assert_eq!((l.breach_since, l.breach_kind), (0, vouch::BreachKind::None));
    env.assert_mixed_invariants(&fx, &[flex], &[d]);
}

/// CU per Diamond instruction (README "Compute").
#[test]
fn diamond_compute_units() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let admin = env.admin.insecure_clone();
    let a = admin.pubkey();
    let mut cu = Vec::new();
    let ix = env.ix_set_diamond_book(&a, DIAMOND_BOOK_MAX_BPS);
    cu.push(("set_diamond_book", env.ok(&[ix], &admin, &[]).compute_units_consumed));
    env.lower_penalty_for_diamond();
    let ix = env.ix_raise_diamond(&fx, &a, env.diamond_args());
    cu.push(("raise_diamond", env.ok(&[ix], &admin, &[]).compute_units_consumed));
    let g = env.guardian.insecure_clone();
    let ix = env.ix_tighten_diamond(&fx, &g.pubkey(), vouch::DiamondTightenArgs { fee_bps_7d: Some(60), ..Default::default() });
    cu.push(("tighten_diamond", env.ok(&[ix], &g, &[]).compute_units_consumed));
    fresh(&mut env, &fx);
    // quarter-size loans: the default slice sells the whole debt × (1 + π) inside one Diamond
    // share of the sale window (k ceiling 0.8), so the loan closes
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, VALUE / 4);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open_diamond(&fx, &b.pubkey(), 0, c, PRINCIPAL / 4, 1, u64::MAX);
    cu.push(("open_diamond", env.ok(&[ix_cu(400_000), ix], &b, &[]).compute_units_consumed));
    let loan = dloan_pda(&b.pubkey(), &fx.mint, 0);
    let ix = env.ix_repay_diamond(&fx, &b.pubkey(), &loan, &b.pubkey(), SOL / 10);
    cu.push(("repay_diamond", env.ok(&[ix], &b, &[]).compute_units_consumed));
    hour(&mut env, &fx);
    let (b2, loan2) = env.open_diamond(&fx, VALUE / 4, PRINCIPAL / 4, 1);
    let l = env.dloan(&loan);
    env.warp(l.term_end + DIAMOND_GRACE_S - env.now + 1);
    let anyone = env.user(100);
    let ix = env.ix_mark_default(&loan);
    cu.push(("mark_diamond_default", env.ok(&[ix], &anyone, &[]).compute_units_consumed));
    env.warp(HOUR);
    let ix = env.ix_mark_default(&loan2);
    env.ok(&[ix], &anyone, &[]);
    env.crank_for(&fx, 35 * 60);
    env.keeper_samples(&fx);
    cu.push(("sell_diamond_slice", slice(&mut env, &fx, &loan, &b.pubkey()).unwrap().compute_units_consumed));
    let ix = env.ix_close_diamond(&fx, &b.pubkey(), &b.pubkey(), &loan);
    cu.push(("close_diamond", env.ok(&[ix], &b, &[]).compute_units_consumed));
    set_sell_disabled(&mut env, true);
    let ix = env.ix_start_diamond_auction(&fx, &loan2);
    cu.push(("start_diamond_auction", env.ok(&[ix_cu(400_000), ix], &anyone, &[]).compute_units_consumed));
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    env.warp(60);
    let ix = env.ix_bid_diamond(&fx, &anyone.pubkey(), &loan2, &b2.pubkey(), env.dloan(&loan2).collateral / 10, 50 * SOL);
    cu.push(("bid_diamond_auction", env.ok(&[ix_cu(400_000), ix], &anyone, &[]).compute_units_consumed));
    // settle: a loan with collateral 0 and debt left, written as such (the inline path
    // normally does this; the fallback must still work)
    let mut l2 = env.dloan(&loan2);
    let vault_tokens = env.token_amount_of(&l2.vault);
    let mut m = env.market(&fx);
    let mut dm = env.dmarket(&fx);
    m.total_collateral -= l2.collateral;
    dm.collateral -= l2.collateral;
    l2.collateral = 0;
    write_acc(&mut env, &loan2, &l2);
    write_acc(&mut env, &market_pda(&fx.mint), &m);
    write_acc(&mut env, &diamond_pda(&market_pda(&fx.mint)), &dm);
    env.set_token_amount(&l2.vault, 0);
    let _ = vault_tokens;
    let ix = env.ix_settle_diamond(&fx, &loan2, &b2.pubkey());
    cu.push(("settle_diamond", env.ok(&[ix], &anyone, &[]).compute_units_consumed));
    assert_eq!(env.dloan(&loan2).status, vouch::DiamondStatus::BadDebt);
    for (name, c) in &cu {
        println!("CU {name:<24} {c}");
    }
    for (name, c) in &cu {
        assert!(*c * 10 <= LIQUIDATE_CU_LIMIT as u64 * 7, "{name} used {c} CU");
    }
}

fn write_acc<T: anchor_lang::AccountSerialize>(env: &mut Env, k: &Pk, v: &T) {
    let mut acc = env.svm.get_account(k).unwrap();
    let mut data = Vec::new();
    v.try_serialize(&mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(*k, acc);
}
