//! Slice 4–5: health, keeper liquidation through the real pump AMM `sell_v2`
//! CPI (mainnet binary + accounts), staged slices, auction fallback, bad-debt
//! waterfall, borrower protection rules and repay-with-collateral.
mod common;
use common::*;
use solana_signer::Signer;
use vouch::constants::*;
use vouch::pump::ata;

type Kp = solana_keypair::Keypair;
type Pk = anchor_lang::prelude::Pubkey;

fn fresh(env: &mut Env, fx: &Fx) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
}

/// 2 SOL loan against ~10 SOL of collateral (LTV ≈ 20%, L1).
fn open(env: &mut Env, fx: &Fx) -> (Kp, Pk) {
    open_sized(env, fx, 10 * SOL, 2 * SOL)
}

/// A loan of `principal` against ~`value` of collateral. The market's whole Flex collateral
/// stays ≤ k·f_a·R/LTV0 ≈ 11.5 SOL of spot value at the k ceiling 0.8, and a forced sale of it
/// must fit the sale window, which a crash shrinks with the reserve at the anchor.
fn open_sized(env: &mut Env, fx: &Fx, value: u64, principal: u64) -> (Kp, Pk) {
    fresh(env, fx);
    let b = env.user(10);
    let c = env.tokens_for_value(fx, value);
    env.fund_tokens(fx, &b, c);
    let ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, principal, 7);
    env.ok(&[ix], &b, &[]);
    (b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0))
}

/// Crash the pool, let keepers observe it in two slots ≥ 2 s apart (H-1: HARD/SOFT-1
/// confirm on two confirmation samples), flag; returns with the clock one slot later.
fn crash_and_flag(env: &mut Env, fx: &Fx, loan: &Pk, num: u64, den: u64) {
    env.move_price(fx, num, den);
    confirm_and_flag(env, fx, loan);
}

/// The keeper's flow before a sale: two cranks and the flag, 3 s apart in distinct slots, so
/// the HARD/SOFT-1 confirmation pair and the sale anchor's three samples are all fresh
/// (R6-M1); the sale goes in the next slot.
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

/// Every keeper liquidation requests LIQUIDATE_CU_LIMIT (clients/ts) and must leave
/// ≥ 30% of it unused (README "Compute").
fn liquidate(env: &mut Env, fx: &Fx, loan: &Pk, borrower: &Pk) -> Result<litesvm::types::TransactionMetadata, String> {
    let k = env.keeper.insecure_clone();
    let ix = env.ix_liquidate(fx, &k.pubkey(), loan, borrower);
    let r = env.send(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[]);
    if let Ok(m) = &r {
        assert!(m.compute_units_consumed * 10 <= LIQUIDATE_CU_LIMIT as u64 * 7, "liquidate used {} CU", m.compute_units_consumed);
    }
    r
}

fn check_invariants(env: &Env, fx: &Fx, loans: &[Pk]) {
    env.assert_vault_invariant();
    env.assert_collateral_invariant(fx, loans);
    env.assert_seller_clean(fx);
    for l in loans {
        if env.exists(l) {
            let loan = env.loan(l);
            let o = vouch::state::loan::owed(loan.principal, loan.rate_bps, loan.t0, loan.term_end, env.now).unwrap();
            let closed = matches!(loan.status, vouch::LoanStatus::Repaid | vouch::LoanStatus::Closed);
            assert_eq!(o.debt() == 0 || loan.status == vouch::LoanStatus::BadDebt, closed || loan.status == vouch::LoanStatus::BadDebt, "invariant 3");
        }
    }
}

#[test]
fn soft_liquidation_real_sell_cpi() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let c0 = env.loan(&loan).collateral;
    // healthy: flag clears, liquidate refuses
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    assert!(liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap_err().contains("Healthy"));

    // -63%: LTV ≈ 55% (soft band 50–60%)
    env.move_price(&fx, 37, 100);
    let ix = env.ix_flag(&fx, &loan);
    let ix2 = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    // flag + liquidate in one slot/bundle cannot confirm (03 §I #14)
    env.fails(&[ix_cu(600_000), ix, ix2], &k, &[], "SameSlot");
    env.warp(3);
    env.crank(&fx);
    env.warp(3);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    let l = env.loan(&loan);
    assert_eq!(l.breach_kind, vouch::BreachKind::Soft);
    env.next_slot();
    // non-keeper cannot liquidate
    let s = env.user(1);
    let ix = env.ix_liquidate(&fx, &s.pubkey(), &loan, &b.pubkey());
    env.fails(&[ix_cu(400_000), ix], &s, &[], "Unauthorized");

    let pool_base0 = env.token_amount_of(&fx.base_vault);
    let keeper0 = env.lamports(&k.pubkey());
    let ins0 = env.lamports(&insurance_pda());
    let meta = liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    println!("liquidate CU: {}", meta.compute_units_consumed);
    assert!(meta.compute_units_consumed <= 250_000, "CU budget §6.11");
    let l = env.loan(&loan);
    let sold = c0 - l.collateral;
    assert!(sold > 0 && sold <= c0 / 5, "SOFT-1 sells ≤ 20%: sold {sold} of {c0}");
    assert_eq!(env.token_amount_of(&fx.base_vault), pool_base0 + sold, "tokens really went into the pump pool");
    assert!(env.lamports(&k.pubkey()) > keeper0 - 10_000, "keeper fee paid");
    assert!(env.lamports(&insurance_pda()) > ins0);
    // the 20% slice cured the loan: breach (and the round counter) reset
    assert_eq!(l.breach_since, 0);
    assert!(l.principal < 2 * SOL);
    check_invariants(&env, &fx, &[loan]);

    // SOFT-2: a later round needs TWAP_2m confirmation and slot spacing. Price falls
    // again; we put the loan into "round 2" directly to reach that branch.
    env.move_price(&fx, 80, 100);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    assert!(env.loan(&loan).breach_since > 0);
    let mut l: vouch::Loan = env.loan(&loan);
    l.liq_rounds = 1;
    l.last_liq_slot = env.slot;
    write_loan(&mut env, &loan, &l);
    env.next_slot();
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap_err();
    assert!(e.contains("NotConfirmed") || e.contains("SameSlot"), "{e}");
    // README gap 1: the old ±10%-clamped ring needed ~96 min to confirm a crash like
    // this. The unclamped TWAP_2m (confirmation ring) follows a sustained move in
    // ~2 min when keepers crank every 10 s, as they do during a breach.
    env.crank_dense(&fx, 130);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    // Confirmed now, but the pool sits ~70% under the clamped TWAP30 anchor: the
    // dislocation budget (docs/oracle-attack.md) holds SOFT-2 back. This loan is still
    // solvent; a further fall would take the HARD path.
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap_err();
    assert!(e.contains("DislocationBudget"), "{e}");
    // once the slow anchor has followed the crash, SOFT-2 rounds proceed
    env.crank_for(&fx, 120 * 60);
    env.crank_dense(&fx, 130);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    let before = env.loan(&loan).collateral;
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    let after = env.loan(&loan).collateral;
    assert!(after < before && before - after <= before / 2 + 1, "SOFT-2 rounds ≤ 50%");
    check_invariants(&env, &fx, &[loan]);
}

fn write_loan(env: &mut Env, k: &Pk, l: &vouch::Loan) {
    let mut acc = env.svm.get_account(k).unwrap();
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(l, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(*k, acc);
}

#[test]
fn hard_liquidation_repays_and_returns_rest() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    // after the −70% crash the sale window (k·f_a·R_ref/LTV0, R_ref the reserve at the anchor)
    // holds about 6 SOL of anchor value: a 5 SOL bag sells whole
    let (b, loan) = open_sized(&mut env, &fx, 5 * SOL, SOL);
    crash_and_flag(&mut env, &fx, &loan, 30, 100); // LTV ≈ 67% ≥ 60%
    assert_eq!(env.loan(&loan).breach_kind, vouch::BreachKind::Hard);
    let b_sol0 = env.lamports(&b.pubkey());
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    let l = env.loan(&loan);
    assert_eq!(l.status, vouch::LoanStatus::Repaid);
    assert_eq!(l.collateral, 0);
    // the rest of the tokens are back with the borrower, surplus SOL (if any) too
    assert!(env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner)) > 0);
    assert!(env.lamports(&b.pubkey()) >= b_sol0);
    check_invariants(&env, &fx, &[loan]);
    let ix = env.ix_close(&fx, &b.pubkey(), &loan, &b.pubkey());
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.market(&fx).total_collateral, 0);
}

#[test]
fn expiry_sells_debt_plus_penalty_only() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    env.warp(7 * DAY + GRACE_S + 60);
    env.crank_for(&fx, 120);
    env.keeper_samples(&fx);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    assert_eq!(env.loan(&loan).breach_kind, vouch::BreachKind::Expiry);
    env.next_slot();
    let c0 = env.loan(&loan).collateral;
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    let l = env.loan(&loan);
    assert_eq!(l.status, vouch::LoanStatus::Repaid);
    let returned = env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner));
    assert!(returned > c0 / 2, "most tokens returned: {returned} of {c0}");
    check_invariants(&env, &fx, &[loan]);
}

/// InternalReview M-1: the shortfall is written off inside the liquidation that empties
/// the collateral, so no LP can exit at the pre-loss share price in between.
#[test]
fn bad_debt_waterfall_insurance_then_junior() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    // drain insurance to rent so the junior tranche absorbs the loss
    let ins = insurance_pda();
    let mut acc = env.svm.get_account(&ins).unwrap();
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let ins_spare = 10_000_000;
    acc.lamports = rent + ins_spare;
    env.set(ins, acc);
    crash_and_flag(&mut env, &fx, &loan, 12, 100); // value < debt
    let p0 = env.pool();
    // H-2: the crash shrinks the sale window (k·f_a·R_ref/LTV0, LTV0 the 83% launch ceiling)
    // below this bag, so the HARD sale is clamped and the rest sells in the next window; only
    // the sale that empties the collateral writes the shortfall off (M-1)
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    for _ in 0..3 {
        if env.loan(&loan).collateral == 0 {
            break;
        }
        assert_ne!(env.loan(&loan).status, vouch::LoanStatus::BadDebt, "written off with collateral left");
        env.warp(SALE_WINDOW_S);
        confirm_and_flag(&mut env, &fx, &loan);
        liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    }
    let l = env.loan(&loan);
    assert_eq!(l.collateral, 0);
    // written off in the same instruction (M-1), no settle_bad_debt call needed
    assert_eq!(l.status, vouch::LoanStatus::BadDebt, "shortfall left open after the sale");
    let p1 = env.pool();
    assert_eq!(env.lamports(&ins), rent, "insurance (incl. this sale's penalty share) used first");
    assert!(p1.tranches[1].assets < p0.tranches[1].assets, "junior absorbs next");
    assert!(p1.tranches[0].assets >= p0.tranches[0].assets, "senior untouched while junior has assets");
    assert!(p1.bad_debt_total > 0);
    let payer = env.user(1);
    check_invariants(&env, &fx, &[loan]);
    // already written off: settle_bad_debt has nothing left; the borrower can close the empty loan
    let ix = env.ix_settle(&fx, &loan, &b.pubkey());
    assert!(env.send(&[ix], &payer, &[]).is_err());
    let ix = env.ix_close(&fx, &b.pubkey(), &loan, &b.pubkey());
    env.ok(&[ix], &b, &[]);
}

#[test]
fn dust_donations_to_seller_do_not_brick_liquidation() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let market = market_pda(&fx.mint);
    let seller = seller_pda(&market);
    let base_ata = ata(&seller, &fx.mint, &fx.mint_owner);
    env.set_token_amount(&base_ata, 1_000);
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    assert_eq!(env.token_amount_of(&base_ata), 1_000, "donation untouched, sale measured by delta");
    env.assert_vault_invariant();
}

#[test]
fn substituted_pump_accounts_rejected() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    let k = env.keeper.insecure_clone();
    // fake buyback recipient (keeper's own WSOL account)
    let ix = ix_create_ata(&k.pubkey(), &k.pubkey(), &WSOL, &SPL_TOKEN);
    env.ok(&[ix], &k, &[]);
    let mut ix = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    let pos = ix.accounts.iter().position(|m| m.pubkey == fx.buyback).unwrap();
    ix.accounts[pos].pubkey = ata(&k.pubkey(), &WSOL, &SPL_TOKEN);
    env.fails(&[ix_cu(400_000), ix], &k, &[], "BadBuybackRecipient");
    // fake AMM program id
    let mut ix = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    let pos = ix.accounts.iter().position(|m| m.pubkey == PUMP_AMM).unwrap();
    ix.accounts[pos].pubkey = vouch::ID;
    assert!(env.send(&[ix_cu(400_000), ix], &k, &[]).is_err());
    // surplus redirected to the keeper instead of the borrower
    let mut ix = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    let pos = ix.accounts.iter().rposition(|m| m.pubkey == b.pubkey()).unwrap();
    ix.accounts[pos].pubkey = k.pubkey();
    assert!(env.send(&[ix_cu(400_000), ix], &k, &[]).is_err());
    // the real accounts still work
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
}

#[test]
fn liquidation_pause_is_bounded() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_LIQUIDATE, 0, false);
    env.ok(&[ix], &g, &[]);
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    assert!(liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap_err().contains("Paused"));
    env.warp(LIQ_PAUSE_MAX_S + 1);
    confirm_and_flag(&mut env, &fx, &loan);
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
}

#[test]
fn dutch_auction_fallback() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    let anyone = env.user(100);
    // too early
    let ix = env.ix_start_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "AuctionNotReady");
    env.warp(AUCTION_AFTER_S + 1);
    env.crank_dense(&fx, 130);
    env.next_slot();
    // TWAP_2m confirms, but the slow anchor (clamped TWAP30) has not followed the
    // crash yet: a breach flagged on fast prices cannot start an auction (C-1)
    let ix = env.ix_start_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "NotConfirmed");
    env.crank_for(&fx, 3 * 3600);
    env.crank_dense(&fx, 130);
    env.next_slot();
    let ix = env.ix_start_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    let l = env.loan(&loan);
    assert_eq!(l.status, vouch::LoanStatus::Auction);
    // keepers cannot sell into the pool during the auction
    assert!(liquidate(&mut env, &fx, &loan, &b.pubkey()).is_err());
    // halfway down the decay curve a bidder buys
    env.warp(AUCTION_TAIL_S / 2);
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    let bid0 = env.lamports(&anyone.pubkey());
    let ix = env.ix_bid(&fx, &anyone.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    env.ok(&[ix], &anyone, &[]);
    let l = env.loan(&loan);
    assert_eq!(l.status, vouch::LoanStatus::Repaid);
    let got = env.token_amount_of(&ata(&anyone.pubkey(), &fx.mint, &fx.mint_owner));
    assert!(got > 0);
    let paid = bid0 - env.lamports(&anyone.pubkey());
    assert!(paid >= 2 * SOL && paid < 3 * SOL, "paid {paid}");
    check_invariants(&env, &fx, &[loan]);
}

/// A shortfall auction: the coin falls to 12% (the lot is worth ≈ 1.2 SOL against a 2 SOL
/// debt), keepers confirm and flag the breach, the slow anchor follows (C-1), and anyone
/// starts the auction. Returns the borrower, the loan and a funded bidder with a token ATA.
fn shortfall_auction(env: &mut Env, fx: &Fx) -> (Kp, Pk, Kp) {
    let (b, loan) = open(env, fx);
    crash_and_flag(env, fx, &loan, 12, 100);
    env.warp(AUCTION_AFTER_S + 1);
    env.crank_for(fx, 3 * 3600);
    env.crank_dense(fx, 130);
    env.next_slot();
    let bidder = env.user(100);
    let ix = env.ix_start_auction(fx, &loan);
    env.ok(&[ix], &bidder, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Auction);
    let ix = ix_create_ata(&bidder.pubkey(), &bidder.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &bidder, &[]);
    env.next_slot();
    (b, loan, bidder)
}

/// Bid up to `keep` tokens short of the whole lot, one bid per sale window, until the loan
/// leaves the auction or only `keep` tokens are left. Returns the last refusal, if any.
fn bid_down_to(env: &mut Env, fx: &Fx, bidder: &Kp, loan: &Pk, borrower: &Pk, keep: u64) -> Option<String> {
    let mut last = None;
    for _ in 0..12 {
        let l = env.loan(loan);
        if l.status != vouch::LoanStatus::Auction || l.collateral <= keep {
            break;
        }
        let ix = env.ix_bid(fx, &bidder.pubkey(), loan, borrower, l.collateral - keep, 100 * SOL);
        last = env.send(&[ix], bidder, &[]).err();
        env.warp(130);
        env.crank(fx);
        env.next_slot();
    }
    last
}

/// Internal review 7, R7-H1 trigger A: a top-up during the auction used to grow
/// `collateral` but not `lot_remaining`; bidders then exhausted the lot below the debt and
/// the loan sat in `Auction` forever with the top-up (worth ≈ 0.01 SOL here, so its price is
/// not 0), every bid `ZeroAmount`, no write-off. The top-up is now refused, and bidding out
/// the lot writes the shortfall off inline, through the waterfall, counted on the borrower
/// (R7-I5).
#[test]
fn r7_h1_top_up_during_auction_cannot_strand_the_loan() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan, bidder) = shortfall_auction(&mut env, &fx);
    let top = env.tokens_for_value(&fx, SOL / 100);
    env.set_token_amount(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner), top);
    let ix = env.ix_add_collateral(&fx, &b.pubkey(), &loan, top);
    let top_up = env.send(&[ix], &b, &[]);
    env.next_slot();
    let p0 = env.pool();
    let last = bid_down_to(&mut env, &fx, &bidder, &loan, &b.pubkey(), 0);
    let l = env.loan(&loan);
    assert_eq!(l.status, vouch::LoanStatus::BadDebt, "stuck in auction with {} tokens; last bid: {last:?}", l.collateral);
    assert_eq!(l.collateral, 0);
    let e = top_up.expect_err("add_collateral accepted during the auction");
    assert!(e.contains("BadLoanStatus"), "{e}");
    assert!(env.pool().bad_debt_total > p0.bad_debt_total, "the waterfall ran");
    let stats: vouch::Borrower = env.account(&borrower_pda(&b.pubkey()));
    assert!(stats.bad_debt_lamports > 0, "R7-I5: the auction write-off is counted");
    check_invariants(&env, &fx, &[loan]);
}

/// R7-H1 trigger B: a bidder buys all but a dust remainder worth < 1 lamport and lets the
/// round expire. The cusp reset used to price the remainder at 0 and every bid reverted
/// `AuctionPrice`, so the shortfall was never written off. The remainder now sells at the
/// floor (the whole of it for 1–2 lamports) and the loan reaches `BadDebt`.
#[test]
fn r7_h1_dust_left_at_a_cusp_reset_still_sells() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan, bidder) = shortfall_auction(&mut env, &fx);
    let dust = [1_000u64, 100, 10, 1].into_iter().find(|&d| env.spot_value(&fx, d) == 0).expect("a lot worth 0 lamports");
    let last = bid_down_to(&mut env, &fx, &bidder, &loan, &b.pubkey(), dust);
    let l = env.loan(&loan);
    assert_eq!((l.status, l.collateral), (vouch::LoanStatus::Auction, dust), "last bid: {last:?}");
    env.warp(AUCTION_TAIL_S + 1);
    env.crank(&fx);
    env.next_slot();
    let sol0 = env.lamports(&bidder.pubkey());
    let ix = env.ix_bid(&fx, &bidder.pubkey(), &loan, &b.pubkey(), u64::MAX, SOL);
    env.ok(&[ix], &bidder, &[]);
    let paid = sol0 - env.lamports(&bidder.pubkey());
    assert!((1..=2 + 10_000).contains(&paid), "dust cost {paid} (incl. the tx fee)");
    let l = env.loan(&loan);
    assert_eq!((l.status, l.collateral), (vouch::LoanStatus::BadDebt, 0));
    let stats: vouch::Borrower = env.account(&borrower_pda(&b.pubkey()));
    assert!(stats.bad_debt_lamports > 0);
    check_invariants(&env, &fx, &[loan]);
}

/// Internal review 7, R7-M1: `[buy → flag → sell]` in one transaction used to clear a
/// breach on the pumped spot, resetting `breach_since` and `liq_rounds`; one such bundle
/// every ≤ 59 s kept `start_auction` at `AuctionNotReady` for good. A clear now also needs
/// the two newest earlier-slot samples (and TWAP_2m) healthy, so the breach holds and the
/// auction opens on schedule. Each round the attacker also leaves one pumped confirmation
/// sample in an earlier slot (`[pump, crank, dump]` 3 s before), which the higher-of-two
/// `confirm_pair` would have accepted; the lower of the two does not.
#[test]
fn r7_m1_same_tx_pump_cannot_clear_a_breach() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (_b, loan) = open(&mut env, &fx);
    // a real crash the slow anchor has already followed (C-1), then the keepers' flag
    env.move_price(&fx, 30, 100);
    env.crank_for(&fx, 3 * 3600);
    env.crank_dense(&fx, 130);
    confirm_and_flag(&mut env, &fx, &loan);
    let l0 = env.loan(&loan);
    assert!(l0.breach_since > 0 && l0.status == vouch::LoanStatus::Liquidating);
    let attacker = env.user(10);
    // every 50 s for 5 minutes, between keeper cranks (every 10 s during a breach)
    for _ in 0..6 {
        env.warp(3);
        env.move_price(&fx, 100, 30);
        env.crank(&fx);
        env.move_price(&fx, 30, 100);
        env.next_slot();
        env.warp(3);
        env.move_price(&fx, 100, 30);
        let ix = env.ix_flag(&fx, &loan);
        let r = env.send(&[ix], &attacker, &[]);
        env.move_price(&fx, 30, 100);
        r.unwrap();
        let l = env.loan(&loan);
        assert_eq!(l.breach_since, l0.breach_since, "a same-tx pump cleared the breach");
        assert_eq!(l.status, vouch::LoanStatus::Liquidating);
        env.crank_dense(&fx, 50);
        env.next_slot();
    }
    // the pumped samples left in the ring hold TWAP_2m up while the bundles run (start_auction's
    // C-1 confirmation); once they stop, keepers' samples bring it back and the auction opens on
    // the original breach clock. Before R7-M1 the breach was gone and this was AuctionNotReady.
    env.crank_dense(&fx, 130);
    env.next_slot();
    let ix = env.ix_start_auction(&fx, &loan);
    env.ok(&[ix], &attacker, &[]);
    let l = env.loan(&loan);
    assert_eq!((l.status, l.breach_since), (vouch::LoanStatus::Auction, l0.breach_since));
}

/// R7-M1, the honest side: once the price has really recovered and keepers have sampled it
/// (two samples, and a healthy TWAP_2m), a flag still clears the breach.
#[test]
fn r7_m1_a_held_recovery_still_clears_the_breach() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (_b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    assert!(env.loan(&loan).breach_since > 0);
    env.move_price(&fx, 100, 30);
    // one sample of the recovery is not enough
    env.warp(3);
    env.crank(&fx);
    env.next_slot();
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    assert!(env.loan(&loan).breach_since > 0, "cleared on one recovered sample");
    env.crank_dense(&fx, 130);
    env.next_slot();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    let l = env.loan(&loan);
    assert_eq!((l.breach_since, l.status), (0, vouch::LoanStatus::Active));
}

#[test]
fn adl_protection_fires_once() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let mut r = vouch::ProtectionArgs::default();
    r.adl = vouch::AdlRule { armed: true, trigger_bps: 4_000, target_bps: 2_500 };
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan, r);
    env.ok(&[ix], &b, &[]);
    // -55%: LTV ≈ 45% (above ADL trigger, below LT); TWAP_2m confirms in ~2 min
    env.move_price(&fx, 45, 100);
    env.crank_dense(&fx, 130);
    env.next_slot();
    let k = env.keeper.insecure_clone();
    let c0 = env.loan(&loan).collateral;
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 0);
    let m = env.ok(&[ix_cu(400_000), ix], &k, &[]);
    println!("execute_protection CU: {}", m.compute_units_consumed);
    let l = env.loan(&loan);
    assert!(l.collateral < c0);
    assert!(!l.protection.adl.armed, "rule consumed");
    env.next_slot();
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 0);
    env.fails(&[ix_cu(400_000), ix], &k, &[], "ProtectionNotTriggered");
    check_invariants(&env, &fx, &[loan]);
}

#[test]
fn take_profit_needs_persistence_and_repays_first() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let o: Vec<u8> = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    // last.p_q64 lives after the ring: 8 + 32 + 64*48 + 16
    let off = 8 + 32 + 64 * 48 + 16;
    let p_now = u128::from_le_bytes(o[off..off + 16].try_into().unwrap());
    let mut r = vouch::ProtectionArgs::default();
    r.tp = vouch::PriceRule { armed: true, trigger_q64: p_now + p_now / 20, sell_bps: 10_000, persist_s: 120 };
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan, r);
    env.ok(&[ix], &b, &[]);
    let k = env.keeper.insecure_clone();
    // price +30% but only just now: not held long enough
    env.move_price(&fx, 130, 100);
    env.crank(&fx);
    env.next_slot();
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 1);
    env.fails(&[ix_cu(400_000), ix], &k, &[], "ProtectionNotTriggered");
    env.crank_dense(&fx, 130);
    env.next_slot();
    let c0 = env.loan(&loan).collateral;
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 1);
    env.ok(&[ix_cu(400_000), ix], &k, &[]);
    let l = env.loan(&loan);
    assert_eq!(l.status, vouch::LoanStatus::Repaid, "sell up to 100%: proceeds repay first");
    // F-1: a voluntary sale sells only what repays the loan (2 SOL of ~13 SOL); the
    // rest of the collateral goes back to the borrower
    let back = env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner));
    assert!(back > c0 / 2 && back < c0, "returned {back} of {c0}");
    check_invariants(&env, &fx, &[loan]);
}

#[test]
fn stop_loss_fires_on_sustained_drop() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let o: Vec<u8> = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    let off = 8 + 32 + 64 * 48 + 16;
    let p_now = u128::from_le_bytes(o[off..off + 16].try_into().unwrap());
    let mut r = vouch::ProtectionArgs::default();
    r.sl = vouch::PriceRule { armed: true, trigger_q64: p_now - p_now / 20, sell_bps: 5_000, persist_s: 60 };
    let ix = env.ix_set_protection(&fx, &b.pubkey(), &loan, r);
    env.ok(&[ix], &b, &[]);
    env.move_price(&fx, 80, 100);
    env.crank_dense(&fx, 130);
    env.next_slot();
    let k = env.keeper.insecure_clone();
    let c0 = env.loan(&loan).collateral;
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &loan, &b.pubkey(), 2);
    env.ok(&[ix_cu(400_000), ix], &k, &[]);
    let l = env.loan(&loan);
    // half the collateral (~4 SOL after the drop) covers the 2 SOL debt: repaid, rest returned
    assert_eq!(l.status, vouch::LoanStatus::Repaid);
    assert!(!l.protection.sl.armed);
    assert_eq!(env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner)), c0 - c0 / 2);
    check_invariants(&env, &fx, &[loan]);
}

/// offchain-review-1 H-1: a TP/SL is accepted only out of the money by 2% against every
/// current price, at `open_loan` and at `set_protection`. Before the fix a crafted transaction
/// could arm an SL above the price (or a TP at 1) that sold 100% of the collateral one
/// `persist_s` later. An unchanged rule is not re-checked; disarming needs no price.
#[test]
fn protection_triggers_must_be_out_of_the_money() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let p = env.oracle_last(&fx);
    let rule = |trigger_q64: u128, sell_bps: u16| vouch::PriceRule { armed: true, trigger_q64, sell_bps, persist_s: 60 };
    let set = |env: &mut Env, r: vouch::ProtectionArgs| env.ix_set_protection(&fx, &b.pubkey(), &loan, r);
    // the hidden sell order of the review: SL far above the price, sell everything
    for sl in [p * 2, p, p - p / 200] {
        let mut r = vouch::ProtectionArgs::default();
        r.sl = rule(sl, 10_000);
        let ix = set(&mut env, r);
        env.fails(&[ix], &b, &[], "ProtectionTriggerTooClose");
    }
    // TP at 1, at the price, 1% above it
    for tp in [1, p, p + p / 100] {
        let mut r = vouch::ProtectionArgs::default();
        r.tp = rule(tp, 10_000);
        let ix = set(&mut env, r);
        env.fails(&[ix], &b, &[], "ProtectionTriggerTooClose");
    }
    // 5% out of the money on both sides is accepted
    let mut r = vouch::ProtectionArgs::default();
    r.sl = rule(p - p / 20, 5_000);
    r.tp = rule(p + p / 20, 5_000);
    let ix = set(&mut env, r);
    env.ok(&[ix], &b, &[]);
    // the price falls 4% toward the SL: the stored SL is no longer 2% away, but resubmitting
    // it unchanged with a new TP passes; changing it is checked again
    env.move_price(&fx, 96, 100);
    env.crank_dense(&fx, 30);
    env.next_slot();
    let p2 = env.oracle_last(&fx);
    assert!(p2 < p - p / 40 && p - p / 20 > p2 - p2 / 50, "the stored SL is now within 2%");
    r.tp = rule(p * 2, 5_000);
    let ix = set(&mut env, r);
    env.ok(&[ix], &b, &[]);
    r.sl.persist_s = 120;
    let ix = set(&mut env, r);
    env.fails(&[ix], &b, &[], "ProtectionTriggerTooClose");
    // a stale oracle refuses arming a new rule but never disarming
    env.warp(MAX_OBS_AGE_S + 10);
    r.sl = rule(p2 / 2, 5_000);
    let ix = set(&mut env, r);
    env.fails(&[ix], &b, &[], "StaleOracle");
    let ix = set(&mut env, vouch::ProtectionArgs::default());
    env.ok(&[ix], &b, &[]);
    assert!(!env.loan(&loan).protection.sl.armed && !env.loan(&loan).protection.tp.armed);
    // open_loan applies the same bound (live spot in the band as well)
    env.crank(&fx);
    env.next_slot();
    let p3 = env.oracle_last(&fx);
    // (a second bag inside the market's Flex collateral bound with the first)
    let b2 = env.user(10);
    let c = env.tokens_for_value(&fx, SOL);
    env.fund_tokens(&fx, &b2, c);
    let mut hidden = vouch::ProtectionArgs::default();
    hidden.sl = rule(p3 * 2, 10_000);
    let ix = env.ix_open_with(&fx, &b2.pubkey(), &b2.pubkey(), 0, c, SOL / 5, 7, Some(hidden));
    env.fails(&[ix], &b2, &[], "ProtectionTriggerTooClose");
    hidden.sl = rule(p3 - p3 / 10, 10_000);
    let ix = env.ix_open_with(&fx, &b2.pubkey(), &b2.pubkey(), 0, c, SOL / 5, 7, Some(hidden));
    env.ok(&[ix], &b2, &[]);
    assert!(env.loan(&loan_pda(&b2.pubkey(), &fx.mint, 0)).protection.sl.armed);
}

#[test]
fn repay_with_collateral_never_paused() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_ALL, 0, false);
    env.ok(&[ix], &g, &[]);
    env.warp(DAY); // stale oracle is irrelevant here
    let c0 = env.loan(&loan).collateral;
    let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, c0 / 2, 1_001);
    env.fails(&[ix_cu(400_000), ix], &b, &[], "ParamOutOfBounds");
    let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, c0 / 2, 300);
    env.ok(&[ix_cu(400_000), ix], &b, &[]);
    let l = env.loan(&loan);
    assert_eq!(l.status, vouch::LoanStatus::Repaid, "half the collateral (~5 SOL) covers 2 SOL");
    // F-1: only what repays the 2 SOL debt is sold, the rest comes back
    let back = env.token_amount_of(&ata(&b.pubkey(), &fx.mint, &fx.mint_owner));
    assert!(back > c0 - c0 / 2 && back < c0, "returned {back} of {c0}");
    check_invariants(&env, &fx, &[loan]);
    // only the borrower may self-repay
    let (b2, loan2) = {
        let admin = env.admin.insecure_clone();
        let ix = env.ix_set_pause(&admin.pubkey(), 0, PAUSE_ALL, true);
        let _ = env.send(&[ix], &admin, &[]);
        env.crank_for(&fx, 35 * 60);
        open_second(&mut env, &fx)
    };
    let s = env.user(1);
    let mut ix = env.ix_rwc(&fx, &b2.pubkey(), &loan2, 1_000, 300);
    ix.accounts[0].pubkey = s.pubkey();
    assert!(env.send(&[ix_cu(400_000), ix], &s, &[]).is_err());
}

fn open_second(env: &mut Env, fx: &Fx) -> (Kp, Pk) {
    open(env, fx)
}

/// InternalReview C-1, step 1: a flag written on a dumped same-tx spot, then 60 s
/// later [dump → start_auction → rebuy → bid]. A healthy loan must not be auctioned.
#[test]
fn c1_dumped_flag_cannot_auction_a_healthy_loan() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (_b, loan) = open(&mut env, &fx); // LTV ≈ 20%
    env.crank_dense(&fx, 130);
    let anyone = env.user(100);
    // Tx1 [sell → flag → buy]
    env.move_price(&fx, 30, 100);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    env.move_price(&fx, 100, 30);
    assert!(env.loan(&loan).breach_since > 0, "the flag recorded a breach on the dumped spot");
    env.crank_dense(&fx, 70);
    env.next_slot();
    // Tx2 [sell → start_auction → buy → bid]
    env.move_price(&fx, 30, 100);
    let ix = env.ix_start_auction(&fx, &loan);
    let r = env.send(&[ix], &anyone, &[]);
    env.move_price(&fx, 100, 30);
    let e = r.expect_err("a healthy loan was auctioned on a dumped spot");
    assert!(e.contains("NotConfirmed"), "{e}");
    assert_ne!(env.loan(&loan).status, vouch::LoanStatus::Auction);
}

/// C-1, step 2: an uncontested ≥ 120 s hold confirms TWAP_2m, but the slow anchor
/// (clamped TWAP30) still says healthy, so the auction cannot start.
#[test]
fn c1_held_dump_cannot_auction_a_healthy_loan() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (_b, loan) = open(&mut env, &fx);
    let anyone = env.user(100);
    env.move_price(&fx, 30, 100);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    env.crank_dense(&fx, 130); // the attacker holds the dump across ≥ 120 s of samples
    env.next_slot();
    let ix = env.ix_start_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "NotConfirmed");
}

/// C-1, price: an expired loan may be auctioned without a price condition, but a
/// same-tx dump cannot set the start price, and bids wait for the next slot.
/// N-4: with a sparse confirmation ring (no TWAP_2m) the start price floors at 90% of
/// the value at TWAP30 (≥ 85% of the pre-dump spot after exit fees); it used to be 50%.
#[test]
fn c1_auction_price_is_anchored_and_no_same_slot_bid() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    env.warp(7 * DAY + GRACE_S + 60);
    env.crank_for(&fx, 40 * 60);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.warp(AUCTION_AFTER_S + 1);
    env.crank_dense(&fx, 20);
    env.next_slot();
    let l = env.loan(&loan);
    let fair = (env.spot_value(&fx, l.collateral) as u128) << 64;
    let fair_per_token = fair / l.collateral as u128;
    let anyone = env.user(100);
    env.move_price(&fx, 30, 100);
    let ix = env.ix_start_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    let start = env.loan(&loan).auction.start_price_q64;
    assert!(start * 100 >= fair_per_token * 85, "start {start} vs fair {fair_per_token}: dump set the price");
    // same slot as the start: no bid
    let ix = env.ix_bid(&fx, &anyone.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    env.fails(&[ix], &anyone, &[], "SameSlot");
    env.move_price(&fx, 100, 30);
}

/// C-1, cusp variant: on an auction older than 600 s, [dump → bid] must not reset
/// the price to the dumped spot (N-4: sparse ring → ≥ 90% of the value at TWAP30).
#[test]
fn c1_cusp_reset_is_anchored() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    env.warp(7 * DAY + GRACE_S + 60);
    env.crank_for(&fx, 40 * 60);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.warp(AUCTION_AFTER_S + 1);
    env.crank_dense(&fx, 20);
    env.next_slot();
    let anyone = env.user(100);
    let ix = env.ix_start_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    let l = env.loan(&loan);
    let fair_per_token = ((env.spot_value(&fx, l.collateral) as u128) << 64) / l.collateral as u128;
    env.warp(AUCTION_TAIL_S + 1);
    env.crank_dense(&fx, 20);
    env.next_slot();
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    env.move_price(&fx, 30, 100);
    let sol0 = env.lamports(&anyone.pubkey());
    let ix = env.ix_bid(&fx, &anyone.pubkey(), &loan, &b.pubkey(), 1_000, 50 * SOL);
    env.ok(&[ix], &anyone, &[]);
    env.move_price(&fx, 100, 30);
    let start = env.loan(&loan).auction.start_price_q64;
    assert!(start * 100 >= fair_per_token * 85, "cusp reset at the dumped spot: {start} vs {fair_per_token}");
    assert!(sol0 > env.lamports(&anyone.pubkey()));
}

/// InternalReview H-1: slot N [dump → flag → rebuy], slot N+1 [dump → liquidate →
/// rebuy]. One raw prior-slot sample written by the attacker must not confirm.
#[test]
fn h1_two_bundle_dump_cannot_confirm_a_healthy_loan() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx); // LTV ≈ 20%
    env.crank_dense(&fx, 30);
    let k = env.keeper.insecure_clone();
    // slot N
    env.move_price(&fx, 30, 100);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.move_price(&fx, 100, 30);
    env.next_slot();
    // slot N+1
    env.move_price(&fx, 30, 100);
    let r = liquidate(&mut env, &fx, &loan, &b.pubkey());
    env.move_price(&fx, 100, 30);
    let e = r.expect_err("a healthy loan was liquidated on two attacker-written samples");
    assert!(e.contains("NotConfirmed"), "{e}");
    assert_eq!(env.loan(&loan).liq_rounds, 0);
}

/// InternalReview H-2 (sale-time cap): a market whose book exceeds the live cap
/// (here: 90% of the pool's LP becomes outstanding after open, so R_locked and f_a
/// shrink, standing in for an LP exit or a price pump) sells at most
/// k·f_a·R_locked/LTV0 of anchor value per 120 s window, on every path.
#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins mainnet sale-window sizes that devnet-gates scales")]
fn h2_sale_time_cap_clamps_liquidations_per_window() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.set_manip_k(&fx, DEFAULT_MANIP_K_BPS);
    env.crank_dense(&fx, 20);
    // default k (0.76) on the 5k-SOL fixture pool: the per-loan cap is 25% of k·f_a·R_locked
    // (≈ 2 SOL; R_real and a fully locked LP bound it from above), so a loan just over it is
    // refused while the borrow limit (30% of a ~3.7× bag) would allow it
    let fc = env.svm.get_account(&AMM_FEE_CONFIG).unwrap().data;
    let f_a = vouch::pump::attack_fee_bps(&fc, BPS).unwrap();
    let per_loan = vouch::risk::manipulation_cap(env.token_amount_of(&fx.quote_vault), f_a, DEFAULT_MANIP_K_BPS).unwrap() / 4;
    let b0 = env.user(10);
    let c_big = env.tokens_for_value(&fx, per_loan * 37 / 10);
    env.fund_tokens(&fx, &b0, c_big);
    let ix = env.ix_open(&fx, &b0.pubkey(), &b0.pubkey(), 0, c_big, per_loan * 103 / 100, 7);
    let e = env.send(&[ix], &b0, &[]).unwrap_err();
    assert!(e.contains("LoanCap"), "{e}");
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 4 * SOL); // LTV ≈ 20% after the 0.8 SOL loan
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 8 * SOL / 10, 7);
    env.ok(&[ix], &b, &[]);
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    // the book drifts over the live cap: 90% of the LP is now outstanding
    let mut lp_mint = env.svm.get_account(&fx.lp_mint).unwrap();
    let pool_lp = u64::from_le_bytes(env.svm.get_account(&fx.pool).unwrap().data[203..211].try_into().unwrap());
    lp_mint.data[36..44].copy_from_slice(&(pool_lp / 10 * 9).to_le_bytes());
    env.set(fx.lp_mint, lp_mint);
    // new borrows in such a market are refused
    let b2 = env.user(10);
    let c2 = env.tokens_for_value(&fx, SOL);
    env.fund_tokens(&fx, &b2, c2);
    let ix = env.ix_open(&fx, &b2.pubkey(), &b2.pubkey(), 0, c2, SOL / 10, 7);
    env.fails(&[ix], &b2, &[], "LpNotLocked");
    // crash into the HARD band
    let anchor_price = env.spot_value(&fx, 1_000_000_000) as f64 / 1e9;
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    let c0 = env.loan(&loan).collateral;
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    let sold = c0 - env.loan(&loan).collateral;
    // limit = 0.76 · f_a(≈7 bps) · 0.1·R / 0.83 ≈ 0.3 SOL of anchor value; HARD alone needs ≈ 2.9
    let sold_anchor = sold as f64 * anchor_price;
    assert!(sold_anchor <= 1.25 * SOL as f64, "sold {sold_anchor} lamports of anchor value");
    assert_ne!(env.loan(&loan).status, vouch::LoanStatus::Repaid, "the cap clamped the HARD sale");
    // the window is used up: the next round waits
    confirm_and_flag(&mut env, &fx, &loan);
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap_err();
    assert!(e.contains("SaleCap"), "{e}");
    // next window
    env.warp(SALE_WINDOW_S);
    confirm_and_flag(&mut env, &fx, &loan);
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    check_invariants(&env, &fx, &[loan]);
}

/// InternalReview-2 N-1: a guardian/attestor lowering k (even to 0) tightens new
/// borrowing only; it cannot freeze liquidations or self-repay (sale window floors at
/// the default k).
#[test]
fn n1_lowered_k_cannot_freeze_sales() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let a = env.attestor.insecure_clone();
    let ix = env.ix_set_manip_k(&fx, &a.pubkey(), 0);
    env.ok(&[ix], &a, &[]);
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    let c0 = env.loan(&loan).collateral;
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    assert!(env.loan(&loan).collateral < c0, "liquidation sold under k = 0");
    check_invariants(&env, &fx, &[loan]);
}

/// k is admin-only upwards (timelocked in Squads), bounded by the hard ceiling;
/// guardian and attestor may only lower it.
#[test]
fn h2_manip_k_roles_and_ceiling() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_manip_k(&fx, &g.pubkey(), 1_000);
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_set_manip_k(&fx, &g.pubkey(), 2_000);
    env.fails(&[ix], &g, &[], "NotTightening");
    let s = env.user(1);
    let ix = env.ix_set_manip_k(&fx, &s.pubkey(), 500);
    env.fails(&[ix], &s, &[], "Unauthorized");
    let admin = env.admin.insecure_clone();
    let ix = env.ix_set_manip_k(&fx, &admin.pubkey(), MAX_MANIP_K_BPS + 1);
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
}

/// InternalReview M-2: [dump → repay_with_collateral(all) → rebuy] must not turn the
/// loan into bad debt paid by lenders. A self-repay may never raise the loan's LTV.
#[test]
fn m2_self_repay_cannot_create_bad_debt() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let c0 = env.loan(&loan).collateral;
    env.move_price(&fx, 10, 100); // borrower dumps the pool
    let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, c0, 1_000);
    let r = env.send(&[ix_cu(400_000), ix], &b, &[]);
    env.move_price(&fx, 100, 10);
    let e = r.expect_err("self-repay into a dumped pool left bad debt");
    assert!(e.contains("SelfRepayRaisesLtv"), "{e}");
    assert_eq!(env.loan(&loan).collateral, c0);
    // at a fair price a full self-repay still works
    let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, c0, 300);
    env.ok(&[ix_cu(400_000), ix], &b, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Repaid);
}

/// F-1 setup: default k (collateral bound ≈ 12 SOL of spot value on the 5k-SOL fixture
/// pool), a victim loan (0.75 SOL against ~4 SOL; with the attacker's 0.1 SOL this fits
/// the hourly growth window) and an attacker with a minimum loan
/// against ~6.5 SOL, which after a −75% crash is worth more than a whole sale window
/// (≈ 6 SOL of anchor value: R_ref = R·√(p_ref/p_mid) halves).
fn f1_market(env: &mut Env) -> (Fx, Kp, Pk, Kp, Pk) {
    let fx = env.setup_market(0);
    env.set_manip_k(&fx, DEFAULT_MANIP_K_BPS);
    env.crank_dense(&fx, 20);
    let v = env.user(10);
    let c = env.tokens_for_value(&fx, 4 * SOL);
    env.fund_tokens(&fx, &v, c);
    let ix = env.ix_open(&fx, &v.pubkey(), &v.pubkey(), 0, c, 75 * SOL / 100, 7);
    env.ok(&[ix], &v, &[]);
    let x = env.user(10);
    let cx = env.tokens_for_value(&fx, 65 * SOL / 10);
    env.fund_tokens(&fx, &x, cx);
    let ix = env.ix_open(&fx, &x.pubkey(), &x.pubkey(), 0, cx, MIN_PRINCIPAL, 7);
    env.ok(&[ix], &x, &[]);
    let att = loan_pda(&x.pubkey(), &fx.mint, 0);
    let victim = loan_pda(&v.pubkey(), &fx.mint, 0);
    (fx, v, victim, x, att)
}

/// Largest value in [0, hi] for which `ok` holds (monotone), to within hi/1000.
fn largest(hi: u64, mut ok: impl FnMut(u64) -> bool) -> u64 {
    let (mut lo, mut hi) = (0u64, hi);
    let step = (hi / 1000).max(1);
    while hi - lo > step {
        let mid = lo + (hi - lo + 1) / 2;
        if ok(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if ok(hi) {
        hi
    } else {
        lo
    }
}

/// F-1 (sale-window freeze, InternalReview-2 #1): in a crash, a borrower with a minimum
/// loan self-repays the largest sale the program accepts. A HARD liquidation of another
/// loan in the same window must still sell. Before the fix the self-repay sold the whole
/// window's room (it was charged to the shared window and not bounded by the debt) and
/// the liquidation failed with SaleCap. Now it sells only what repays the 0.1 SOL debt,
/// is not charged, and the rest of the collateral comes back.
#[test]
fn f1_self_repay_cannot_starve_liquidations() {
    let mut env = Env::new();
    let (fx, v, victim, x, att) = f1_market(&mut env);
    crash_and_flag(&mut env, &fx, &victim, 25, 100);
    let cmax = env.loan(&att).collateral;
    let q = largest(cmax, |q| {
        let ix = env.ix_rwc(&fx, &x.pubkey(), &att, q, 1_000);
        env.simulate(&[ix_cu(400_000), ix], &x, &[])
    });
    assert!(q > 0);
    let ix = env.ix_rwc(&fx, &x.pubkey(), &att, q, 1_000);
    env.ok(&[ix_cu(400_000), ix], &x, &[]);
    assert_eq!(env.loan(&att).status, vouch::LoanStatus::Repaid);
    let back = env.token_amount_of(&ata(&x.pubkey(), &fx.mint, &fx.mint_owner));
    let c0 = env.loan(&victim).collateral;
    liquidate(&mut env, &fx, &victim, &v.pubkey()).expect("HARD starved by a self-repay in the same window");
    assert!(env.loan(&victim).collateral < c0);
    assert!(back * 10 >= cmax * 8, "self-repay sold more than the debt needs: {back} of {cmax} returned");
    check_invariants(&env, &fx, &[victim, att]);
}

/// F-1, protection share: stop-loss rules (dump-triggerable, so still charged) may fill
/// at most half of a sale window; a HARD liquidation in the same window still sells.
#[test]
fn f1_stop_loss_cannot_fill_the_liquidation_share() {
    let mut env = Env::new();
    let (fx, v, victim, x, att) = f1_market(&mut env);
    let o: Vec<u8> = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    let off = 8 + 32 + 64 * 48 + 16;
    let p_now = u128::from_le_bytes(o[off..off + 16].try_into().unwrap());
    env.move_price(&fx, 25, 100);
    env.crank_dense(&fx, 130);
    env.next_slot();
    let k = env.keeper.insecure_clone();
    // the SL at half the pre-crash price stands for a rule armed before the crash; the
    // search over its size writes it into the loan directly, since set_protection now
    // refuses a new rule that is already in the money (H-1)
    let set_sl = |env: &mut Env, bps: u16| {
        use anchor_lang::{AccountDeserialize, AccountSerialize};
        let mut acc = env.svm.get_account(&att).unwrap();
        let mut l = vouch::Loan::try_deserialize(&mut &acc.data[..]).unwrap();
        l.protection.sl = vouch::PriceRule { armed: true, trigger_q64: p_now / 2, sell_bps: bps, persist_s: 60 };
        let mut w: &mut [u8] = &mut acc.data;
        l.try_serialize(&mut w).unwrap();
        env.set(att, acc);
    };
    // the biggest stop-loss the program accepts
    let bps = largest(10_000, |b| {
        if b == 0 {
            return true;
        }
        set_sl(&mut env, b as u16);
        let ix = env.ix_execute_protection(&fx, &k.pubkey(), &att, &x.pubkey(), 2);
        env.simulate(&[ix_cu(400_000), ix], &k, &[])
    });
    assert!(bps > 0 && bps < 10_000, "a whole-collateral SL must not fit: {bps}");
    set_sl(&mut env, bps as u16);
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &att, &x.pubkey(), 2);
    env.ok(&[ix_cu(400_000), ix], &k, &[]);
    confirm_and_flag(&mut env, &fx, &victim);
    let c0 = env.loan(&victim).collateral;
    liquidate(&mut env, &fx, &victim, &v.pubkey()).expect("HARD starved by a stop-loss in the same window");
    assert!(env.loan(&victim).collateral < c0);
    check_invariants(&env, &fx, &[victim, att]);
}

/// F-1, voluntary sales: take-profit fires only at or above the borrower's own trigger,
/// is not charged to the sale window, and sells only what repays the loan. Before the
/// fix a 100% TP sold all the collateral.
#[test]
fn f1_take_profit_sells_only_the_debt() {
    let mut env = Env::new();
    let (fx, _v, _victim, x, att) = f1_market(&mut env);
    let o: Vec<u8> = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    let off = 8 + 32 + 64 * 48 + 16;
    let p_now = u128::from_le_bytes(o[off..off + 16].try_into().unwrap());
    let mut r = vouch::ProtectionArgs::default();
    r.tp = vouch::PriceRule { armed: true, trigger_q64: p_now + p_now / 20, sell_bps: 10_000, persist_s: 60 };
    let ix = env.ix_set_protection(&fx, &x.pubkey(), &att, r);
    env.ok(&[ix], &x, &[]);
    let c0 = env.loan(&att).collateral;
    env.move_price(&fx, 130, 100);
    env.crank_dense(&fx, 130);
    env.next_slot();
    let k = env.keeper.insecure_clone();
    let ix = env.ix_execute_protection(&fx, &k.pubkey(), &att, &x.pubkey(), 1);
    env.ok(&[ix_cu(400_000), ix], &k, &[]);
    assert_eq!(env.loan(&att).status, vouch::LoanStatus::Repaid);
    let back = env.token_amount_of(&ata(&x.pubkey(), &fx.mint, &fx.mint_owner));
    assert!(back * 10 >= c0 * 9, "TP sold more than the debt needs: {back} of {c0} returned");
}

/// F-1, add_collateral: while the market's collateral is over the manipulation bound,
/// a loan far below LTV0 cannot be topped up (before the fix any amount up to 10% of
/// the pool was accepted), but a loan that needs collateral can always be rescued. A
/// launch-terms market (LTV0 = the tier's 83%, LT 90%), so a loan can sit between LTV0 and
/// LT; the book drifts over the live bound after opening: 20% of the pool's LP becomes
/// outstanding, which shrinks R_locked (an LP exit or a pump stands in the same way).
#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins the mainnet manipulation bound that devnet-gates scales")]
fn f1_add_collateral_respects_the_manipulation_bound() {
    let mut env = Env::new();
    let fx = env.setup_market(2);
    env.crank_dense(&fx, 20);
    // the collateral bound at the k ceiling, lamports of spot value (an upper estimate:
    // R_real ≤ the vault)
    let fc = env.svm.get_account(&AMM_FEE_CONFIG).unwrap().data;
    let f_a = vouch::pump::attack_fee_bps(&fc, BPS).unwrap();
    let bound = vouch::risk::sale_window_limit(env.token_amount_of(&fx.quote_vault), f_a, MAX_MANIP_K_BPS, TIER.ltv0_bps).unwrap();
    // victim: ≈ 75% of a 1 SOL bag
    let v = env.user(10);
    let c = env.tokens_for_value(&fx, SOL);
    env.fund_tokens(&fx, &v, c);
    let ix = env.ix_open(&fx, &v.pubkey(), &v.pubkey(), 0, c, 75 * SOL / 100, 7);
    env.ok(&[ix], &v, &[]);
    let victim = loan_pda(&v.pubkey(), &fx.mint, 0);
    // attacker: a minimum loan that fills the market to ≈ 90% of the bound
    let x = env.user(10);
    let cx = env.tokens_for_value(&fx, bound * 9 / 10 - SOL);
    env.fund_tokens(&fx, &x, cx);
    let ix = env.ix_open(&fx, &x.pubkey(), &x.pubkey(), 0, cx, MIN_PRINCIPAL, 7);
    env.ok(&[ix], &x, &[]);
    let att = loan_pda(&x.pubkey(), &fx.mint, 0);
    // 20% of the LP outstanding: the bound shrinks to ≈ 80%, below the book
    let mut lp_mint = env.svm.get_account(&fx.lp_mint).unwrap();
    let pool_lp = u64::from_le_bytes(env.svm.get_account(&fx.pool).unwrap().data[203..211].try_into().unwrap());
    lp_mint.data[36..44].copy_from_slice(&(pool_lp / 5).to_le_bytes());
    env.set(fx.lp_mint, lp_mint);
    let top = env.tokens_for_value(&fx, SOL);
    env.set_token_amount(&ata(&x.pubkey(), &fx.mint, &fx.mint_owner), top);
    let ix = env.ix_add_collateral(&fx, &x.pubkey(), &att, top);
    env.fails(&[ix], &x, &[], "ManipulationCap");
    // a −12% move puts the victim at LTV ≈ 86% (over LTV0, under LT); a small rescue that
    // leaves it ≥ 83% goes through although the book is over the bound
    env.move_price(&fx, 88, 100);
    env.crank_dense(&fx, 30);
    let add = env.tokens_for_value(&fx, SOL / 50);
    env.set_token_amount(&ata(&v.pubkey(), &fx.mint, &fx.mint_owner), add);
    let c0 = env.loan(&victim).collateral;
    let ix = env.ix_add_collateral(&fx, &v.pubkey(), &victim, add);
    env.ok(&[ix], &v, &[]);
    assert_eq!(env.loan(&victim).collateral, c0 + add);
    // the same small top-up on the attacker's loan (far below LTV0) is refused
    env.set_token_amount(&ata(&x.pubkey(), &fx.mint, &fx.mint_owner), add);
    let ix = env.ix_add_collateral(&fx, &x.pubkey(), &att, add);
    env.fails(&[ix], &x, &[], "ManipulationCap");
}

/// F-1, voluntary sales: a self-repay's absolute `min_proceeds` floor stops a sandwich
/// that `max_slippage_bps` (relative to the sandwiched pool) would let through.
#[test]
fn f1_self_repay_min_proceeds_blocks_a_sandwich() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let c0 = env.loan(&loan).collateral;
    let c = c0 / 2;
    // the borrower's off-chain quote at the fair price, less 3%
    let quote = env.spot_value(&fx, c) / 100 * 97;
    // front-run: the pool is dumped 20% before the self-repay lands
    env.move_price(&fx, 80, 100);
    let ix = env.ix_rwc_min(&fx, &b.pubkey(), &loan, c, 1_000, quote);
    let r = env.send(&[ix_cu(400_000), ix], &b, &[]);
    env.move_price(&fx, 100, 80);
    let e = r.expect_err("a sandwiched self-repay sold below the borrower's own quote");
    assert!(e.contains("Slippage"), "{e}");
    assert_eq!(env.loan(&loan).collateral, c0);
    env.next_slot();
    let ix = env.ix_rwc_min(&fx, &b.pubkey(), &loan, c, 1_000, quote);
    env.ok(&[ix_cu(400_000), ix], &b, &[]);
}

/// A same-slot front-run that sells into the pool along its constant product: the quote
/// side scales by num/den and the base side by den/num, so the price moves by (num/den)².
fn front_run(env: &mut Env, fx: &Fx, num: u64, den: u64) {
    env.move_price(fx, num, den);
    let b = env.token_amount_of(&fx.base_vault);
    env.set_token_amount(&fx.base_vault, (b as u128 * den as u128 / num as u128) as u64);
}

/// offchain-review-4 R4-1, the program's oracle anchor: a keeper that passes no floor and
/// is sandwiched in the liquidation's slot sells nothing; the fair sale of the same genuine
/// crash (seen by the oracle in earlier slots) still goes through. Before the fix min_out
/// came from the in-transaction pool, so it fell with the front-run.
#[test]
fn r4_1_sandwiched_liquidation_fails_on_the_oracle_anchor() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 40, 100);
    let c0 = env.loan(&loan).collateral;
    let (base0, quote0) = (env.token_amount_of(&fx.base_vault), env.token_amount_of(&fx.quote_vault));
    let pool0 = env.svm.get_account(&fx.pool).unwrap();
    // the searcher sells first: price −19% inside the liquidation's slot
    front_run(&mut env, &fx, 9, 10);
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect_err("a sandwiched liquidation sold");
    assert!(e.contains("Slippage"), "{e}");
    assert_eq!(env.loan(&loan).collateral, c0);
    // no front-run: the genuine crash sale passes with no keeper floor
    env.set_token_amount(&fx.base_vault, base0);
    env.set_token_amount(&fx.quote_vault, quote0);
    env.set(fx.pool, pool0);
    env.next_slot();
    liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("the genuine crash sale must pass");
    assert!(env.loan(&loan).collateral < c0);
    check_invariants(&env, &fx, &[loan]);
}

/// R4-1, the keeper's `min_px_q64`: its lowest acceptable average fill, set from the pre-send
/// pool, refuses a fill that a small front-run (inside the oracle anchor's slip) has
/// worsened; 0 sells as before. A price rather than a lamport total: after a front-run a
/// HARD sale sizes to the same lamports with more tokens, which a lamport floor would accept.
#[test]
fn r4_1_keeper_price_floor_refuses_a_front_run_inside_the_slip() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 40, 100);
    let k = env.keeper.insecure_clone();
    // the keeper's pre-send quote: the highest average price the untouched pool still meets
    let hi = (env.oracle_last(&fx) * 2) as u64;
    let fair = largest(hi, |px| {
        let ix = env.ix_liquidate_floor(&fx, &k.pubkey(), &loan, &b.pubkey(), px as u128);
        env.simulate(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[])
    });
    assert!(fair > hi / 4 && fair < hi, "fair average price {fair} of {hi}");
    let min_px = fair as u128 / 1000 * 995;
    // price −2%: inside the 3% slip of the oracle anchor, outside the keeper's 0.5%
    front_run(&mut env, &fx, 98_995, 100_000);
    let c0 = env.loan(&loan).collateral;
    let ix = env.ix_liquidate_floor(&fx, &k.pubkey(), &loan, &b.pubkey(), min_px);
    env.fails(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[], "Slippage");
    assert_eq!(env.loan(&loan).collateral, c0);
    // 0: as before the fix, the sale fills inside the slip allowance
    liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("min_px 0 must sell as before");
    assert!(env.loan(&loan).collateral < c0);
    check_invariants(&env, &fx, &[loan]);
}

/// The pool's vaults and account, to put back after an atomic [move, crank, move back].
struct PoolState(u64, u64, solana_account::Account);
fn pool_state(env: &Env, fx: &Fx) -> PoolState {
    PoolState(env.token_amount_of(&fx.base_vault), env.token_amount_of(&fx.quote_vault), env.svm.get_account(&fx.pool).unwrap())
}
fn restore_pool(env: &mut Env, fx: &Fx, s: PoolState) {
    env.set_token_amount(&fx.base_vault, s.0);
    env.set_token_amount(&fx.quote_vault, s.1);
    env.set(fx.pool, s.2);
}

/// One atomic bundle in its own slot ≥ 3 s after the last sample: move the pool along its
/// constant product by (num/den)², crank (writing that price into the oracle), move it back.
fn moved_crank(env: &mut Env, fx: &Fx, num: u64, den: u64) {
    env.warp(3);
    let s = pool_state(env, fx);
    front_run(env, fx, num, den);
    env.crank(fx);
    restore_pool(env, fx, s);
    env.next_slot();
}

/// Internal review 6, R6-M1: `[dump 20%, crank, rebuy]` in slot N leaves one dumped
/// earlier-slot sample. The sale anchor (median of three) ignores it, so a 19% front-run of
/// `liquidate(min_px = 0)` in slot N+1 still fails. With the R4-1 anchor (the prior-slot raw
/// sample) it sold. `honest` adds a fresh honest crank two slots earlier.
fn cross_slot_sandwich_fails(honest: bool) {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 40, 100);
    if honest {
        env.warp(3);
        env.crank(&fx);
        env.next_slot();
    }
    moved_crank(&mut env, &fx, 89_443, 100_000); // price × 0.8
    let c0 = env.loan(&loan).collateral;
    let s = pool_state(&env, &fx);
    front_run(&mut env, &fx, 9, 10);
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect_err("a cross-slot sandwich sold");
    assert!(e.contains("Slippage"), "{e}");
    assert_eq!(env.loan(&loan).collateral, c0);
    // without the front-run the same sale goes through
    restore_pool(&mut env, &fx, s);
    env.next_slot();
    liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("the genuine crash sale must pass");
    assert!(env.loan(&loan).collateral < c0);
    check_invariants(&env, &fx, &[loan]);
}

#[test]
fn r6_m1_dumped_earlier_sample_does_not_open_a_sandwich() {
    cross_slot_sandwich_fails(false);
}

#[test]
fn r6_m1_dumped_earlier_sample_after_an_honest_crank() {
    cross_slot_sandwich_fails(true);
}

/// Internal review 6, R6-L1: `[pump 21%, crank, dump]` before an expiry sale leaves one
/// pumped earlier-slot sample; the median ignores it and `liquidate` sells. With the R4-1
/// anchor the floor stood 21% above the pool and the sale failed with `Slippage`.
#[test]
fn r6_l1_pumped_earlier_sample_does_not_block_a_sale() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let l = env.loan(&loan);
    env.warp(l.term_end + GRACE_S - env.now + 60);
    env.crank_for(&fx, 35 * 60);
    // keeper cadence: an honest crank and the flag in the 15 s before the sale
    env.next_slot();
    env.warp(3);
    env.crank(&fx);
    env.next_slot();
    env.warp(3);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    moved_crank(&mut env, &fx, 11, 10); // price × 1.21
    let c0 = env.loan(&loan).collateral;
    let m = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("a pumped earlier sample blocked the sale");
    assert!(m.logs.iter().any(|l| l.contains("Instruction: Liquidate")));
    assert!(env.loan(&loan).collateral < c0);
    check_invariants(&env, &fx, &[loan]);
}

/// R6-M1 follow-up: two `[dump, crank, rebuy]` bundles placed long before the sale (between
/// 60 s keeper cranks) plus one honest fresh sample would make a dumped median; every sample
/// of the anchor must be ≤ 30 s old (`SALE_ANCHOR_MAX_AGE_S`), so the sale waits
/// (`StaleOracle`) instead. Two more honest cranks give an honest median: the sandwich then
/// fails and the fair sale passes.
#[test]
fn r6_m1_two_old_dumped_samples_do_not_make_the_anchor() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 40, 100);
    moved_crank(&mut env, &fx, 89_443, 100_000);
    moved_crank(&mut env, &fx, 89_443, 100_000);
    env.warp(30);
    env.crank(&fx);
    env.next_slot();
    let c0 = env.loan(&loan).collateral;
    let s = pool_state(&env, &fx);
    front_run(&mut env, &fx, 9, 10);
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect_err("an anchor from two old dumps sold");
    assert!(e.contains("StaleOracle"), "{e}");
    restore_pool(&mut env, &fx, s);
    // the keeper's cadence: two more honest samples ≥ 2 s apart
    for _ in 0..2 {
        env.warp(3);
        env.crank(&fx);
        env.next_slot();
    }
    let s = pool_state(&env, &fx);
    front_run(&mut env, &fx, 9, 10);
    let e = liquidate(&mut env, &fx, &loan, &b.pubkey()).expect_err("a sandwich sold on an honest anchor");
    assert!(e.contains("Slippage"), "{e}");
    assert_eq!(env.loan(&loan).collateral, c0);
    restore_pool(&mut env, &fx, s);
    env.next_slot();
    liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("the genuine crash sale must pass");
    assert!(env.loan(&loan).collateral < c0);
    check_invariants(&env, &fx, &[loan]);
}

/// Internal review 6b, R6b-L1 (documented residual): inside the 30 s window the attacker wins
/// slot order against the keeper — `[keeper crank t, attacker dump-crank t+3, keeper crank
/// (same second: not recorded, ring spacing), attacker dump-crank t+6]` — so two of the three
/// newest samples are dumped and the median is too. A sandwiched `liquidate(min_px = 0)` then
/// sells: the program floor falls back to the live quote less 6%. What stops it is the keeper's
/// `min_px_q64` from its pre-attack quote (refused), and the k cap that makes the two extra
/// round trips cost more than the window yields at the default k (SPEC §3.7, oracle-attack §7).
#[test]
fn r6b_l1_two_bundle_residual_is_stopped_by_the_keeper_price() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    crash_and_flag(&mut env, &fx, &loan, 40, 100);
    let k = env.keeper.insecure_clone();
    // the keeper's pre-send quote at the honest state, less its 3% tolerance
    let hi = (env.oracle_last(&fx) * 2) as u64;
    let fair = largest(hi, |px| {
        let ix = env.ix_liquidate_floor(&fx, &k.pubkey(), &loan, &b.pubkey(), px as u128);
        env.simulate(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[])
    });
    let min_px = fair as u128 / 100 * 97;
    // keeper crank, attacker sample, keeper crank lost to spacing, attacker sample
    env.warp(3);
    env.crank(&fx);
    env.next_slot();
    moved_crank(&mut env, &fx, 89_443, 100_000);
    env.crank(&fx); // same second as the attacker's sample: not recorded
    env.next_slot();
    moved_crank(&mut env, &fx, 89_443, 100_000);
    let c0 = env.loan(&loan).collateral;
    front_run(&mut env, &fx, 9, 10);
    // the keeper's price refuses the sandwiched fill
    let ix = env.ix_liquidate_floor(&fx, &k.pubkey(), &loan, &b.pubkey(), min_px);
    env.fails(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[], "Slippage");
    assert_eq!(env.loan(&loan).collateral, c0);
    // without it the residual sells: the anchor is the dumped median
    liquidate(&mut env, &fx, &loan, &b.pubkey()).expect("the documented two-bundle residual");
    assert!(env.loan(&loan).collateral < c0);
}

fn set_disable_flags(env: &mut Env, flags: u8) {
    let mut g = env.svm.get_account(&AMM_GLOBAL_CONFIG).unwrap();
    g.data[56] = flags;
    env.set(AMM_GLOBAL_CONFIG, g);
}

/// N-3 (InternalReview-2): pump's create-pool/deposit/withdraw/buy flags (bits 0–3)
/// leave its sell working (the real pump binary sells under each of them here), so
/// VOUCH sales go on; only bit 4 (sell disabled) stops them. Before the fix any
/// non-zero flag returned VenueDisabled on every sale path.
#[test]
fn n3_only_the_sell_flag_stops_sales() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    let c = env.loan(&loan).collateral;
    for bit in 0..4u8 {
        set_disable_flags(&mut env, 1 << bit);
        let c0 = env.loan(&loan).collateral;
        let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, c / 100, 1_000);
        env.ok(&[ix_cu(400_000), ix], &b, &[]);
        assert!(env.loan(&loan).collateral < c0, "bit {bit}: nothing sold");
        env.next_slot();
    }
    set_disable_flags(&mut env, 1 << 4);
    let ix = env.ix_rwc(&fx, &b.pubkey(), &loan, c / 100, 1_000);
    env.fails(&[ix_cu(400_000), ix], &b, &[], "VenueDisabled");
    // the keeper path under a non-sell flag
    set_disable_flags(&mut env, 1 << 1);
    crash_and_flag(&mut env, &fx, &loan, 30, 100);
    let c1 = env.loan(&loan).collateral;
    liquidate(&mut env, &fx, &loan, &b.pubkey()).unwrap();
    assert!(env.loan(&loan).collateral < c1);
    check_invariants(&env, &fx, &[loan]);
}

/// F-2 (InternalReview-2): while pump's sell is disabled the auction is the only exit.
/// A breach confirmed on the spot and TWAP_2m starts it without waiting hours for the
/// slow TWAP30. A non-sell flag (bit 0) changes nothing: the C-1 check still refuses
/// the same held dump. Before the fix both refused with NotConfirmed.
#[test]
fn f2_sell_disabled_auction_skips_only_the_slow_anchor() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (_b, loan) = open(&mut env, &fx);
    let anyone = env.user(100);
    env.move_price(&fx, 30, 100);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    env.crank_dense(&fx, 130);
    env.next_slot();
    set_disable_flags(&mut env, 1);
    let ix = env.ix_start_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "NotConfirmed");
    set_disable_flags(&mut env, 1 << 4);
    env.next_slot();
    let ix = env.ix_start_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.loan(&loan).status, vouch::LoanStatus::Auction);
}

/// L-6: the bounded liquidation pause also covers start_auction and bid_auction.
#[test]
fn l6_liquidation_pause_covers_the_auction() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let (b, loan) = open(&mut env, &fx);
    env.warp(7 * DAY + GRACE_S + 60);
    env.crank_for(&fx, 40 * 60);
    let k = env.keeper.insecure_clone();
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.warp(AUCTION_AFTER_S + 1);
    env.crank_dense(&fx, 20);
    env.next_slot();
    let (g, admin) = (env.guardian.insecure_clone(), env.admin.insecure_clone());
    let anyone = env.user(100);
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_LIQUIDATE, 0, false);
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_start_auction(&fx, &loan);
    env.fails(&[ix], &anyone, &[], "Paused");
    let ix = env.ix_set_pause(&admin.pubkey(), 0, PAUSE_LIQUIDATE, true);
    env.ok(&[ix], &admin, &[]);
    let ix = env.ix_start_auction(&fx, &loan);
    env.ok(&[ix], &anyone, &[]);
    env.next_slot();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_LIQUIDATE, 0, false);
    env.ok(&[ix], &g, &[]);
    let ix = ix_create_ata(&anyone.pubkey(), &anyone.pubkey(), &fx.mint, &fx.mint_owner);
    env.ok(&[ix], &anyone, &[]);
    let ix = env.ix_bid(&fx, &anyone.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    env.fails(&[ix], &anyone, &[], "Paused");
    // the pause is bounded: after LIQ_PAUSE_MAX_S the bid goes through
    env.warp(LIQ_PAUSE_MAX_S + 1);
    let ix = env.ix_bid(&fx, &anyone.pubkey(), &loan, &b.pubkey(), u64::MAX, 50 * SOL);
    env.ok(&[ix], &anyone, &[]);
}
