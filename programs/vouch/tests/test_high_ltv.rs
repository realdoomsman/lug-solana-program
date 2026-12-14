//! Launch terms (owner spec 2026-12-14): one Flex loan type up to 83% of the bag's exit value,
//! LT = LT_full = 90% (every breach is a HARD whole-position sale of debt × (1 + π), the rest
//! of the tokens back), π = 10% paid only out of the surplus, the §6.10 waterfall for a gap,
//! the self-dump attack at the default manipulation k, and the young-coin FreshBudget that
//! takes a young loan's write-off ahead of the waterfall. Real pump AMM binary (LiteSVM).
mod common;
use anchor_lang::prelude::AccountMeta;
use anchor_lang::solana_program::instruction::Instruction;
use common::*;
use solana_signer::Signer;
use vouch::constants::*;
use vouch::pump::ata;

type Kp = solana_keypair::Keypair;
type Pk = anchor_lang::prelude::Pubkey;

const LAUNCH: u8 = 2;
const TERM: u16 = 7;
const TX_FEE: u64 = 5_000;

fn fresh(env: &mut Env, fx: &Fx) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
}

/// Two cranks and the flag 3 s apart in distinct slots (HARD confirmation pair and sale
/// anchor fresh), then the next slot for the sale.
fn confirm_and_flag(env: &mut Env, fx: &Fx, loan: &Pk) {
    for _ in 0..2 {
        env.warp(3);
        env.crank(fx);
    }
    env.warp(3);
    let ix = env.ix_flag(fx, loan);
    let k = env.keeper.insecure_clone();
    env.ok(&[ix], &k, &[]);
    env.next_slot();
}

/// Keeper liquidation at LIQUIDATE_CU_LIMIT; must leave ≥ 30% of it unused.
fn liquidate(env: &mut Env, fx: &Fx, loan: &Pk, borrower: &Pk) -> Result<litesvm::types::TransactionMetadata, String> {
    let k = env.keeper.insecure_clone();
    let ix = env.ix_liquidate(fx, &k.pubkey(), loan, borrower);
    let r = env.send(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[]);
    if let Ok(m) = &r {
        assert!(m.compute_units_consumed * 10 <= LIQUIDATE_CU_LIMIT as u64 * 7, "liquidate used {} CU", m.compute_units_consumed);
    }
    r
}

fn debt_now(env: &Env, loan: &Pk) -> u64 {
    let l = env.loan(loan);
    vouch::state::loan::owed(l.principal, l.rate_bps, l.t0, l.term_end, env.now).unwrap().debt()
}

/// Largest principal `open_loan` accepts for `c` tokens (simulated), with the borrower funded.
fn max_borrow(env: &mut Env, fx: &Fx, b: &Kp, c: u64) -> u64 {
    let ok = |env: &mut Env, p: u64| {
        let ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, p, TERM);
        env.simulate(&[ix], b, &[])
    };
    let (mut lo, mut hi) = (MIN_PRINCIPAL, env.spot_value(fx, c));
    assert!(ok(env, lo), "a minimum loan must fit");
    assert!(!ok(env, hi), "100% of the spot value must not");
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if ok(env, mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// A borrower with `value` lamports of tokens borrowing the most the program allows.
fn open_max(env: &mut Env, fx: &Fx, value: u64) -> (Kp, Pk, u64) {
    fresh(env, fx);
    let b = env.user(10);
    let c = env.tokens_for_value(fx, value);
    env.fund_tokens(fx, &b, c);
    let p = max_borrow(env, fx, &b, c);
    let ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, p, TERM);
    env.ok(&[ix], &b, &[]);
    (b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0), c)
}

fn share_price_not_lower(p0: &vouch::Pool, p1: &vouch::Pool, t: usize) -> bool {
    p1.tranches[t].assets * p0.tranches[t].shares >= p0.tranches[t].assets * p1.tranches[t].shares
}

// ------------------------------------------------------------------ (a) borrow limit
#[test]
fn borrow_limit_is_83_percent_of_exit_value() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    fresh(&mut env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, SOL);
    env.fund_tokens(&fx, &b, c);
    let max = max_borrow(&mut env, &fx, &b, c);
    let exit = env.spot_value(&fx, c);
    let ratio = max as u128 * BPS as u128 / exit as u128;
    assert!((7_800..=8_300).contains(&ratio), "max {max} of exit {exit}: {ratio} bps");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, max + 1, TERM);
    env.fails(&[ix], &b, &[], "BorrowLimit");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, max, TERM);
    env.ok(&[ix], &b, &[]);
    let l = env.loan(&loan_pda(&b.pubkey(), &fx.mint, 0));
    assert_eq!((l.principal, l.collateral, l.penalty_bps), (max, c, DEFAULT_PENALTY_BPS));
}

// ------------------------------------------------------------------ (b) HARD at LT
/// Step the price down 0.3% at a time until the flag records a HARD breach: the loan is then
/// just past debt / 0.90, so debt × 1.1 leaves a sliver of tokens.
fn step_to_hard(env: &mut Env, fx: &Fx, loan: &Pk) {
    for step in 0.. {
        assert!(step < 100, "never breached");
        env.move_price(fx, 997, 1_000);
        confirm_and_flag(env, fx, loan);
        if env.loan(loan).breach_kind == vouch::BreachKind::Hard {
            return;
        }
    }
}

#[test]
fn hard_sale_at_lt_sells_debt_plus_penalty_and_returns_the_rest() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    let (b, loan, c) = open_max(&mut env, &fx, SOL);
    step_to_hard(&mut env, &fx, &loan);
    let k = env.keeper.pubkey();
    let (ins0, keeper0, b_sol0) = (env.lamports(&insurance_pda()), env.lamports(&k), env.lamports(&b.pubkey()));
    let p0 = env.pool();
    let debt = debt_now(&env, &loan);
    let meta = liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    println!("HARD liquidate CU: {}", meta.compute_units_consumed);
    let l = env.loan(&loan);
    assert_eq!((l.status, l.collateral), (vouch::LoanStatus::Repaid, 0));
    let back = env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner));
    assert!(back > 0 && back < c / 10, "the rest of the bag comes back: {back} of {c}");
    // π = 10% of the debt, from the surplus: keeper 1/5, insurance 2/5 (+ its interest cut)
    let pen = debt / 10;
    let keeper_fee = env.lamports(&k) + TX_FEE - keeper0;
    assert!(keeper_fee <= pen / 5 && keeper_fee + 2 >= pen / 5, "keeper fee {keeper_fee} vs π/5 {}", pen / 5);
    assert!(env.lamports(&insurance_pda()) - ins0 >= pen * 2 / 5 - 2);
    assert!(env.lamports(&b.pubkey()) >= b_sol0, "any SOL surplus goes to the borrower");
    let p1 = env.pool();
    assert!(share_price_not_lower(&p0, &p1, 0) && share_price_not_lower(&p0, &p1, 1));
    assert_eq!(p1.bad_debt_total, p0.bad_debt_total);
    env.assert_vault_invariant();
    env.assert_collateral_invariant(&fx, &[loan]);
}

/// The smallest loan (MIN_PRINCIPAL, 0.02 SOL) at 83%, sold at the trigger: π = 10% of the
/// debt is ~0.002 SOL, so π/5 would not pay the keeper for the sale; the keeper gets
/// min(KEEPER_FEE_MIN, penalty) (≈ the whole penalty) instead, the debt is repaid, the rest of
/// the bag comes back, and the sale fits in 70% of LIQUIDATE_CU_LIMIT.
#[test]
fn dust_loan_hard_sale_pays_the_keeper_minimum() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    let (b, loan, c) = open_max(&mut env, &fx, MIN_PRINCIPAL * 100 / 80);
    let principal = env.loan(&loan).principal;
    assert!((MIN_PRINCIPAL..MIN_PRINCIPAL * 11 / 10).contains(&principal), "a dust loan: {principal}");
    step_to_hard(&mut env, &fx, &loan);
    let k = env.keeper.pubkey();
    let (ins0, keeper0, b_sol0) = (env.lamports(&insurance_pda()), env.lamports(&k), env.lamports(&b.pubkey()));
    let p0 = env.pool();
    let debt = debt_now(&env, &loan);
    let pen = debt / 10;
    assert!(pen / 5 < KEEPER_FEE_MIN, "π/5 {} is under the minimum", pen / 5);
    let meta = liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    println!("dust HARD liquidate CU: {}", meta.compute_units_consumed);
    let l = env.loan(&loan);
    assert_eq!((l.status, l.collateral), (vouch::LoanStatus::Repaid, 0), "debt repaid");
    let back = env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner));
    assert!(back > 0 && back < c / 10, "the rest of the bag comes back: {back} of {c}");
    let keeper_fee = env.lamports(&k) + TX_FEE - keeper0;
    assert_eq!(keeper_fee, KEEPER_FEE_MIN.min(pen), "the keeper minimum, out of the penalty");
    assert!(keeper_fee > TX_FEE, "the keeper's share pays for its transaction");
    // the rest of the penalty (if any) splits 1:1 between insurance and lenders
    assert!(env.lamports(&insurance_pda()) - ins0 >= pen.saturating_sub(KEEPER_FEE_MIN) / 2);
    assert!(env.lamports(&b.pubkey()) >= b_sol0);
    let p1 = env.pool();
    assert!(share_price_not_lower(&p0, &p1, 0) && share_price_not_lower(&p0, &p1, 1));
    assert_eq!(p1.bad_debt_total, p0.bad_debt_total);
    env.assert_vault_invariant();
    env.assert_collateral_invariant(&fx, &[loan]);
}

// ------------------------------------------------------------------ (c) gap rug
#[test]
fn gap_rug_pays_no_penalty_and_insurance_takes_the_shortfall() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    let (b, loan, _) = open_max(&mut env, &fx, SOL);
    env.move_price(&fx, 50, 100); // the bag is now worth ≈ 60% of the debt
    confirm_and_flag(&mut env, &fx, &loan);
    assert_eq!(env.loan(&loan).breach_kind, vouch::BreachKind::Hard);
    let k = env.keeper.pubkey();
    let (ins0, keeper0, b_sol0) = (env.lamports(&insurance_pda()), env.lamports(&k), env.lamports(&b.pubkey()));
    let p0 = env.pool();
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    let l = env.loan(&loan);
    assert_eq!((l.status, l.collateral), (vouch::LoanStatus::BadDebt, 0), "the whole bag sold, the gap written off inline");
    assert_eq!(env.lamports(&k) + TX_FEE, keeper0, "no penalty, so no keeper fee, on a sale short of the debt");
    assert_eq!(env.lamports(&b.pubkey()), b_sol0, "nothing to the borrower");
    assert_eq!(env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner)), 0);
    let p1 = env.pool();
    assert!(env.lamports(&insurance_pda()) < ins0, "insurance pays the shortfall");
    assert!(p1.bad_debt_total > p0.bad_debt_total);
    // insurance covers it whole: neither tranche's share price moves down
    assert!(share_price_not_lower(&p0, &p1, 0), "senior share price unchanged");
    assert!(share_price_not_lower(&p0, &p1, 1), "junior share price unchanged");
    env.assert_vault_invariant();
    env.assert_collateral_invariant(&fx, &[loan]);
}

// ------------------------------------------------------------------ (d) self-dump attack
fn ix_swap(fx: &Fx, user: &Pk, buy: bool, amount: u64, limit: u64) -> Instruction {
    let disc: [u8; 8] = if buy { [184, 23, 238, 97, 103, 197, 211, 61] } else { IX_AMM_SELL_V2 };
    let mut data = disc.to_vec();
    data.extend_from_slice(&amount.to_le_bytes());
    data.extend_from_slice(&limit.to_le_bytes());
    Instruction {
        program_id: PUMP_AMM,
        accounts: vec![
            AccountMeta::new(fx.pool, false),
            AccountMeta::new(*user, true),
            AccountMeta::new_readonly(AMM_GLOBAL_CONFIG, false),
            AccountMeta::new_readonly(fx.mint, false),
            AccountMeta::new_readonly(WSOL, false),
            AccountMeta::new(ata(user, &fx.mint, &fx.mint_owner), false),
            AccountMeta::new(ata(user, &WSOL, &SPL_TOKEN), false),
            AccountMeta::new(fx.base_vault, false),
            AccountMeta::new(fx.quote_vault, false),
            AccountMeta::new_readonly(fx.mint_owner, false),
            AccountMeta::new_readonly(SPL_TOKEN, false),
            AccountMeta::new_readonly(anchor_lang::solana_program::system_program::ID, false),
            AccountMeta::new(amm_uva(user), false),
            AccountMeta::new_readonly(AMM_FEE_CONFIG, false),
            AccountMeta::new(fx.buyback, false),
            AccountMeta::new_readonly(fx.event_auth, false),
            AccountMeta::new_readonly(PUMP_AMM, false),
        ],
        data,
    }
}

fn ix_init_uva(fx: &Fx, user: &Pk) -> Instruction {
    Instruction {
        program_id: PUMP_AMM,
        accounts: vec![
            AccountMeta::new(*user, true),
            AccountMeta::new_readonly(*user, false),
            AccountMeta::new(amm_uva(user), false),
            AccountMeta::new_readonly(anchor_lang::solana_program::system_program::ID, false),
            AccountMeta::new_readonly(fx.event_auth, false),
            AccountMeta::new_readonly(PUMP_AMM, false),
        ],
        data: vec![94, 6, 202, 115, 255, 96, 232, 183],
    }
}

/// (quote_effective, base) of the pool: the mid price is their ratio.
fn reserves(env: &Env, fx: &Fx) -> (u128, u128) {
    let b = env.token_amount_of(&fx.base_vault) as u128;
    let v = env.token_amount_of(&fx.quote_vault) as i128;
    let p = env.svm.get_account(&fx.pool).unwrap();
    let vqr = i128::from_le_bytes(p.data[245..261].try_into().unwrap());
    ((v + vqr) as u128, b)
}

/// Attacker equity at the pre-attack mid price: SOL + WSOL + tokens (wallet and loan vault)
/// − debt still owed.
fn equity(env: &Env, fx: &Fx, a: &Pk, loan: Option<&Pk>, (qe0, b0): (u128, u128)) -> i128 {
    let mut tokens = env.token_amount_of(&ata(a, &fx.mint, &fx.mint_owner)) as u128;
    let mut debt = 0u64;
    if let Some(l) = loan {
        tokens += env.loan(l).collateral as u128;
        debt = debt_now(env, l);
    }
    let wsol = env.token_amount_of(&ata(a, &WSOL, &SPL_TOKEN)) as i128;
    env.lamports(a) as i128 + wsol + (tokens * qe0 / b0) as i128 - debt as i128
}

/// The borrower opens as large a loan as the program allows (83% of the bag, clamped by the
/// per-loan share of k·f_a·R_locked at the default k), dumps just enough to push its own loan
/// through LT, lets the keeper sell the bag at the dumped price, buys its tokens back and
/// closes the loan (rent back). It ends with fewer lamports than it started with, and
/// lenders and insurance lose nothing.
#[test]
fn self_dump_at_max_ltv_does_not_pay_and_lenders_stay_whole() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    env.set_manip_k(&fx, DEFAULT_MANIP_K_BPS);
    fresh(&mut env, &fx);
    let a = env.user(10);
    let (qe0, b0) = reserves(&env, &fx);
    let c = env.tokens_for_value(&fx, 3 * SOL);
    let c = c.min((b0 / 20) as u64);
    env.fund_tokens(&fx, &a, c);
    let ix = ix_create_ata(&a.pubkey(), &a.pubkey(), &WSOL, &SPL_TOKEN);
    env.ok(&[ix], &a, &[]);
    let ix = ix_init_uva(&fx, &a.pubkey());
    env.ok(&[ix], &a, &[]);
    let wsol = ata(&a.pubkey(), &WSOL, &SPL_TOKEN);
    env.set_token_amount(&wsol, (qe0 / 4) as u64);
    fresh(&mut env, &fx);
    let p = max_borrow(&mut env, &fx, &a, c);
    // smallest dump that takes the bag's value under debt / 0.90 (mid ∝ 1/base², plus 3%)
    let ltv = p as f64 / env.spot_value(&fx, c) as f64;
    let fall = 0.97 * ltv * BPS as f64 / TIER.lt_bps as f64;
    let dump = ((b0 as f64) * (1.0 / fall.sqrt() - 1.0)) as u64;
    env.set_token_amount(&ata(&a.pubkey(), &fx.mint, &fx.mint_owner), c + dump);
    let loan = loan_pda(&a.pubkey(), &fx.mint, 0);
    let e0 = equity(&env, &fx, &a.pubkey(), None, (qe0, b0));
    let (pool0, ins0) = (env.pool(), env.lamports(&insurance_pda()));
    let mut txs = 0;

    let ix = env.ix_open(&fx, &a.pubkey(), &a.pubkey(), 0, c, p, TERM);
    env.ok(&[ix], &a, &[]);
    let ix = ix_swap(&fx, &a.pubkey(), false, dump, 0);
    env.ok(&[ix], &a, &[]);
    txs += 2;
    confirm_and_flag(&mut env, &fx, &loan);
    assert_eq!(env.loan(&loan).breach_kind, vouch::BreachKind::Hard, "the dump must push the loan through LT");
    liquidate(&mut env, &fx, &loan, &a.pubkey()).unwrap();
    let l = env.loan(&loan);
    assert!(matches!(l.status, vouch::LoanStatus::Repaid | vouch::LoanStatus::BadDebt));
    // buy back every token the attacker held before the attack
    let need = c + dump - env.token_amount_of(&ata(&a.pubkey(), &fx.mint, &fx.mint_owner));
    let ix = ix_swap(&fx, &a.pubkey(), true, need, env.token_amount_of(&wsol));
    env.ok(&[ix], &a, &[]);
    txs += 1;
    assert_eq!(env.token_amount_of(&ata(&a.pubkey(), &fx.mint, &fx.mint_owner)), c + dump);

    // close the settled loan: its rent goes back to the attacker (rent_payer)
    let ix = env.ix_close(&fx, &a.pubkey(), &loan, &a.pubkey());
    env.ok(&[ix], &a, &[]);
    txs += 1;
    let e1 = equity(&env, &fx, &a.pubkey(), None, (qe0, b0));
    let net = e1 + (txs * TX_FEE) as i128 - e0;
    println!("self-dump: ltv {ltv:.4}, principal {p}, debt cap {}, dump {dump}, attacker net {net} lamports", env.market(&fx).debt_cap);
    assert!(net <= 0, "attacker gained {net} lamports");
    let pool1 = env.pool();
    assert_eq!(pool1.bad_debt_total, pool0.bad_debt_total, "no loss reached the waterfall");
    assert!(pool1.total_assets() >= pool0.total_assets(), "lenders whole");
    assert!(env.lamports(&insurance_pda()) >= ins0, "insurance whole");
    env.assert_vault_invariant();
}

// ------------------------------------------------------------------ young coins: FreshBudget
/// Make the listed coin young (graduated a day ago): loans opened now are young-coin loans.
fn make_young(env: &mut Env, fx: &Fx) {
    let k = market_pda(&fx.mint);
    let mut m = env.market(fx);
    m.graduated_at = env.now - DAY;
    let mut acc = env.svm.get_account(&k).unwrap();
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(&m, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(k, acc);
}

fn young_gap(env: &mut Env, fx: &Fx) -> (Kp, Pk) {
    let (b, loan, _) = open_max(env, fx, SOL);
    assert!(env.pool().young_debt > 0, "a young-coin loan counts in young_debt");
    env.move_price(fx, 40, 100);
    confirm_and_flag(env, fx, &loan);
    (b, loan)
}

#[test]
fn young_write_off_takes_the_fresh_budget_first() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    make_young(&mut env, &fx);
    env.fund_fresh(2 * SOL);
    let (b, loan) = young_gap(&mut env, &fx);
    let (fresh0, ins0) = (env.lamports(&fresh_budget_pda()), env.lamports(&insurance_pda()));
    let p0 = env.pool();
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::BadDebt);
    let p1 = env.pool();
    let loss = (p1.bad_debt_total - p0.bad_debt_total) as u64;
    assert!(loss > 0);
    assert_eq!(fresh0 - env.lamports(&fresh_budget_pda()), loss, "FreshBudget pays the whole loss");
    assert!(env.lamports(&insurance_pda()) >= ins0, "insurance untouched while the budget covers it");
    assert!(share_price_not_lower(&p0, &p1, 0) && share_price_not_lower(&p0, &p1, 1));
    assert_eq!(p1.young_debt, 0, "the write-off clears the young debt");
    env.assert_vault_invariant();
}

#[test]
fn young_write_off_beyond_the_budget_runs_the_waterfall() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    make_young(&mut env, &fx);
    env.fund_fresh(2 * SOL);
    let (b, loan) = young_gap(&mut env, &fx);
    // the budget has since been drawn down (other young losses) to 0.01 SOL above its rent
    let fb = fresh_budget_pda();
    let mut acc = env.svm.get_account(&fb).unwrap();
    let left = SOL / 100;
    acc.lamports = env.svm.minimum_balance_for_rent_exemption(0) + left;
    env.set(fb, acc);
    let ins0 = env.lamports(&insurance_pda());
    let p0 = env.pool();
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::BadDebt);
    let p1 = env.pool();
    let loss = (p1.bad_debt_total - p0.bad_debt_total) as u64;
    assert!(loss > left);
    assert_eq!(env.lamports(&fb), env.svm.minimum_balance_for_rent_exemption(0), "budget spent down to its rent");
    // the rest: (no Backing) insurance, net of the interest cut this sale paid in
    let ins_paid = ins0 as i128 - env.lamports(&insurance_pda()) as i128;
    assert!(ins_paid > 0 && ins_paid as u64 <= loss - left, "insurance paid {ins_paid} of {}", loss - left);
    assert!(share_price_not_lower(&p0, &p1, 0) && share_price_not_lower(&p0, &p1, 1));
    assert_eq!(p1.young_debt, 0);
    env.assert_vault_invariant();
}

// ------------------------------------------------------------------ review 9 (R9-M1, R9-L1, R9-L2)
fn events<T: anchor_lang::AnchorDeserialize + anchor_lang::Discriminator>(logs: &[String]) -> Vec<T> {
    use base64::Engine;
    logs.iter()
        .filter_map(|l| l.strip_prefix("Program data: "))
        .filter_map(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .filter(|d| d.starts_with(T::DISCRIMINATOR))
        .map(|d| T::deserialize(&mut &d[T::DISCRIMINATOR.len()..]).unwrap())
        .collect()
}

fn error_code(e: &str) -> String {
    match e.find("Error Code: ") {
        Some(i) => e[i + 12..].split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string(),
        None => e.lines().next().unwrap_or("").to_string(),
    }
}

/// The sale anchor the next `liquidate` in this slot reads (`Oracle::conf_reads`), and the
/// pool's mid price, both q64.64.
fn anchor_and_mid(env: &Env, fx: &Fx) -> (Option<u128>, u128) {
    let d = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    let o: vouch::state::Oracle = anchor_lang::__private::bytemuck::pod_read_unaligned(&d[8..vouch::state::oracle::ORACLE_LEN]);
    let (qe, b) = reserves(env, fx);
    (o.conf_reads(TWAP2M_S, env.slot, env.now).sale_anchor, qe * vouch::math::Q64 / b)
}

struct SlideOutcome {
    /// seconds into the slide when the flag first recorded the HARD breach, and when the sale landed
    t_trigger: i64,
    t_sold: i64,
    /// proceeds / debt repaid, and the bag's exit value / debt at the sale (1 / LTV), bps
    proceeds_bps: u64,
    value_bps: u64,
    /// lamports written off (lender + insurance loss)
    bad_debt: u128,
    /// attempts after the breach that reverted, and how many of them (plus the landing) the
    /// uncapped pre-fix oracle floor would have refused
    reverts: Vec<String>,
    pre_fix_refused_at_sale: bool,
    /// the R9-M1 floor (min(anchor term, debt), before K-22) would have refused the landing
    /// attempt: the anchor stood above the pool by more than the slip and the sale paid less
    /// than the debt (a shortfall was written off)
    r9_m1_refused_at_sale: bool,
    /// lender share prices not lower after the sale; the loan was fully repaid by its sale
    lenders_whole: bool,
    repaid: bool,
}

/// R9-M1: a maxed 83% loan; the price is put just above the trigger and left for the oracle to
/// agree, then slides `step_bps` per second for `slide_s` seconds and stays flat. Keeper samples
/// (cranks) every 2 s, a flag every second, and a `liquidate` attempt in every slot after a flag.
fn slide(step_bps: u64, slide_s: i64) -> SlideOutcome {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    let (b, loan, _) = open_max(&mut env, &fx, SOL);
    env.move_price(&fx, 935, 1_000); // LTV ≈ 89% of the exit value: just above the trigger
    env.crank_dense(&fx, 130);
    confirm_and_flag(&mut env, &fx, &loan);
    assert_eq!(env.loan(&loan).breach_since, 0, "the slide starts from a healthy loan");
    let p0 = env.pool();
    let k = env.keeper.insecure_clone();
    let (mut t_trigger, mut reverts) = (None, vec![]);
    for t in 1..=90i64 {
        env.warp(1);
        if t <= slide_s {
            env.move_price(&fx, BPS - step_bps, BPS);
        }
        if t % 2 == 0 {
            env.crank(&fx);
        }
        env.next_slot();
        let ix = env.ix_flag(&fx, &loan);
        env.ok(&[ix], &k, &[]);
        if t_trigger.is_none() && env.loan(&loan).breach_kind == vouch::BreachKind::Hard {
            t_trigger = Some(t);
        }
        env.next_slot();
        let l = env.loan(&loan);
        if l.breach_since == 0 {
            continue;
        }
        // before the R9-M1 fix the oracle floor was the bag's quote on the pool moved back to
        // the anchor, less min(slip, 6%), uncapped: refused whenever the anchor stood more than
        // that (+0.5% for the curve) above the pool
        let (anchor, p_mid) = anchor_and_mid(&env, &fx);
        let slip = vouch::risk::slip_bps(env.now - l.breach_since).min(ORACLE_FLOOR_SLIP_MAX_BPS);
        let pre_fix_refused = anchor.map_or(true, |a| a * (BPS - slip) as u128 > p_mid * (BPS + 50) as u128);
        match liquidate(&mut env, &fx, &loan, &b.pubkey()) {
            Ok(m) => {
                let ev = events::<vouch::events::Liquidated>(&m.logs);
                let e = ev.last().expect("Liquidated event");
                let l = env.loan(&loan);
                let p1 = env.pool();
                env.assert_vault_invariant();
                env.assert_collateral_invariant(&fx, &[loan]);
                assert_eq!(e.kind, 3, "a HARD sale");
                return SlideOutcome {
                    t_trigger: t_trigger.expect("a sale without a HARD flag"),
                    t_sold: t,
                    proceeds_bps: e.proceeds * BPS / e.debt_repaid,
                    value_bps: BPS * BPS / e.ltv_before_bps,
                    bad_debt: p1.bad_debt_total - p0.bad_debt_total,
                    reverts,
                    pre_fix_refused_at_sale: pre_fix_refused,
                    r9_m1_refused_at_sale: pre_fix_refused && p1.bad_debt_total > p0.bad_debt_total,
                    lenders_whole: share_price_not_lower(&p0, &p1, 0) && share_price_not_lower(&p0, &p1, 1),
                    repaid: l.status == vouch::LoanStatus::Repaid,
                };
            }
            Err(e) => reverts.push(format!("t={t}: {}", error_code(&e))),
        }
    }
    panic!("no sale in 90 s: {reverts:?}");
}

/// R9-M1: at 1%/s the HARD sale lands within a few seconds of the trigger while the bag still
/// covers the debt × (1 + π); no lender or insurance loss. (Whether the uncapped pre-fix floor
/// would have refused this attempt is printed; at 1%/s the anchor lag is about the 3% slip.)
#[test]
fn r9_m1_slide_1pct_per_s_sells_before_the_debt_is_at_risk() {
    let o = slide(100, 30);
    println!(
        "slide 1%/s: trigger t={} s, sold t={} s, proceeds/debt {} bps, value/debt {} bps, bad debt {}, reverts {:?}, pre-fix refused at the sale: {}",
        o.t_trigger, o.t_sold, o.proceeds_bps, o.value_bps, o.bad_debt, o.reverts, o.pre_fix_refused_at_sale
    );
    assert!(o.t_sold - o.t_trigger <= 6, "sold {} s after the trigger", o.t_sold - o.t_trigger);
    assert!(o.proceeds_bps >= BPS && o.value_bps >= BPS, "proceeds no longer cover the debt");
    assert_eq!(o.bad_debt, 0, "lender loss");
    assert!(o.lenders_whole && o.repaid);
}

/// R9-M1 at 2%/s: the same, and the control: at the attempt that sold, the uncapped pre-fix
/// floor (anchor 2–6 s behind the pool, more than the 3% slip) would have refused the sale,
/// while the slide (to −26% from just above the trigger) takes the bag under the debt.
#[test]
fn r9_m1_slide_2pct_per_s_sells_before_the_debt_is_at_risk() {
    let o = slide(200, 15);
    println!(
        "slide 2%/s: trigger t={} s, sold t={} s, proceeds/debt {} bps, value/debt {} bps, bad debt {}, reverts {:?}, pre-fix refused at the sale: {}",
        o.t_trigger, o.t_sold, o.proceeds_bps, o.value_bps, o.bad_debt, o.reverts, o.pre_fix_refused_at_sale
    );
    assert!(o.t_sold - o.t_trigger <= 6, "sold {} s after the trigger", o.t_sold - o.t_trigger);
    assert!(o.proceeds_bps >= BPS, "proceeds no longer cover the debt");
    assert_eq!(o.bad_debt, 0, "lender loss");
    assert!(o.lenders_whole && o.repaid);
    assert!(o.pre_fix_refused_at_sale, "control: the pre-fix floor would have let this sale through too");
}

/// K-22: at 3, 4 and 5 %/s the pool falls through the debt within seconds of the trigger,
/// while the median anchor trails it by more than the floor's slip. The R9-M1 floor
/// (min(anchor term, debt)) refused every attempt until the slide stopped (fork: 1.2–2.1 SOL
/// bad debt per loan); with the confirmed-slide floor (newest prior-slot sample − 25% once it
/// prices the sale below the debt) the HARD sale lands a few seconds after the trigger and
/// the write-off stays a fraction of the debt.
fn fast_slide(step_bps: u64) -> SlideOutcome {
    let o = slide(step_bps, 20);
    println!(
        "slide {}%/s: trigger t={} s, sold t={} s, proceeds/debt {} bps, value/debt {} bps, bad debt {}, reverts {:?}, R9-M1 floor refused at the sale: {}",
        step_bps / 100, o.t_trigger, o.t_sold, o.proceeds_bps, o.value_bps, o.bad_debt, o.reverts, o.r9_m1_refused_at_sale
    );
    assert!(o.t_sold - o.t_trigger <= 6, "sold {} s after the trigger", o.t_sold - o.t_trigger);
    // sold at the real pool price while the bag was still worth ≥ 85% of the debt: the
    // write-off is that shortfall, well inside the 25% bound
    assert!(o.value_bps >= BPS * 85 / 100, "value/debt {} bps at the sale", o.value_bps);
    o
}

#[test]
fn k22_slide_3pct_per_s_sells_within_the_slide() {
    fast_slide(300);
}

#[test]
fn k22_slide_4pct_per_s_sells_within_the_slide() {
    fast_slide(400);
}

#[test]
fn k22_slide_5pct_per_s_sells_within_the_slide() {
    let o = fast_slide(500);
    assert!(o.value_bps < BPS && o.bad_debt > 0, "control: at 5%/s the landing sale pays less than the debt");
    assert!(o.r9_m1_refused_at_sale, "control: the R9-M1 floor would have refused this sale");
}

/// K-22, the floor's bounds. A HARD breach confirmed on prior-slot samples with the newest
/// sample pricing the sale below the debt: a keeper passing `min_px_q64` = 0 (compromised, or
/// sandwiched) cannot sell more than 25% under that sample (a same-slot dump to ×0.7 is
/// refused), the honest sale at the pool price lands and the shortfall is written off.
#[test]
fn k22_below_debt_floor_bounds_a_zero_min_px_sale() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    let (b, loan, _) = open_max(&mut env, &fx, SOL);
    // ×0.8: the bag (≈ 1.1 × debt at the trigger) is now worth less than the debt; the
    // samples and the flag see it on prior slots
    env.move_price(&fx, 80, 100);
    confirm_and_flag(&mut env, &fx, &loan);
    assert_eq!(env.loan(&loan).breach_kind, vouch::BreachKind::Hard);
    let c0 = env.loan(&loan).collateral;
    let s = (env.token_amount_of(&fx.base_vault), env.token_amount_of(&fx.quote_vault), env.svm.get_account(&fx.pool).unwrap());
    front_run(&mut env, &fx, 83_666, 100_000); // price × 0.7
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect_err("a sale 30% under the newest sample passed");
    assert!(e.contains("Slippage") || e.contains("0x1774"), "{e}");
    assert_eq!(env.loan(&loan).collateral, c0);
    env.set_token_amount(&fx.base_vault, s.0);
    env.set_token_amount(&fx.quote_vault, s.1);
    env.set(fx.pool, s.2);
    env.next_slot();
    let p0 = env.pool();
    let m = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("the slide sale at the pool price");
    assert_eq!(events::<vouch::events::Liquidated>(&m.logs).last().unwrap().kind, 3, "a HARD sale");
    assert!(env.pool().bad_debt_total > p0.bad_debt_total, "below the debt: the shortfall is written off");
    env.assert_vault_invariant();
}

/// A same-slot front-run that sells into the pool along its constant product: the quote side
/// scales by num/den and the base side by den/num, so the price moves by (num/den)².
fn front_run(env: &mut Env, fx: &Fx, num: u64, den: u64) {
    env.move_price(fx, num, den);
    let b = env.token_amount_of(&fx.base_vault);
    env.set_token_amount(&fx.base_vault, (b as u128 * den as u128 / num as u128) as u64);
}

/// R9-M1 at launch terms (LT = LT_full = 90%): a HARD breach confirmed on prior-slot samples
/// is sold under a same-slot front-run as long as the proceeds repay the debt (the borrower's
/// surplus is what the dump takes, OWNER-SPEC §7.4); a front-run deep enough that the bag no
/// longer covers the debt is still refused by the oracle floor (capped at the debt). K-22:
/// the prior-slot samples price the sale above the debt, so the same-slot dump does not open
/// the 25% below-debt branch.
#[test]
fn r9_m1_launch_sandwich_sells_only_while_the_debt_is_repaid() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    let (b, loan, _) = open_max(&mut env, &fx, SOL);
    step_to_hard(&mut env, &fx, &loan);
    let undo = |env: &mut Env, s: &(u64, u64, solana_account::Account)| {
        env.set_token_amount(&fx.base_vault, s.0);
        env.set_token_amount(&fx.quote_vault, s.1);
        env.set(fx.pool, s.2.clone());
    };
    let s = (env.token_amount_of(&fx.base_vault), env.token_amount_of(&fx.quote_vault), env.svm.get_account(&fx.pool).unwrap());
    // −19%: the bag (≈ 1.10 × debt at the trigger) is worth less than the debt
    front_run(&mut env, &fx, 9, 10);
    let c0 = env.loan(&loan).collateral;
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect_err("a sale below the debt passed the floor");
    // min_out (≥ the debt) is refused by pump's own sell_v2 slippage check (0x1774) or ours
    assert!(e.contains("Slippage") || e.contains("0x1774"), "{e}");
    assert_eq!(env.loan(&loan).collateral, c0);
    undo(&mut env, &s);
    env.next_slot();
    // −2%: the bag still covers debt × (1 + π) at the dumped price; the sale goes through
    let p0 = env.pool();
    front_run(&mut env, &fx, 99, 100);
    let m = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("a sandwiched sale that repays the debt");
    let ev = events::<vouch::events::Liquidated>(&m.logs);
    let ev = ev.last().unwrap();
    assert!(ev.proceeds >= ev.debt_repaid, "proceeds {} < debt {}", ev.proceeds, ev.debt_repaid);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
    let p1 = env.pool();
    assert_eq!(p1.bad_debt_total, p0.bad_debt_total);
    assert!(share_price_not_lower(&p0, &p1, 0) && share_price_not_lower(&p0, &p1, 1));
    env.assert_vault_invariant();
}

fn set_relayer(env: &mut Env, relayer: &Pk) {
    let admin = env.admin.insecure_clone();
    let mut keepers = [Pk::default(); 8];
    keepers[0] = env.keeper.pubkey();
    let ix = Instruction::new_with_bytes(
        vouch::ID,
        &anchor_lang::InstructionData::data(&vouch::instruction::SetRoles {
            args: vouch::RolesArgs {
                admin: admin.pubkey(),
                guardian: env.guardian.pubkey(),
                risk_attestor: env.attestor.pubkey(),
                relayer: *relayer,
                keepers,
                lp_allowlist: [Pk::default(); 4],
            },
        }),
        anchor_lang::ToAccountMetas::to_account_metas(&vouch::accounts::AdminConfig { admin: admin.pubkey(), config: config_pda() }, None),
    );
    env.ok(&[ix], &admin, &[]);
}

/// One relayed MIN_PRINCIPAL loan, repaid in full and closed by the borrower. Returns
/// (relayer's net lamports over open..close, borrower's lamports received at open).
fn relayed_dust_cycle(env: &mut Env, fx: &Fx, relayer: &Kp, b: &Kp, id: u64) -> (i128, u64) {
    let p = MIN_PRINCIPAL;
    let c = env.tokens_for_value(fx, SOL / 5);
    env.set_token_amount(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner), c);
    fresh(env, fx);
    let (r0, b0) = (env.lamports(&relayer.pubkey()), env.lamports(&b.pubkey()));
    let ix = env.ix_open(fx, &b.pubkey(), &relayer.pubkey(), id, c, p, TERM);
    env.ok(&[ix], relayer, &[b]);
    let got = env.lamports(&b.pubkey()) - b0;
    let loan = loan_pda(&b.pubkey(), &fx.mint, id);
    assert_eq!(env.loan(&loan).rent_payer, relayer.pubkey(), "a clamped reimbursement leaves the rent with the relayer");
    // the borrower repays from its own SOL and closes; the rent goes to the relayer
    env.svm.airdrop(&b.pubkey(), SOL).unwrap();
    let ix = env.ix_repay(fx, &b.pubkey(), &loan, &b.pubkey(), u64::MAX);
    env.ok(&[ix], b, &[]);
    let ix = env.ix_close(fx, &b.pubkey(), &loan, &relayer.pubkey());
    env.ok(&[ix], b, &[]);
    // the relayer paid the open transaction's two signatures
    (env.lamports(&relayer.pubkey()) as i128 + 2 * TX_FEE as i128 - r0 as i128, got)
}

/// R9-L1: a relayed 0.02 SOL loan (rent outlay > 10% of the principal, so the relayer is not
/// made whole). New borrower: the relayer is reimbursed only the Borrower-stats rent (never
/// refunded) and gets the rest back at close: net 0; the borrower receives p − fee − stats
/// rent. Repeat borrower: no reimbursement at all, the rent comes back at close: net 0; the
/// borrower receives p − fee. Before the fix the relayer kept up to 10% of p on top.
#[test]
fn r9_l1_relayed_dust_loan_leaves_the_relayer_whole_not_ahead() {
    use anchor_lang::Space;
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let relayer = env.user(10);
    set_relayer(&mut env, &relayer.pubkey());
    let b = Kp::new();
    let ix = ix_create_ata(&relayer.pubkey(), &b.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &relayer, &[]);
    let fee = vouch::math::bps_ceil(MIN_PRINCIPAL, env.account::<vouch::Config>(&config_pda()).origination_bps as u64).unwrap();
    let stats_rent = env.svm.minimum_balance_for_rent_exemption(8 + vouch::Borrower::INIT_SPACE);
    assert!(stats_rent <= MIN_PRINCIPAL / 10, "the stats rent fits the 10% cap");
    let (net, got) = relayed_dust_cycle(&mut env, &fx, &relayer, &b, 0);
    assert_eq!(net, 0, "new borrower: relayer net");
    assert_eq!(got, MIN_PRINCIPAL - fee - stats_rent, "new borrower: received");
    let (net, got) = relayed_dust_cycle(&mut env, &fx, &relayer, &b, 1);
    assert_eq!(net, 0, "repeat borrower: relayer net");
    assert_eq!(got, MIN_PRINCIPAL - fee, "repeat borrower: received p − fee");
}

/// R9-L2: a young-coin loan cannot be extended once its capitalised interest would push
/// young_debt over the spendable FreshBudget (`FreshBudget`); repaying stays open, and an
/// extension fits again once the young debt is back under the budget.
#[test]
fn r9_l2_young_extension_must_fit_the_fresh_budget() {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    make_young(&mut env, &fx);
    let p = SOL / 2;
    // spendable budget exactly the principal (the budget keeps its rent minimum)
    env.fund_fresh(p + env.svm.minimum_balance_for_rent_exemption(0));
    fresh(&mut env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, p, TERM);
    env.ok(&[ix], &b, &[]);
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    assert_eq!(env.pool().young_debt, p);
    // six days later the interest would be capitalised above the budget
    env.warp(6 * DAY);
    env.crank_for(&fx, 35 * 60);
    fresh(&mut env, &fx);
    let ix = env.ix_extend(&fx, &b.pubkey(), &loan, TERM);
    env.fails(&[ix], &b, &[], "FreshBudget");
    assert_eq!(env.pool().young_debt, p, "a refused extension capitalises nothing");
    // repaying is always open; with half the debt repaid the extension fits
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), p / 2);
    env.ok(&[ix], &b, &[]);
    assert!(env.pool().young_debt < p);
    env.next_slot();
    let ix = env.ix_extend(&fx, &b.pubkey(), &loan, TERM);
    env.ok(&[ix], &b, &[]);
    let l = env.loan(&loan);
    assert_eq!(env.pool().young_debt, l.principal, "the capitalised principal is the young debt");
    assert!(l.principal <= p);
}

fn sharing_pda(mint: &Pk) -> Pk {
    Pk::find_program_address(&[b"sharing-config", mint.as_ref()], &PUMP_FEES).0
}

/// A creator Backing of `lamports` on the coin (the pool's coin_creator stands in for the creator).
fn back_coin(env: &mut Env, fx: &Fx, lamports: u64) {
    use anchor_lang::{InstructionData, ToAccountMetas};
    let creator = env.user(lamports / SOL + 10);
    let mut pool = env.svm.get_account(&fx.pool).unwrap();
    pool.data[211..243].copy_from_slice(creator.pubkey().as_ref());
    env.set(fx.pool, pool);
    let init = Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::InitBacking {}.data(),
        vouch::accounts::InitBacking {
            creator: creator.pubkey(),
            config: config_pda(),
            market: market_pda(&fx.mint),
            amm_pool: fx.pool,
            sharing_config: sharing_pda(&fx.mint),
            backing: backing_pda(&fx.mint),
            fee_sink: fee_sink_pda(&fx.mint),
            system_program: anchor_lang::solana_program::system_program::ID,
        }
        .to_account_metas(None),
    );
    let deposit = Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::DepositBacking { lamports }.data(),
        vouch::accounts::DepositBacking {
            depositor: creator.pubkey(),
            backing: backing_pda(&fx.mint),
            system_program: anchor_lang::solana_program::system_program::ID,
        }
        .to_account_metas(None),
    );
    env.ok(&[init, deposit], &creator, &[]);
}

/// R9-I3 / R9-L2 waterfall for a backed young coin: the coin's Backing first, then FreshBudget
/// (up to its spendable balance), then insurance, then the tranches. Returns the BadDebt event.
fn backed_young_write_off(backing: u64, fresh_left: Option<u64>) -> vouch::events::BadDebt {
    let mut env = Env::new();
    let fx = env.setup_market(LAUNCH);
    back_coin(&mut env, &fx, backing);
    make_young(&mut env, &fx);
    env.fund_fresh(2 * SOL);
    let (b, loan) = young_gap(&mut env, &fx);
    let rent0 = env.svm.minimum_balance_for_rent_exemption(0);
    if let Some(left) = fresh_left {
        let fb = fresh_budget_pda();
        let mut acc = env.svm.get_account(&fb).unwrap();
        acc.lamports = rent0 + left;
        env.set(fb, acc);
    }
    let bk0: vouch::Backing = env.account(&backing_pda(&fx.mint));
    let fresh0 = env.lamports(&fresh_budget_pda());
    let m = liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::BadDebt);
    let ev = events::<vouch::events::BadDebt>(&m.logs).pop().expect("BadDebt event");
    assert_eq!(ev.from_backing + ev.from_fresh + ev.from_insurance + ev.from_junior + ev.from_senior, ev.amount);
    let bk1: vouch::Backing = env.account(&backing_pda(&fx.mint));
    assert_eq!(bk1.losses_paid - bk0.losses_paid, ev.from_backing);
    assert_eq!(bk1.balance, 0, "the whole Backing went first");
    assert_eq!(fresh0 - env.lamports(&fresh_budget_pda()), ev.from_fresh);
    assert_eq!(env.pool().young_debt, 0);
    env.assert_vault_invariant();
    ev
}

#[test]
fn r9_young_write_off_takes_backing_then_fresh_budget() {
    // Backing smaller than the loss, a full budget: Backing is spent first, FreshBudget pays
    // the rest, insurance and the tranches are not touched
    let ev = backed_young_write_off(SOL / 10, None);
    assert!(ev.amount > SOL / 10, "loss {}", ev.amount);
    // (the sale routed the treasury's interest share into the Backing first: a few lamports)
    assert!(ev.from_backing >= SOL / 10 && ev.from_backing < SOL / 10 + SOL / 1_000, "Backing first: {}", ev.from_backing);
    assert_eq!(ev.from_fresh, ev.amount - ev.from_backing, "FreshBudget next");
    assert_eq!((ev.from_insurance, ev.from_junior, ev.from_senior), (0, 0, 0));
}

#[test]
fn r9_young_write_off_runs_backing_fresh_budget_then_insurance() {
    // Backing and the remaining budget together short of the loss: both spent, in that
    // order, and insurance pays the rest
    let ev = backed_young_write_off(SOL / 20, Some(SOL / 20));
    assert!(ev.amount > SOL / 10, "loss {}", ev.amount);
    assert!(ev.from_backing >= SOL / 20 && ev.from_backing < SOL / 20 + SOL / 1_000, "Backing first: {}", ev.from_backing);
    assert_eq!(ev.from_fresh, SOL / 20, "then the whole spendable FreshBudget");
    assert_eq!(ev.from_insurance, ev.amount - ev.from_backing - ev.from_fresh, "insurance takes the rest");
    assert_eq!((ev.from_junior, ev.from_senior), (0, 0));
}
