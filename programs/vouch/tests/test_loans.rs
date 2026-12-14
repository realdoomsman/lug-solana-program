//! Slice 3: borrow / repay / collateral / extend / protection rules, with the
//! §4.4 limits and the oracle attack cases (same-slot pump, stale oracle).
mod common;
use common::*;
use solana_signer::Signer;
use vouch::constants::*;
use vouch::pump::ata;

/// Fresh prior-slot observation, then move to the next slot.
fn fresh(env: &mut Env, fx: &Fx) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
}

fn std_loan(env: &mut Env, fx: &Fx) -> (solana_keypair::Keypair, anchor_lang::prelude::Pubkey, u64) {
    fresh(env, fx);
    let b = env.user(10);
    let c = env.tokens_for_value(fx, 10 * SOL);
    env.fund_tokens(fx, &b, c);
    let ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.ok(&[ix], &b, &[]);
    (b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0), c)
}

#[test]
fn open_repay_close_happy_path() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    fresh(&mut env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    let before = env.lamports(&b.pubkey());
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    let meta = env.ok(&[ix], &b, &[]);
    println!("open_loan CU: {}", meta.compute_units_consumed);
    let loan_k = loan_pda(&b.pubkey(), &fx.mint, 0);
    let loan = env.loan(&loan_k);
    assert_eq!(loan.collateral, c);
    assert_eq!(loan.principal, 2 * SOL);
    assert_eq!(loan.status, vouch::LoanStatus::Active);
    // L1 at low utilization: 24% + U(u)
    assert!(loan.rate_bps >= 2_400 && loan.rate_bps < 2_500, "rate {}", loan.rate_bps);
    // borrower got principal − 1% fee, minus rent for loan/vault/lock/stats and tx fee
    let got = env.lamports(&b.pubkey()) + 0;
    assert!(got > before + 2 * SOL - 2 * SOL / 100 - 20_000_000);
    env.assert_collateral_invariant(&fx, &[loan_k]);
    env.assert_vault_invariant();

    // two days later repay in full (overpay is not taken)
    env.warp(2 * DAY);
    let ins0 = env.lamports(&insurance_pda());
    let tre0 = env.lamports(&treasury_pda());
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan_k, &b.pubkey(), 3 * SOL);
    env.ok(&[ix], &b, &[]);
    let loan = env.loan(&loan_k);
    assert_eq!(loan.status, vouch::LoanStatus::Repaid);
    assert_eq!(loan.principal, 0);
    let interest = (2 * SOL as u128 * loan.rate_bps as u128 * 2 * 86_400).div_ceil(10_000 * 31_536_000) as u64;
    let ins = env.lamports(&insurance_pda()) - ins0;
    let tre = env.lamports(&treasury_pda()) - tre0;
    assert_eq!(ins, interest / 10, "insurance gets 10% of interest");
    assert_eq!(ins + tre, interest - interest * 8_500 / 10_000, "protocol ≤ 15%, lenders ≥ 85%");
    let p = env.pool();
    assert_eq!(p.total_principal, 0);
    env.assert_vault_invariant();

    // close returns all collateral and refunds rent; the lock is released
    let ix = env.ix_close(&fx, &b.pubkey(), &loan_k, &b.pubkey());
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner)), c);
    assert!(!env.exists(&loan_k));
    assert!(!env.exists(&lock_pda(&market_pda(&fx.mint), &b.pubkey())));
    assert_eq!(env.market(&fx).total_collateral, 0);
    assert_eq!(env.market(&fx).total_debt, 0);
    // borrower can open again with the next loan id
    fresh(&mut env, &fx);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 1, c, SOL, 3);
    env.ok(&[ix], &b, &[]);
}

#[test]
fn borrow_limits_and_terms() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    fresh(&mut env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    // above LTV0 (30%) at P_orig
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 3 * SOL + SOL / 10, 7);
    env.fails(&[ix], &b, &[], "BorrowLimit");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, MIN_PRINCIPAL - 1, 7);
    env.fails(&[ix], &b, &[], "PrincipalTooSmall");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 2);
    env.fails(&[ix], &b, &[], "BadTerm");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 1, c, SOL, 7);
    env.fails(&[ix], &b, &[], "BadAddress"); // loan_id must equal loans_opened
    // per-loan cap: 25% of the token cap (min(0.5% of R, k·f_a·R) ≈ 9.5 SOL at the k ceiling
    // 0.8 -> ≈ 2.4 SOL); 9 SOL of collateral stays under the manipulation bound
    // (k·f_a·R/TIER LTV0 0.83 ≈ 11.5 SOL) and 2.5 SOL under this market's 30% LTV0
    let b2 = env.user(10);
    let c2 = env.tokens_for_value(&fx, 9 * SOL);
    env.fund_tokens(&fx, &b2, c2);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, 5 * SOL / 2, 7);
    env.fails(&[ix], &b2, &[], "LoanCap");
    // one open loan per wallet per market
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c / 2, SOL, 7);
    env.ok(&[ix], &b, &[]);
    env.next_slot();
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 1, c / 2, SOL, 7);
    let e = env.send(&[ix], &b, &[]).unwrap_err();
    assert!(e.contains("already in use"), "{e}");
}

#[test]
fn same_slot_pump_cannot_raise_borrow_limit() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    fresh(&mut env, &fx);
    let b = env.user(10);
    // 7 SOL: the LTV limit (≈ 2.1 SOL) binds below the per-loan manipulation cap (≈ 2.4 SOL)
    let c = env.tokens_for_value(&fx, 7 * SOL);
    env.fund_tokens(&fx, &b, c);
    // attacker pumps the pool 3× and borrows in the same tx: crank + open
    env.move_price(&fx, 3, 1);
    let crank = env.ix_crank(&fx);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 5 * SOL, 7);
    env.fails(&[crank, ix], &b, &[], "SpotTwapDeviation");
    // positive control: the largest principal that passes at the unpumped price
    env.move_price(&fx, 1, 3);
    env.next_slot();
    let max_ok = |env: &mut Env, b: &solana_keypair::Keypair| {
        let (mut lo, mut hi) = (MIN_PRINCIPAL, 5 * SOL);
        while hi - lo > 1_000_000 {
            let mid = (lo + hi) / 2;
            let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, mid, 7);
            if env.simulate(&[ix], b, &[]) { lo = mid } else { hi = mid }
        }
        lo
    };
    let baseline = max_ok(&mut env, &b);
    assert!(baseline > 3 * SOL / 2 && baseline < 21 * SOL / 10, "≈ 30% of 7 SOL after impact and fees: {baseline}");
    // a +8% pump stays inside the 10% band, but P_orig = min(p_exit, TWAP, P_stable):
    // the borrow limit must not grow with the pumped spot
    env.move_price(&fx, 108, 100);
    env.next_slot();
    let pumped = max_ok(&mut env, &b);
    assert!(pumped <= baseline + 1_000_000, "pump raised the limit: {baseline} -> {pumped}");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, baseline * 104 / 100, 7);
    env.fails(&[ix], &b, &[], "BorrowLimit");
    // and the baseline still opens
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, baseline - 1_000_000, 7);
    env.ok(&[ix], &b, &[]);
}

/// Review 9 follow-up: the open-time manipulation cap sizes on R_locked at
/// min(p_mid, TWAP30), so a same-slot pump along the pool's constant product (quote up,
/// base down) cannot raise it. Before, it read the live R_real: +4% R, +4% cap.
#[test]
fn same_slot_pump_cannot_raise_the_manipulation_cap() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    fresh(&mut env, &fx);
    let b = env.user(10);
    // 10 SOL: the per-loan manipulation cap (≈ 2.4 SOL) binds below the LTV limit (≈ 2.9 SOL)
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    let max_ok = |env: &mut Env| {
        let (mut lo, mut hi) = (MIN_PRINCIPAL, 5 * SOL);
        while hi - lo > 100_000 {
            let mid = (lo + hi) / 2;
            let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, mid, 7);
            if env.simulate(&[ix], &b, &[]) { lo = mid } else { hi = mid }
        }
        lo
    };
    let cap = max_ok(&mut env);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, cap + 200_000, 7);
    env.fails(&[ix], &b, &[], "LoanCap");
    // +8% along the constant product inside the slot: quote × 1.04, base ÷ 1.04
    env.move_price(&fx, 104, 100);
    let base = env.token_amount_of(&fx.base_vault);
    env.set_token_amount(&fx.base_vault, (base as u128 * 100 / 104) as u64);
    env.next_slot();
    let pumped = max_ok(&mut env);
    assert!(pumped <= cap + 100_000, "the pump raised the cap: {cap} -> {pumped}");
}

#[test]
fn stale_oracle_blocks_borrows_and_seasoning_no_longer_waits() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    env.warp(120); // no crank for 2 min: last prior-slot obs is stale
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "StaleOracle");
    // an attestor seasoning reset only restarts the R-gate clock: the next healthy
    // observation sets it again and there is no wait after it (owner spec 2026-12-14)
    let att = env.attestor.insecure_clone();
    let ix = env.ix_tighten(&fx, &att.pubkey(), vouch::TightenArgs { reset_seasoning: true, ..Default::default() });
    env.ok(&[ix], &att, &[]);
    assert_eq!(env.market(&fx).in_gate_since, 0);
    fresh(&mut env, &fx);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.ok(&[ix], &b, &[]);
}

#[test]
fn holds_pauses_blocks_and_wind_down() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    let att = env.attestor.insecure_clone();
    // attestor hold
    let ix = env.ix_tighten(&fx, &att.pubkey(), vouch::TightenArgs { borrow_hold_until: Some(env.now + 900), ..Default::default() });
    env.ok(&[ix], &att, &[]);
    fresh(&mut env, &fx);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "BorrowHold");
    env.warp(900);
    // blocked wallet
    let ix = env.ix_block(&fx, &b.pubkey());
    env.ok(&[ix], &att, &[]);
    fresh(&mut env, &fx);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "WalletBlocked");
    // pause BORROW
    let b2 = env.user(10);
    env.fund_tokens(&fx, &b2, c);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_BORROW, 0, false);
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b2, &[], "Paused");
    let ix = env.ix_set_pause(&g.pubkey(), 0, PAUSE_BORROW, false);
    env.ok(&[ix], &g, &[]);
    // wind-down is irreversible and stops borrows
    let admin = env.admin.insecure_clone();
    let ix = anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
        vouch::ID,
        &anchor_lang::InstructionData::data(&vouch::instruction::EnterWindDown {}),
        anchor_lang::ToAccountMetas::to_account_metas(&vouch::accounts::AdminConfig { admin: admin.pubkey(), config: config_pda() }, None),
    );
    env.ok(&[ix], &admin, &[]);
    fresh(&mut env, &fx);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b2, &[], "WindDown");
}

#[test]
fn repay_never_paused_and_needs_no_oracle() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan_k, _) = std_loan(&mut env, &fx);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_ALL, 0, false);
    env.ok(&[ix], &g, &[]);
    env.warp(3 * DAY); // oracle very stale
    // a third party can repay part
    let helper = env.user(10);
    let ix = env.ix_repay(&fx, &helper.pubkey(), &loan_k, &b.pubkey(), SOL);
    env.ok(&[ix], &helper, &[]);
    let l = env.loan(&loan_k);
    assert!(l.principal > SOL && l.principal < 2 * SOL);
    assert_eq!(l.t0, env.now, "re-anchored");
    // add_collateral is never paused either
    let extra = 1_000_000;
    env.fund_tokens(&fx, &b, 0);
    env.set_token_amount(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner), extra);
    let ix = env.ix_add_collateral(&fx, &b.pubkey(), &loan_k, extra);
    env.ok(&[ix], &b, &[]);
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan_k, &b.pubkey(), 5 * SOL);
    env.ok(&[ix], &b, &[]);
    let ix = env.ix_close(&fx, &b.pubkey(), &loan_k, &b.pubkey());
    env.ok(&[ix], &b, &[]);
    env.assert_vault_invariant();
}

#[test]
fn rounding_drain_by_dust_repayments_fails() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan_k, _) = std_loan(&mut env, &fx);
    let assets0 = env.pool().tranches[0].assets + env.pool().tranches[1].assets;
    for _ in 0..30 {
        env.warp(1);
        let ix = env.ix_repay(&fx, &b.pubkey(), &loan_k, &b.pubkey(), 1);
        env.ok(&[ix], &b, &[]);
        env.assert_vault_invariant();
    }
    let p = env.pool();
    assert!(p.tranches[0].assets + p.tranches[1].assets >= assets0, "lender assets never shrink");
    // debt never decreases faster than payments: 30 lamports paid, interest rounded up
    let l = env.loan(&loan_k);
    assert!(l.principal >= 2 * SOL - 30);
}

#[test]
fn collateral_withdraw_extend_and_grace() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan_k, c) = std_loan(&mut env, &fx);
    // withdrawing most collateral would breach LTV0
    fresh(&mut env, &fx);
    let ix = env.ix_withdraw_collateral(&fx, &b.pubkey(), &loan_k, c * 9 / 10);
    env.fails(&[ix], &b, &[], "BorrowLimit");
    let ix = env.ix_withdraw_collateral(&fx, &b.pubkey(), &loan_k, c / 10);
    env.ok(&[ix], &b, &[]);
    env.assert_collateral_invariant(&fx, &[loan_k]);
    // extend re-underwrites, reprices, keeps debt
    fresh(&mut env, &fx);
    let ix = env.ix_extend(&fx, &b.pubkey(), &loan_k, 14);
    env.ok(&[ix], &b, &[]);
    let l = env.loan(&loan_k);
    assert_eq!(l.term_end, env.now + 14 * DAY);
    // 13 h into grace: too late to extend
    env.warp(14 * DAY + 13 * 3_600);
    env.crank_for(&fx, 120);
    env.next_slot();
    let ix = env.ix_extend(&fx, &b.pubkey(), &loan_k, 7);
    env.fails(&[ix], &b, &[], "BadLoanStatus");
    // grace interest is 1.5× base
    let l = env.loan(&loan_k);
    let o = vouch::state::loan::owed(l.principal, l.rate_bps, l.t0, l.term_end, env.now).unwrap();
    assert!(o.extra_interest > 0);
}

#[test]
fn protection_rule_bounds() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan_k, _) = std_loan(&mut env, &fx);
    let mut r = vouch::ProtectionArgs::default();
    r.adl = vouch::AdlRule { armed: true, trigger_bps: 3_100, target_bps: 2_500 };
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan_k, r);
    env.fails(&[ix], &b, &[], "BadProtection"); // trigger < LTV0 + 2pt
    r.adl.trigger_bps = 4_900;
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan_k, r);
    env.fails(&[ix], &b, &[], "BadProtection"); // trigger > LT − 2pt
    r.adl.trigger_bps = 4_000;
    r.adl.target_bps = 1_900;
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan_k, r);
    env.fails(&[ix], &b, &[], "BadProtection"); // target < LTV0 − 10pt
    r.adl.target_bps = 2_500;
    let p = env.oracle_last(&fx);
    r.tp = vouch::PriceRule { armed: true, trigger_q64: p * 2, sell_bps: 400, persist_s: 60 };
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan_k, r);
    env.fails(&[ix], &b, &[], "BadProtection"); // sell_bps < 500
    r.tp.sell_bps = 5_000;
    r.tp.persist_s = 30;
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan_k, r);
    env.fails(&[ix], &b, &[], "BadProtection"); // persist < 60
    r.tp.persist_s = 60;
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan_k, r);
    env.ok(&[ix], &b, &[]);
    // only the borrower can set rules
    let s = env.user(1);
    let mut ix = env.ix_set_protection(&fx, &b.pubkey(), &loan_k, r);
    ix.accounts[0].pubkey = s.pubkey();
    assert!(env.send(&[ix], &s, &[]).is_err());
}

#[test]
fn relayer_pays_and_is_reimbursed_from_principal() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let relayer = env.user(10);
    let admin = env.admin.insecure_clone();
    let mut keepers = [anchor_lang::prelude::Pubkey::default(); 8];
    keepers[0] = env.keeper.pubkey();
    let ix = anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
        vouch::ID,
        &anchor_lang::InstructionData::data(&vouch::instruction::SetRoles {
            args: vouch::RolesArgs {
                admin: admin.pubkey(),
                guardian: env.guardian.pubkey(),
                risk_attestor: env.attestor.pubkey(),
                relayer: relayer.pubkey(),
                keepers,
                lp_allowlist: [anchor_lang::prelude::Pubkey::default(); 4],
            },
        }),
        anchor_lang::ToAccountMetas::to_account_metas(&vouch::accounts::AdminConfig { admin: admin.pubkey(), config: config_pda() }, None),
    );
    env.ok(&[ix], &admin, &[]);
    fresh(&mut env, &fx);
    // borrower with zero SOL
    let b = solana_keypair::Keypair::new();
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.svm.airdrop(&b.pubkey(), 0).ok();
    let r0 = env.lamports(&relayer.pubkey());
    // relayer creates the borrower's token account in this test
    let ix = ix_create_ata(&relayer.pubkey(), &b.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &relayer, &[]);
    env.set_token_amount(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner), c);
    let r1 = env.lamports(&relayer.pubkey());
    let ix = env.ix_open(&fx, &b.pubkey(), &relayer.pubkey(), 0, c, SOL, 7);
    env.ok(&[ix], &relayer, &[&b]);
    let spent = r1 - env.lamports(&relayer.pubkey());
    assert!(spent <= 10_000, "relayer net cost ≈ tx fee only, spent {spent}");
    assert!(env.lamports(&b.pubkey()) > SOL - SOL / 100 - RELAYER_REIMB_MAX);
    let _ = r0;
    // L-2: the rent the relayer was reimbursed out of principal comes back to the borrower
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    assert_eq!(env.loan(&loan).rent_payer, b.pubkey(), "rent refund goes to the borrower");
    env.svm.airdrop(&b.pubkey(), 3 * SOL).unwrap();
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), 2 * SOL);
    env.ok(&[ix], &b, &[]);
    let rented = [loan, lock_pda(&market_pda(&fx.mint), &b.pubkey()), ata(&loan, &fx.mint, &fx.mint_owner)];
    let rent: u64 = rented.iter().filter(|k| env.exists(k)).map(|k| env.lamports(k)).sum();
    let (b0, rl0) = (env.lamports(&b.pubkey()), env.lamports(&relayer.pubkey()));
    let ix = env.ix_close(&fx, &b.pubkey(), &loan, &b.pubkey());
    env.ok(&[ix], &b, &[]);
    assert!(env.lamports(&b.pubkey()) + 10_000 >= b0 + rent, "borrower did not get the rent back");
    assert_eq!(env.lamports(&relayer.pubkey()), rl0, "relayer collected the rent twice");
    // a random payer that is not the relayer is rejected
    let other = env.user(10);
    let b2 = env.user(1);
    env.fund_tokens(&fx, &b2, c);
    let ix = env.ix_open(&fx, &b2.pubkey(), &other.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &other, &[&b2], "Unauthorized");
}

#[test]
fn duplicate_and_substituted_accounts_rejected() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    fresh(&mut env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    // insurance account replaced with the pool vault (duplicate mutable / wrong PDA)
    let mut ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    ix.accounts[5].pubkey = vault_pda();
    assert!(env.send(&[ix], &b, &[]).is_err());
    // fake pool vault account (address not from Market)
    let mut ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    let pos = ix.accounts.iter().position(|m| m.pubkey == fx.quote_vault).unwrap();
    ix.accounts[pos].pubkey = fx.base_vault;
    assert!(env.send(&[ix], &b, &[]).is_err());
    // borrower token account that belongs to someone else
    let other = env.user(1);
    let other_ata = env.fund_tokens(&fx, &other, c);
    let mut ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    let pos = ix.accounts.iter().position(|m| m.pubkey == ata(&b.pubkey(), &fx.mint, &fx.mint_owner)).unwrap();
    ix.accounts[pos].pubkey = other_ata;
    assert!(env.send(&[ix], &b, &[]).is_err());
    // mint fingerprint changes after listing (extension added) -> every read fails
    let mut m = env.svm.get_account(&fx.mint).unwrap();
    m.data.extend_from_slice(&14u16.to_le_bytes());
    m.data.extend_from_slice(&64u16.to_le_bytes());
    m.data.extend(std::iter::repeat(0u8).take(64));
    env.set(fx.mint, m);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL, 7);
    env.fails(&[ix], &b, &[], "FingerprintChanged");
}

fn set_lp_outstanding(env: &mut Env, fx: &Fx, outstanding: u64) {
    let mut m = env.svm.get_account(&fx.lp_mint).unwrap();
    m.data[36..44].copy_from_slice(&outstanding.to_le_bytes());
    env.set(fx.lp_mint, m);
}
fn pool_lp_supply(env: &Env, fx: &Fx) -> u64 {
    let p = env.svm.get_account(&fx.pool).unwrap();
    u64::from_le_bytes(p.data[203..211].try_into().unwrap())
}

/// f_a and R_locked come from the LP mint: fully burned LP counts the whole lp fee;
/// > 1% outstanding stops new borrows; the LP mint must be the pool's.
#[test]
fn lp_lock_gates_borrows_and_sizes_the_cap() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.set_manip_k(&fx, DEFAULT_MANIP_K_BPS);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let lp = pool_lp_supply(&env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 3 * SOL);
    env.fund_tokens(&fx, &b, c);
    // 5% outstanding: refused
    set_lp_outstanding(&mut env, &fx, lp / 20);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL / 2, 7);
    env.fails(&[ix], &b, &[], "LpNotLocked");
    // 1% outstanding is the limit
    set_lp_outstanding(&mut env, &fx, lp / 100);
    // a different mint in the lp_mint slot is rejected
    let mut ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL / 2, 7);
    let pos = ix.accounts.iter().position(|m| m.pubkey == fx.lp_mint).unwrap();
    ix.accounts[pos].pubkey = fx.mint;
    env.fails(&[ix], &b, &[], "BadAddress");
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL / 2, 7);
    env.ok(&[ix], &b, &[]);
}

/// The cap scales with the locked share: with all LP burned (f_a = 25 bps, R_locked = R)
/// a loan fits that does not fit at 1% outstanding (f_a ≈ 24.8 bps, R_locked = 0.99 R).
#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins the mainnet manipulation cap that devnet-gates scales")]
fn lp_lock_scales_the_manipulation_cap() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let lp = pool_lp_supply(&env, &fx);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    // k such that the 0%-outstanding collateral limit is just above a 10 SOL book
    let r = {
        let q = env.token_amount_of(&fx.quote_vault);
        let p = env.svm.get_account(&fx.pool).unwrap();
        let pro = u64::from_le_bytes(p.data[271..279].try_into().unwrap());
        let cre = u64::from_le_bytes(p.data[279..287].try_into().unwrap());
        q - pro - cre
    };
    // the collateral bound divides by the tier LTV0 (TIER.ltv0_bps, 83%), not the market's:
    // limit(0%) = k·25bps·R/0.83, limit(1%) = k·24bps·0.99R/0.83
    let book = 10 * SOL;
    let k = ((book as u128 * TIER.ltv0_bps as u128 * 10_000 / (25 * r as u128)) + 10) as u16; // bps
    env.set_manip_k(&fx, k);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, book - book / 100);
    env.fund_tokens(&fx, &b, c);
    set_lp_outstanding(&mut env, &fx, lp / 100);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL / 10, 7);
    env.fails(&[ix], &b, &[], "ManipulationCap");
    set_lp_outstanding(&mut env, &fx, 0);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL / 10, 7);
    env.ok(&[ix], &b, &[]);
}

/// InternalReview M-3: deterministic addresses must not let a third party block a
/// borrower: pre-creating (and dusting) the next loan-vault ATA, or sending lamports
/// to the borrower's BlockedWallet PDA.
#[test]
fn m3_precreated_vault_and_prefunded_block_pda_do_not_block_a_borrower() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    fresh(&mut env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b, c);
    let griefer = env.user(5);
    let market = market_pda(&fx.mint);
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    // pre-create the loan's vault ATA and dust it
    let ix = ix_create_ata(&griefer.pubkey(), &loan, &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &griefer, &[]);
    let vault = ata(&loan, &fx.mint, &fx.mint_owner);
    env.set_token_amount(&vault, 1_000);
    // pre-fund the BlockedWallet PDA
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let ix = anchor_lang::solana_program::system_instruction::transfer(&griefer.pubkey(), &blocked_pda(&market, &b.pubkey()), rent);
    env.ok(&[ix], &griefer, &[]);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.ok(&[ix], &b, &[]);
    let l = env.loan(&loan);
    // the dust is counted as this loan's collateral (invariant 1 holds)
    assert_eq!(l.collateral, c + 1_000);
    env.assert_collateral_invariant(&fx, &[loan]);
    // a real block still blocks
    let b2 = env.user(10);
    let a = env.attestor.insecure_clone();
    let ix = env.ix_block(&fx, &b2.pubkey());
    env.ok(&[ix], &a, &[]);
    let c2 = env.tokens_for_value(&fx, SOL);
    env.fund_tokens(&fx, &b2, c2);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, SOL / 10, 7);
    env.fails(&[ix], &b2, &[], "WalletBlocked");
}

/// L-3: interest accrued is booked to lenders at the share in force at accrual, payments
/// split at the share in force when they land. Lowering the lender share while loans
/// accrue would credit lenders with more than reaches idle, so it is refused until no
/// loan is accruing; raising it is always allowed. Before the fix the lowering went
/// through and the repay left idle below what lenders were credited.
#[test]
fn l3_lender_share_cannot_be_lowered_while_loans_accrue() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let admin = env.admin.insecure_clone();
    let mut a = env.params();
    a.lender_share_bps = 9_000;
    a.insurance_share_bps = 700;
    a.treasury_share_bps = 300;
    let ix = env.ix_set_params(a.clone(), &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
    let (b, loan, _) = std_loan(&mut env, &fx);
    env.warp(3 * DAY);
    let mut lower = a.clone();
    lower.lender_share_bps = 8_500;
    lower.insurance_share_bps = 1_000;
    lower.treasury_share_bps = 500;
    let ix = env.ix_set_params(lower.clone(), &admin.pubkey());
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    // raising stays allowed
    let mut higher = a.clone();
    higher.lender_share_bps = 9_200;
    higher.insurance_share_bps = 500;
    higher.treasury_share_bps = 300;
    let ix = env.ix_set_params(higher, &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
    // once nothing accrues the share may come down again
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), 3 * SOL);
    env.ok(&[ix], &b, &[]);
    env.assert_vault_invariant();
    let p = env.pool();
    assert!(p.idle_lamports as u128 + 2 >= p.total_assets(), "idle {} below lenders' claims {}", p.idle_lamports, p.total_assets());
    env.next_slot();
    let ix = env.ix_set_params(lower, &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
}

/// I-6: the rate curve is bounded at 2× the §5.2 provisional values.
#[test]
fn i6_rate_curve_bounds() {
    let mut env = Env::new();
    env.initialize();
    let admin = env.admin.insecure_clone();
    for (field, v) in [(0, MAX_BASE_APR_BPS + 1), (1, MAX_SLOPE1_BPS + 1), (2, MAX_SLOPE2_BPS + 1), (3, MIN_U_OPT_BPS - 1), (3, MAX_U_OPT_BPS + 1)] {
        let mut a = env.params();
        match field {
            0 => a.rate.l2_base_bps = v,
            1 => a.rate.slope1_bps = v,
            2 => a.rate.slope2_bps = v,
            _ => a.rate.u_opt_bps = v,
        }
        let ix = env.ix_set_params(a, &admin.pubkey());
        env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
        env.next_slot();
    }
    let mut a = env.params();
    a.rate.l1_base_bps = MAX_BASE_APR_BPS;
    a.rate.slope2_bps = MAX_SLOPE2_BPS;
    let ix = env.ix_set_params(a, &admin.pubkey());
    env.ok(&[ix], &admin, &[]);
}

/// I-2: the guardian can remove a keeper (§6.2); only the admin adds keepers. The last
/// keeper cannot be removed (an empty keeper set would freeze liquidations indefinitely;
/// the guardian's bounded stop is the 6 h PAUSE_LIQUIDATE).
#[test]
fn i2_guardian_removes_a_keeper() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let k = env.keeper.pubkey();
    let k2 = env.user(1);
    let (g, admin) = (env.guardian.insecure_clone(), env.admin.insecure_clone());
    let mut keepers = [anchor_lang::prelude::Pubkey::default(); 8];
    keepers[0] = k;
    keepers[1] = k2.pubkey();
    let ix = anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
        vouch::ID,
        &anchor_lang::InstructionData::data(&vouch::instruction::SetRoles {
            args: vouch::RolesArgs {
                admin: admin.pubkey(),
                guardian: g.pubkey(),
                risk_attestor: env.attestor.pubkey(),
                relayer: anchor_lang::prelude::Pubkey::default(),
                keepers,
                lp_allowlist: [anchor_lang::prelude::Pubkey::default(); 4],
            },
        }),
        anchor_lang::ToAccountMetas::to_account_metas(&vouch::accounts::AdminConfig { admin: admin.pubkey(), config: config_pda() }, None),
    );
    env.ok(&[ix], &admin, &[]);
    let ix_rm = |who: &anchor_lang::prelude::Pubkey, keeper: anchor_lang::prelude::Pubkey| {
        anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
            vouch::ID,
            &anchor_lang::InstructionData::data(&vouch::instruction::RemoveKeeper { keeper }),
            anchor_lang::ToAccountMetas::to_account_metas(&vouch::accounts::SetPause { authority: *who, config: config_pda() }, None),
        )
    };
    let stranger = env.user(1);
    env.fails(&[ix_rm(&stranger.pubkey(), k)], &stranger, &[], "Unauthorized");
    env.ok(&[ix_rm(&g.pubkey(), k)], &g, &[]);
    let c: vouch::Config = env.account(&config_pda());
    assert!(!c.is_keeper(&k) && c.is_keeper(&k2.pubkey()));
    env.next_slot();
    env.fails(&[ix_rm(&g.pubkey(), k)], &g, &[], "BadAddress");
    // the last keeper stays
    env.fails(&[ix_rm(&g.pubkey(), k2.pubkey())], &g, &[], "ParamOutOfBounds");
    // cranks stay permissionless
    let ix = env.ix_crank(&fx);
    let kp = env.keeper.insecure_clone();
    env.ok(&[ix], &kp, &[]);
}

/// Devnet staging build (`devnet-gates`): with the staging pool's real seeding (1 SOL senior,
/// 0.5 SOL junior, 0.1 SOL insurance) and a coin pool shrunk to ≈ 100 SOL of real reserves at
/// the same price, at the default k = 0.35 and after only the devnet 10 min seasoning, a 0.1
/// SOL Flex loan opens and repays. A mainnet build refuses that market at listing (150 SOL R
/// gate), its k·f_a·R cap (≈ 0.09 SOL) leaves no 0.1 SOL loan, and so does its per-coin cap
/// of 2% of the 1.5 SOL equity.
#[cfg(feature = "devnet-gates")]
#[test]
fn devnet_gates_allow_a_tenth_sol_flex_loan_on_a_100_sol_pool() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let fx = env.load_pump();
    let lp = env.user(10);
    let ix = env.ix_deposit(&lp.pubkey(), 0, SOL);
    env.ok(&[ix], &lp, &[]);
    let ix = env.ix_deposit(&lp.pubkey(), 1, SOL / 2);
    env.ok(&[ix], &lp, &[]);
    // insurance ≥ 45% of the insured book: 0.1 SOL of insurance carries ≈ 0.22 SOL of loans
    let ins = insurance_pda();
    let mut acc = env.svm.get_account(&ins).unwrap();
    acc.lamports += SOL / 10;
    env.set(ins, acc);
    // shrink the pool to ≈ 100 SOL at the same price: quote side (vault + virtual) and base
    // side by the same factor
    let q = env.token_amount_of(&fx.quote_vault);
    env.move_price(&fx, 100 * SOL, q);
    let b0 = env.token_amount_of(&fx.base_vault);
    env.set_token_amount(&fx.base_vault, (b0 as u128 * (100 * SOL) as u128 / q as u128) as u64);
    env.create_seller_accounts(&fx);
    let ix = env.ix_list_market(&fx, env.list_args(0));
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
    // no set_manip_k: the market keeps the listing default k = 0.76
    env.warp(72 * HOUR); // the old seasoning span keeps this suite's clocks; no wait is required now
    env.crank(&fx);
    env.crank_for(&fx, 35 * 60);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, SOL / 10, 7);
    env.ok(&[ix], &b, &[]);
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    assert_eq!(env.loan(&loan).principal, SOL / 10);
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), SOL);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
}
