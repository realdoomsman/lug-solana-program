//! Seeded stateful fuzzer: random instruction sequences against the real program and
//! the mainnet pump AMM binary on LiteSVM (harness in `common`).
//!
//! Every successful transaction is replayed off chain with the program's own pure
//! bookkeeping (`Pool::accrue`, `ledger::apply_payment` / `distribute` / `write_off`)
//! from the pre-transaction state, and the replay must match the on-chain pool field
//! for field, with the lamport deltas of vault, insurance, treasury, keeper and
//! borrower matching the replayed flows. A running ledger of lamport flows
//! (deposits, lender withdrawals, income, absorbed losses) must equal the pool's
//! total assets exactly. After every step the fuzzer also checks invariants 1 and 2
//! (the vault holds exactly rent + idle), the seller ATAs, lenders' claims against
//! cash + receivables, market/pool debt totals, debt == 0 ⇔ Repaid/Closed/BadDebt,
//! each loan's principal against its borrow limit at open (the program's own P_orig
//! and an independent LTV0 × spot-exit bound), and share prices (never down unless
//! that transaction recorded bad debt). Rejected transactions are expected; they
//! must leave the pool untouched.
//!
//! Coverage gap: queued senior withdrawals are unreachable here, because the setup LP's
//! ~4,000 SOL stays idle and the market's debt caps keep loans far below it.
//!
//! Knobs: FUZZ_EPISODES (default 8), FUZZ_STEPS (default 300), FUZZ_SEED (replay one
//! episode, hex or decimal), FUZZ_BASE_SEED, FUZZ_THREADS. A failure prints the seed,
//! the replay command and the last ops.
mod common;
use anchor_lang::{
    prelude::Pubkey, solana_program::instruction::Instruction, AccountDeserialize, AnchorDeserialize, Discriminator,
};
use base64::Engine;
use common::*;
use litesvm::types::TransactionMetadata;
use solana_keypair::Keypair;
use solana_signer::Signer;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use vouch::constants::*;
use vouch::events::{BadDebt, DiamondAuctionBid, DiamondOpened, DiamondRecovered, DiamondSliceSold, Liquidated, LoanOpened};
use vouch::ledger::{apply_payment, distribute, write_off, SaleMode};
use vouch::pump::ata;
use vouch::risk::max_principal;
use vouch::state::loan::owed;
use vouch::state::pool::{Pool, JUNIOR, SENIOR};
use vouch::{diamond_fee, diamond_grace_fee, diamond_payoff, diamond_split, floor_proceeds, DiamondLoan, DiamondStatus};
use vouch::{JuniorUnstake, LenderPosition, Loan, LoanStatus, Market, WithdrawRequest};

// ------------------------------------------------------------------ rng
struct Rng(u64);
impl Rng {
    /// SplitMix64
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
    /// inclusive
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi.saturating_sub(lo) + 1)
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn keypair(&mut self) -> Keypair {
        let mut b = [0u8; 32];
        for c in b.chunks_mut(8) {
            c.copy_from_slice(&self.next().to_le_bytes());
        }
        Keypair::new_from_array(b)
    }
}

thread_local! {
    static TRACE: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
}
fn trace(s: String) {
    TRACE.with(|t| {
        let mut t = t.borrow_mut();
        if t.len() == 40 {
            t.pop_front();
        }
        t.push_back(s);
    });
}

fn events<T: AnchorDeserialize + Discriminator>(logs: &[String]) -> Vec<T> {
    logs.iter()
        .filter_map(|l| l.strip_prefix("Program data: "))
        .filter_map(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .filter(|d| d.starts_with(T::DISCRIMINATOR))
        .map(|d| T::deserialize(&mut &d[T::DISCRIMINATOR.len()..]).unwrap())
        .collect()
}

fn error_name(e: &str) -> String {
    for key in ["Error Code: ", "custom program error: "] {
        if let Some(i) = e.find(key) {
            let rest = &e[i + key.len()..];
            let end = rest.find(['.', '\n', ' ']).unwrap_or(rest.len());
            return rest[..end].to_string();
        }
    }
    e.lines().next().unwrap_or("").chars().take(60).collect()
}

// ------------------------------------------------------------------ model
#[derive(Clone, Copy, Debug)]
enum Kind {
    Deposit { tranche: u8, amount: u64 },
    WithdrawSenior { shares: u128 },
    Process { max: u8 },
    CompleteJunior { owner: Pubkey },
    Open { loan: Pubkey },
    WithdrawCollateral { loan: Pubkey },
    Repay { loan: Pubkey, amount: u64 },
    Liquidate { loan: Pubkey, borrower: Pubkey },
    Settle { loan: Pubkey },
    OpenDiamond { loan: Pubkey, term: u16 },
    RepayDiamond { loan: Pubkey, amount: u64 },
    SliceDiamond { loan: Pubkey, borrower: Pubkey },
    BidDiamond { loan: Pubkey, borrower: Pubkey },
    /// settle_diamond past the termination bound: write-off, lot kept for recovery
    SurrenderDiamond { loan: Pubkey },
    /// mark_diamond_default / accrue_diamond_fee: books the earned lender fee share
    DiamondFee { loan: Pubkey, op: &'static str },
    /// pool changes only by accrual; no lamports move through program vaults
    Neutral(&'static str),
}
impl Kind {
    fn name(&self) -> &'static str {
        match self {
            Kind::Deposit { tranche: 0, .. } => "deposit_senior",
            Kind::Deposit { .. } => "deposit_junior",
            Kind::WithdrawSenior { .. } => "withdraw_senior",
            Kind::Process { .. } => "process_withdrawals",
            Kind::CompleteJunior { .. } => "complete_junior",
            Kind::Open { .. } => "open_loan",
            Kind::WithdrawCollateral { .. } => "withdraw_collateral",
            Kind::Repay { .. } => "repay",
            Kind::Liquidate { .. } => "liquidate",
            Kind::Settle { .. } => "settle_bad_debt",
            Kind::OpenDiamond { .. } => "open_diamond",
            Kind::RepayDiamond { .. } => "repay_diamond",
            Kind::SliceDiamond { .. } => "sell_diamond_slice",
            Kind::BidDiamond { .. } => "bid_diamond_auction",
            Kind::SurrenderDiamond { .. } => "surrender_diamond",
            Kind::DiamondFee { op, .. } => op,
            Kind::Neutral(n) => n,
        }
    }
}

struct Snap {
    pool: Pool,
    pool_raw: Vec<u8>,
    vault: u64,
    ins: u64,
    tre: u64,
    keeper: u64,
    market: Market,
    loans: Vec<(Pubkey, Loan)>,
    dloans: Vec<(Pubkey, DiamondLoan)>,
    borrowers: Vec<(Pubkey, u64)>,
    reqs: Vec<(u64, Pubkey, u128)>,
    unstake: Option<JuniorUnstake>,
    /// pump pool: base vault, quote vault, virtual quote reserves
    pump: (u64, u64, i128),
    /// DiamondBook.unearned: fee cash in the vault outside idle
    unearned: u64,
}

#[derive(Default, Debug)]
struct Ledger {
    initial: i128,
    deposits: i128,
    withdrawals: i128,
    income: i128,
    losses: i128,
}
impl Ledger {
    fn assets(&self) -> i128 {
        self.initial + self.deposits + self.income - self.withdrawals - self.losses
    }
}

struct Bor {
    kp: Keypair,
    next_id: u64,
    loan: Option<Pubkey>,
    /// a borrower holds one loan per market across both products (shared LoanLock)
    dloan: Option<Pubkey>,
}

struct Fz {
    env: Env,
    fx: Fx,
    rng: Rng,
    seed: u64,
    dloans: Vec<Pubkey>,
    bidder: Keypair,
    step: usize,
    lenders: Vec<Keypair>,
    bors: Vec<Bor>,
    loans: Vec<Pubkey>,
    rent: u64,
    vault_gap: i128,
    ledger: Ledger,
    reanchors: i128,
    accruals: i128,
    penalty_bps: u64,
    max_loan: u64,
    origination_bps: u64,
    ltv0: u64,
    price: f64,
    stats: BTreeMap<&'static str, (u32, u32)>,
    errors: BTreeMap<String, u32>,
    gap_seen: (i128, i128),
    bad_debt_txs: u32,
    /// recovery sales of surrendered lots (counted under sell_diamond_slice in `stats`)
    recoveries: u32,
}

fn price_ge(a1: u128, s1: u128, a0: u128, s0: u128) -> bool {
    a1.checked_mul(s0).unwrap() >= a0.checked_mul(s1).unwrap()
}

impl Fz {
    fn new(seed: u64) -> Self {
        let mut env = Env::new();
        let fx = env.setup_market(0);
        env.enable_diamond(&fx);
        let mut rng = Rng(seed);
        let lenders: Vec<Keypair> = (0..3).map(|_| rng.keypair()).collect();
        for l in &lenders {
            env.svm.airdrop(&l.pubkey(), 20_000 * SOL).unwrap();
        }
        let bors: Vec<Bor> = (0..5)
            .map(|_| {
                let kp = rng.keypair();
                env.svm.airdrop(&kp.pubkey(), 100 * SOL).unwrap();
                Bor { kp, next_id: 0, loan: None, dloan: None }
            })
            .collect();
        let rent = env.svm.minimum_balance_for_rent_exemption(0);
        let p = env.pool();
        let vault_gap = env.lamports(&vault_pda()) as i128 - rent as i128 - p.idle_lamports as i128;
        let cfg: vouch::Config = env.account(&config_pda());
        let bidder = rng.keypair();
        env.svm.airdrop(&bidder.pubkey(), 1_000 * SOL).unwrap();
        env.fund_tokens(&fx, &bidder, 0);
        let ltv0 = env.market(&fx).ltv0_bps as u64;
        Fz {
            env,
            fx,
            rng,
            seed,
            dloans: vec![],
            bidder,
            step: 0,
            lenders,
            bors,
            loans: vec![],
            rent,
            vault_gap,
            ledger: Ledger { initial: p.total_assets() as i128, ..Default::default() },
            reanchors: 0,
            accruals: 0,
            penalty_bps: cfg.penalty_bps as u64,
            max_loan: cfg.max_loan,
            origination_bps: cfg.origination_bps as u64,
            ltv0,
            price: 1.0,
            stats: BTreeMap::new(),
            errors: BTreeMap::new(),
            gap_seen: (0, 0),
            bad_debt_txs: 0,
            recoveries: 0,
        }
    }

    fn ctx(&self) -> String {
        format!("seed={:#x} step={} t={}", self.seed, self.step, self.env.now)
    }

    fn loan_opt(&self, k: &Pubkey) -> Option<Loan> {
        let a = self.env.svm.get_account(k)?;
        if a.lamports == 0 {
            return None;
        }
        Loan::try_deserialize(&mut &a.data[..]).ok()
    }
    fn acct<T: AccountDeserialize>(&self, k: &Pubkey) -> Option<T> {
        let a = self.env.svm.get_account(k)?;
        if a.lamports == 0 {
            return None;
        }
        T::try_deserialize(&mut &a.data[..]).ok()
    }

    fn pump_state(&self) -> (u64, u64, i128) {
        let p = self.env.svm.get_account(&self.fx.pool).unwrap();
        let vqr = i128::from_le_bytes(p.data[245..261].try_into().unwrap());
        (self.env.token_amount_of(&self.fx.base_vault), self.env.token_amount_of(&self.fx.quote_vault), vqr)
    }

    /// Independent upper bound on any borrow limit for `c` tokens: LTV0 × the gross
    /// constant-product exit of `c` alone, before fees (P_orig ≤ p_exit ≤ that).
    fn spot_limit(&self, pump: (u64, u64, i128), c: u64) -> u64 {
        let qe = (pump.1 as i128 + pump.2) as u128;
        let gross = qe * c as u128 / (pump.0 as u128 + c as u128);
        (gross * self.ltv0 as u128 / BPS as u128) as u64
    }

    fn snap(&self, kind: &Kind) -> Snap {
        let pool = self.env.pool();
        let reqs = (pool.queue.head_seq..pool.queue.tail_seq.min(pool.queue.head_seq + 6))
            .filter_map(|s| self.acct::<WithdrawRequest>(&wreq_pda(s)).map(|r| (s, r.owner, r.shares)))
            .collect();
        let unstake = match kind {
            Kind::CompleteJunior { owner } => self.acct(&junstake_pda(owner)),
            _ => None,
        };
        Snap {
            pool_raw: self.env.svm.get_account(&pool_pda()).unwrap().data,
            pool,
            vault: self.env.lamports(&vault_pda()),
            ins: self.env.lamports(&insurance_pda()),
            tre: self.env.lamports(&treasury_pda()),
            keeper: self.env.lamports(&self.env.keeper.pubkey()),
            market: self.env.market(&self.fx),
            loans: self.loans.iter().filter_map(|k| self.loan_opt(k).map(|l| (*k, l))).collect(),
            dloans: self.dloans.iter().filter_map(|k| self.acct::<DiamondLoan>(k).map(|l| (*k, l))).collect(),
            borrowers: self.bors.iter().map(|b| (b.kp.pubkey(), self.env.lamports(&b.kp.pubkey()))).collect(),
            reqs,
            unstake,
            pump: self.pump_state(),
            unearned: self.acct::<vouch::DiamondBook>(&diamond_book_pda()).map(|b| b.unearned).unwrap_or(0),
        }
    }

    fn stat(&mut self, kind: &Kind, ok: bool, err: &str) {
        let e = self.stats.entry(kind.name()).or_default();
        if ok {
            e.0 += 1;
        } else {
            e.1 += 1;
            *self.errors.entry(format!("{}: {}", kind.name(), error_name(err))).or_default() += 1;
        }
    }

    /// Send, then check the transaction against the off-chain replay and the invariants.
    fn tx(&mut self, kind: Kind, ixs: &[Instruction], payer: &Keypair, extra: &[&Keypair]) -> Option<TransactionMetadata> {
        let pre = self.snap(&kind);
        match self.env.send(ixs, payer, extra) {
            Err(e) => {
                self.stat(&kind, false, &e);
                let name = error_name(&e);
                trace(format!("  {} rejected: {name}", kind.name()));
                let ctx = self.ctx();
                assert_eq!(self.env.svm.get_account(&pool_pda()).unwrap().data, pre.pool_raw, "[{ctx}] rejected {kind:?} changed the pool");
                assert_eq!(self.env.lamports(&vault_pda()), pre.vault, "[{ctx}] rejected {kind:?} moved vault lamports");
                // a rejection is fine, unless it is the program's own invariant guard, an
                // overflow or a panic (the only expected `Invariant` is a deposit into a
                // tranche whose assets were wiped while shares remain)
                let wiped = |t: u8| pre.pool.tranches[t as usize].assets == 0 && pre.pool.tranches[t as usize].shares > 0;
                let expected_guard = matches!(kind, Kind::Deposit { tranche, .. } if wiped(tranche));
                assert!(
                    (name != "Invariant" || expected_guard) && name != "MathOverflow" && !e.contains("panicked"),
                    "[{ctx}] {kind:?} tripped an internal guard ({name}):\n{e}"
                );
                None
            }
            Ok(meta) => {
                self.stat(&kind, true, "");
                trace(format!("  {} ok", kind.name()));
                self.check_tx(kind, &pre, &meta);
                self.check_global();
                Some(meta)
            }
        }
    }

    fn check_tx(&mut self, kind: Kind, pre: &Snap, meta: &TransactionMetadata) {
        let ctx = format!("{} {:?}", self.ctx(), kind);
        let post = self.snap(&kind);
        let now = self.env.now;
        let pre_loan = |k: &Pubkey| pre.loans.iter().find(|(x, _)| x == k).map(|(_, l)| l.clone()).expect("loan in snapshot");
        let d = |a: u64, b: u64| a as i128 - b as i128;
        let (d_vault, d_ins, d_tre) = (d(post.vault, pre.vault), d(post.ins, pre.ins), d(post.tre, pre.tre));

        // replay: every handler that touches the pool accrues first
        let mut host = pre.pool.clone();
        if post.pool.last_accrual_ts != pre.pool.last_accrual_ts {
            if host.acc_a > 0 {
                self.accruals += 1;
            }
            host.accrue(now).unwrap();
        }
        let assets0 = pre.pool.total_assets() as i128;
        let (mut flow_in, mut flow_out, mut loss) = (0i128, 0i128, 0i128);
        let (mut e_vault, mut e_ins, mut e_tre) = (0i128, 0i128, 0i128);
        let mut exact = true;

        match kind {
            Kind::Deposit { tranche, amount } => {
                let t = tranche as usize;
                let s = host.shares_for_deposit(t, amount).unwrap();
                host.mint_shares(t, amount, s).unwrap();
                assert!(host.shares_value(t, s).unwrap() <= amount, "[{ctx}] deposit is worth more than paid");
                flow_in = amount as i128;
                e_vault = flow_in;
            }
            Kind::WithdrawSenior { shares } => {
                let v = host.shares_value(SENIOR, shares).unwrap();
                if host.queue.head_seq == host.queue.tail_seq && v <= host.free_liquidity().unwrap() {
                    host.burn_shares(SENIOR, v, shares).unwrap();
                    flow_out = v as i128;
                    e_vault = -flow_out;
                } else {
                    host.queue.tail_seq += 1;
                    host.queue.queued_shares += shares;
                }
            }
            Kind::Process { max } => {
                let mut paid = 0u8;
                for &(seq, _, sh) in &pre.reqs {
                    if paid >= max || host.queue.head_seq == host.queue.tail_seq {
                        break;
                    }
                    let v = host.shares_value(SENIOR, sh).unwrap();
                    if v > host.idle_lamports {
                        break;
                    }
                    host.burn_shares(SENIOR, v, sh).unwrap();
                    host.queue.queued_shares = host.queue.queued_shares.saturating_sub(sh);
                    host.queue.head_seq += 1;
                    paid += 1;
                    flow_out += v as i128;
                    assert!(self.acct::<WithdrawRequest>(&wreq_pda(seq)).is_none(), "[{ctx}] paid request not closed");
                }
                e_vault = -flow_out;
            }
            Kind::CompleteJunior { .. } => {
                let u = pre.unstake.clone().expect("unstake existed");
                if u.epoch == host.junior_epoch {
                    let payout = host.shares_value(JUNIOR, u.shares).unwrap().min(u.value_at_request);
                    host.burn_shares(JUNIOR, payout, u.shares).unwrap();
                    flow_out = payout as i128;
                    e_vault = -flow_out;
                }
            }
            Kind::Open { loan } => {
                let l = self.env.loan(&loan);
                let ev = events::<LoanOpened>(&meta.logs);
                assert_eq!(ev.len(), 1, "[{ctx}] LoanOpened");
                let ev = &ev[0];
                assert_eq!((ev.principal, ev.collateral_tokens), (l.principal, l.collateral), "[{ctx}]");
                assert_eq!(self.env.token_amount_of(&l.vault), l.collateral, "[{ctx}] vault holds the escrow");
                // borrow limit at open, from the program's own P_orig and independently from spot
                let limit = max_principal(self.ltv0, l.collateral, ev.p_orig_q64).unwrap();
                let spot = self.spot_limit(pre.pump, l.collateral);
                assert!(l.principal <= limit, "[{ctx}] principal {} > limit {limit} at open", l.principal);
                assert!(limit <= spot && l.principal <= spot, "[{ctx}] limit {limit} above LTV0 × spot exit {spot}");
                assert!(l.principal <= self.max_loan && l.principal >= MIN_PRINCIPAL, "[{ctx}] loan size caps");
                host.idle_lamports -= l.principal;
                host.add_loan(l.principal, l.rate_bps, now).unwrap();
                e_vault = -(l.principal as i128);
                assert_eq!(d_ins + d_tre, ev.origination_fee as i128, "[{ctx}] origination fee routed");
                assert_eq!(ev.origination_fee, vouch::math::bps_ceil(l.principal, self.origination_bps).unwrap(), "[{ctx}] origination fee");
                (e_ins, e_tre) = (d_ins, d_tre);
            }
            Kind::WithdrawCollateral { loan } => {
                let l = self.env.loan(&loan);
                let debt = owed(l.principal, l.rate_bps, l.t0, l.term_end, now).unwrap().debt();
                let spot = self.spot_limit(pre.pump, l.collateral);
                assert!(debt <= spot, "[{ctx}] debt {debt} above LTV0 × spot exit {spot} after withdrawing collateral");
            }
            Kind::Repay { loan, amount } => {
                let (mut m, mut l) = (pre.market.clone(), pre_loan(&loan));
                let out = apply_payment(&mut host, &mut m, &mut l, amount, now).unwrap();
                let after = self.env.loan(&loan);
                assert_eq!((after.principal, after.status, after.t0), (l.principal, l.status, l.t0), "[{ctx}] loan after repay");
                assert!(out.paid <= out.old_debt, "[{ctx}] overpaid");
                e_vault = (out.paid - out.to_insurance - out.to_treasury) as i128;
                (e_ins, e_tre) = (out.to_insurance as i128, out.to_treasury as i128);
                self.reanchors += 1;
            }
            Kind::Liquidate { loan, borrower } => {
                let ev = events::<Liquidated>(&meta.logs);
                assert_eq!(ev.len(), 1, "[{ctx}] Liquidated");
                let e = &ev[0];
                assert!(pre.pump.1 - post.pump.1 >= e.proceeds, "[{ctx}] proceeds not paid by the pump pool");
                assert_eq!(pre.pump.0 + e.tokens_sold, post.pump.0, "[{ctx}] sold tokens reached the pump pool");
                if post.pool.bad_debt_total == pre.pool.bad_debt_total {
                    let (mut m, mut l) = (pre.market.clone(), pre_loan(&loan));
                    let dist = distribute(&mut host, &mut m, &mut l, e.proceeds, now, SaleMode::Liquidation { pi_bps: self.penalty_bps }).unwrap();
                    assert_eq!(
                        (dist.penalty, dist.keeper_fee, dist.insurance_fee, dist.lender_fee, dist.surplus, dist.payment.paid),
                        (e.penalty, e.keeper_fee, e.insurance_fee, e.lender_fee, e.surplus_lamports, e.debt_repaid),
                        "[{ctx}] distribution"
                    );
                    let after = self.env.loan(&loan);
                    assert_eq!(after.principal, l.principal, "[{ctx}] principal after sale");
                    e_vault = e.proceeds as i128 - (dist.keeper_fee + dist.insurance_out() + dist.treasury_out() + dist.surplus) as i128;
                    (e_ins, e_tre) = (dist.insurance_out() as i128, dist.treasury_out() as i128);
                    assert_eq!(d(post.keeper, pre.keeper), dist.keeper_fee as i128 - meta.fee as i128, "[{ctx}] keeper fee");
                    let b = |s: &Snap| s.borrowers.iter().find(|(k, _)| *k == borrower).unwrap().1;
                    assert_eq!(d(b(&post), b(pre)), dist.surplus as i128, "[{ctx}] surplus to borrower");
                } else {
                    // a write-off inside the sale: the pool is taken as booked, the step
                    // may lower share prices, and lamports must still balance
                    exact = false;
                    e_vault = d_vault;
                    (e_ins, e_tre) = (d_ins, d_tre);
                }
                self.reanchors += 1;
            }
            Kind::Settle { loan } => {
                let (mut m, mut l) = (pre.market.clone(), pre_loan(&loan));
                let lossv = write_off(&mut host, &mut m, &mut l, now).unwrap();
                let from_ins = lossv.min(pre.ins.saturating_sub(self.rent));
                let (fj, fs) = host.absorb_loss(lossv - from_ins).unwrap();
                host.idle_lamports += from_ins;
                host.bad_debt_total += lossv as u128;
                let ev = events::<BadDebt>(&meta.logs);
                assert_eq!(ev.len(), 1, "[{ctx}] BadDebt");
                let ev = &ev[0];
                assert_eq!((ev.amount, ev.from_insurance, ev.from_junior, ev.from_senior, ev.from_backing), (lossv, from_ins, fj, fs, 0), "[{ctx}] waterfall");
                assert_eq!(self.env.loan(&loan).status, LoanStatus::BadDebt, "[{ctx}]");
                loss = (fj + fs) as i128;
                e_vault = from_ins as i128;
                e_ins = -(from_ins as i128);
                self.reanchors += 1;
            }
            Kind::OpenDiamond { loan, term } => {
                let l = self.env.dloan(&loan);
                let ev = events::<DiamondOpened>(&meta.logs);
                assert_eq!(ev.len(), 1, "[{ctx}] DiamondOpened");
                let ev = &ev[0];
                assert_eq!((ev.principal, ev.collateral_tokens, ev.fee), (l.principal, l.collateral, l.fee_paid), "[{ctx}]");
                assert_eq!(self.env.token_amount_of(&l.vault), l.collateral, "[{ctx}] vault holds the escrow");
                // 25% of the program's P_orig, and independently ≤ 25% of the gross spot exit
                let limit = max_principal(DIAMOND_MAX_LTV_BPS as u64, l.collateral, ev.p_orig_q64).unwrap();
                let spot = self.spot_limit(pre.pump, l.collateral) * DIAMOND_MAX_LTV_BPS as u64 / self.ltv0;
                assert!(l.principal <= limit && limit <= spot + 1, "[{ctx}] principal {} limit {limit} spot {spot}", l.principal);
                assert!(l.principal <= self.max_loan && l.principal >= MIN_PRINCIPAL, "[{ctx}] loan size caps");
                let fee = diamond_fee(l.principal, DIAMOND_FEE_FLOOR_BPS, DIAMOND_FEE_MIN_LAMPORTS, term).unwrap();
                assert_eq!(ev.fee, fee, "[{ctx}] upfront fee");
                let (fl, fi, ft) = host.split_interest(fee).unwrap();
                assert_eq!((ev.fee_lenders, ev.fee_insurance, ev.fee_treasury), (fl, fi, ft), "[{ctx}] fee split");
                assert!(fl as u128 * BPS as u128 >= fee as u128 * LENDER_SHARE_MIN_BPS as u128 - BPS as u128, "[{ctx}] ≥ 85% to lenders");
                host.idle_lamports -= l.principal;
                assert_eq!(post.unearned - pre.unearned, fl, "[{ctx}] lender share held unearned");
                assert_eq!((l.fee_lender, l.fee_lender_booked), (fl, 0), "[{ctx}]");
                host.add_loan(l.principal, 0, now).unwrap();
                e_vault = -((l.principal - fl) as i128);
                (e_ins, e_tre) = (fi as i128, ft as i128);
            }
            Kind::RepayDiamond { loan, amount } => {
                let l = pre.dloans.iter().find(|(k, _)| *k == loan).map(|(_, l)| l.clone()).expect("dloan in snapshot");
                // grace fee first: accrued plus what accrues until now (capped at the grace)
                let from = l.grace_ts.max(l.term_end);
                let to = now.min(l.term_end + DIAMOND_GRACE_S);
                let due = l.grace_fee_due + diamond_grace_fee(l.principal, l.fee_bps_7d, to - from).unwrap();
                let grace = amount.min(due);
                let pi = if l.in_default() { l.penalty_bps as u64 } else { 0 };
                let pay = (amount - grace).min(diamond_payoff(l.principal, pi).unwrap());
                let s = diamond_split(pay, l.principal, pi, false).unwrap();
                let (gl, gi, gt) = host.split_interest(grace).unwrap();
                host.remove_loan(s.debt_repaid, 0, 0).unwrap();
                host.idle_lamports += s.debt_repaid;
                // the program books the grace fee's lender share first, then the penalty's
                host.book_lender_income(gl).unwrap();
                host.book_lender_income(s.lender_fee).unwrap();
                host.idle_lamports += s.lender_fee + gl;
                let after = self.env.dloan(&loan);
                assert_eq!(after.principal, l.principal - s.debt_repaid, "[{ctx}] principal after repay");
                assert_eq!(after.collateral, l.collateral, "[{ctx}] repay releases no collateral");
                assert_eq!(after.grace_fee_paid, l.grace_fee_paid + grace, "[{ctx}] grace fee paid first");
                // then the fee's lender share earned so far (all of it once repaid)
                let mut le = l.clone();
                le.status = after.status;
                let earned = le.fee_earned(now).unwrap() - l.fee_lender_booked;
                host.book_lender_income(earned).unwrap();
                host.idle_lamports += earned;
                assert_eq!(after.fee_lender_booked, l.fee_lender_booked + earned, "[{ctx}] fee booked");
                e_vault = (s.debt_repaid + s.lender_fee + gl) as i128;
                e_ins = (s.insurance_fee + gi) as i128;
                e_tre = gt as i128;
            }
            Kind::SliceDiamond { loan, borrower } | Kind::BidDiamond { loan, borrower } => {
                let l = pre.dloans.iter().find(|(k, _)| *k == loan).map(|(_, l)| l.clone()).expect("dloan in snapshot");
                let is_slice = matches!(kind, Kind::SliceDiamond { .. });
                if l.status == DiamondStatus::Surrendered {
                    // recovery sale: junior (same epoch) first, then insurance
                    let ev = events::<DiamondRecovered>(&meta.logs);
                    assert_eq!(ev.len(), 1, "[{ctx}] DiamondRecovered");
                    let e = &ev[0];
                    assert!(e.proceeds >= floor_proceeds(e.tokens_sold, l.recovery_floor_q64).unwrap(), "[{ctx}] recovery below the floor");
                    let junior_live = pre.pool.tranches[JUNIOR].shares > 0 && pre.pool.junior_epoch == l.surrender_epoch;
                    let junior = if junior_live { e.proceeds.min(l.recover_junior) } else { 0 };
                    assert_eq!((e.to_junior, e.to_insurance), (junior, e.proceeds - junior), "[{ctx}] recovery order");
                    host.tranches[JUNIOR].assets += junior as u128;
                    host.idle_lamports += junior;
                    e_vault = junior as i128;
                    e_ins = (e.proceeds - junior) as i128;
                    self.recoveries += 1;
                } else {
                let floor = l.floor_q64().unwrap();
                let (proceeds, keeper_fee, ev_split, ev_grace) = if is_slice {
                    let ev = events::<DiamondSliceSold>(&meta.logs);
                    assert_eq!(ev.len(), 1, "[{ctx}] DiamondSliceSold");
                    let e = &ev[0];
                    assert_eq!(pre.pump.0 + e.tokens_sold, post.pump.0, "[{ctx}] sold tokens reached the pump pool");
                    assert!(pre.pump.1 - post.pump.1 >= e.proceeds, "[{ctx}] proceeds not paid by the pump pool");
                    assert!(e.proceeds >= floor_proceeds(e.tokens_sold, floor).unwrap(), "[{ctx}] slice below the floor");
                    (e.proceeds, e.keeper_fee, Some((e.penalty, e.insurance_fee, e.lender_fee, e.surplus_lamports, e.debt_repaid)), e.grace_fee)
                } else {
                    let ev = events::<DiamondAuctionBid>(&meta.logs);
                    assert_eq!(ev.len(), 1, "[{ctx}] DiamondAuctionBid");
                    assert!(ev[0].lamports >= floor_proceeds(ev[0].tokens, floor).unwrap(), "[{ctx}] fill below the floor");
                    (ev[0].lamports, 0, None, ev[0].grace_fee)
                };
                if post.pool.bad_debt_total == pre.pool.bad_debt_total {
                    let mut s = diamond_split(proceeds, l.principal, l.penalty_bps as u64, is_slice).unwrap();
                    // R7-I2: the grace fee due (accrued to now) comes out of the surplus, split
                    // like interest; its lender share is booked before the penalty's
                    let mut lg = l.clone();
                    lg.accrue_grace(now).unwrap();
                    let grace = s.surplus.min(lg.grace_fee_due);
                    s.surplus -= grace;
                    assert_eq!(ev_grace, grace, "[{ctx}] grace fee from the surplus");
                    let (gl, gi, gt) = host.split_interest(grace).unwrap();
                    if let Some(es) = ev_split {
                        assert_eq!((s.penalty, s.insurance_fee, s.lender_fee, s.surplus, s.debt_repaid), es, "[{ctx}] slice split");
                        assert_eq!(s.keeper_fee, keeper_fee, "[{ctx}] keeper fee");
                        assert_eq!(d(post.keeper, pre.keeper), s.keeper_fee as i128 - meta.fee as i128, "[{ctx}] keeper paid");
                    }
                    host.book_lender_income(gl).unwrap();
                    host.idle_lamports += gl;
                    host.remove_loan(s.debt_repaid, 0, 0).unwrap();
                    host.idle_lamports += s.debt_repaid;
                    if s.lender_fee > 0 {
                        host.book_lender_income(s.lender_fee).unwrap();
                        host.idle_lamports += s.lender_fee;
                    }
                    let after = self.env.dloan(&loan);
                    assert_eq!(after.principal, l.principal - s.debt_repaid, "[{ctx}] principal after sale");
                    assert_eq!(after.grace_fee_paid, l.grace_fee_paid + grace, "[{ctx}] grace fee paid");
                    e_vault = proceeds as i128 - (s.keeper_fee + s.insurance_fee + gi + gt + s.surplus) as i128;
                    e_ins = (s.insurance_fee + gi) as i128;
                    e_tre = gt as i128;
                    let b = |x: &Snap| x.borrowers.iter().find(|(k, _)| *k == borrower).unwrap().1;
                    assert_eq!(d(b(&post), b(pre)), s.surplus as i128, "[{ctx}] surplus to borrower");
                } else {
                    // the shortfall was written off in the same transaction (§6.10)
                    exact = false;
                    e_vault = d_vault;
                    (e_ins, e_tre) = (d_ins, d_tre);
                    assert_eq!(self.env.dloan(&loan).status, DiamondStatus::BadDebt, "[{ctx}]");
                }
                }
            }
            Kind::SurrenderDiamond { loan } => {
                // the write-off runs the §6.10 waterfall; the lot stays for recovery
                exact = false;
                e_vault = d_vault;
                (e_ins, e_tre) = (d_ins, d_tre);
                let l = pre.dloans.iter().find(|(k, _)| *k == loan).map(|(_, l)| l.clone()).expect("dloan in snapshot");
                let after = self.env.dloan(&loan);
                assert_eq!((after.status, after.principal, after.collateral), (DiamondStatus::Surrendered, 0, l.collateral), "[{ctx}] surrendered");
                assert_eq!(after.recovery_floor_q64, l.floor_q64().unwrap(), "[{ctx}] frozen floor");
                assert_eq!((post.pool.bad_debt_total - pre.pool.bad_debt_total) as u64, l.principal, "[{ctx}] written off");
            }
            Kind::DiamondFee { loan, .. } => {
                let l = pre.dloans.iter().find(|(k, _)| *k == loan).map(|(_, l)| l.clone()).expect("dloan in snapshot");
                let after = self.env.dloan(&loan);
                let mut le = l.clone();
                le.status = after.status;
                let earned = le.fee_earned(now).unwrap() - l.fee_lender_booked;
                if after.status == DiamondStatus::Defaulted {
                    assert_eq!(l.fee_lender_booked + earned, l.fee_lender, "[{ctx}] the whole fee is earned at default");
                }
                host.book_lender_income(earned).unwrap();
                host.idle_lamports += earned;
                assert_eq!(after.fee_lender_booked, l.fee_lender_booked + earned, "[{ctx}] fee booked");
                assert_eq!(pre.unearned - post.unearned, earned, "[{ctx}] unearned falls by what is booked");
            }
            Kind::Neutral(_) => {}
        }

        if exact {
            let (h, p) = (&host, &post.pool);
            assert_eq!(
                (h.tranches[0].assets, h.tranches[0].shares, h.tranches[1].assets, h.tranches[1].shares),
                (p.tranches[0].assets, p.tranches[0].shares, p.tranches[1].assets, p.tranches[1].shares),
                "[{ctx}] tranches differ from replay"
            );
            assert_eq!(
                (h.idle_lamports, h.total_principal, h.acc_a, h.acc_b, h.accrual_carry, h.last_accrual_ts),
                (p.idle_lamports, p.total_principal, p.acc_a, p.acc_b, p.accrual_carry, p.last_accrual_ts),
                "[{ctx}] pool book differs from replay"
            );
            assert_eq!(
                (h.queue.head_seq, h.queue.tail_seq, h.queue.queued_shares, h.bad_debt_total, h.junior_epoch, h.interest_earned_total),
                (p.queue.head_seq, p.queue.tail_seq, p.queue.queued_shares, p.bad_debt_total, p.junior_epoch, p.interest_earned_total),
                "[{ctx}] pool queue/totals differ from replay"
            );
            assert_eq!((d_vault, d_ins, d_tre), (e_vault, e_ins, e_tre), "[{ctx}] lamport flows (vault, insurance, treasury)");
        }

        // running ledger of lamport flows: assets = initial + deposits + income − withdrawals − losses.
        // Income and losses come from the off-chain replay (only the inline-write-off
        // fallback takes the chain's booking), so the ledger is not derived from the result.
        let assets1 = post.pool.total_assets() as i128;
        let booked = if exact { host.total_assets() as i128 } else { assets1 };
        self.ledger.deposits += flow_in;
        self.ledger.withdrawals += flow_out;
        self.ledger.losses += loss;
        let income = booked - assets0 - flow_in + flow_out + loss;
        self.ledger.income += income;
        assert!(income >= 0 || post.pool.bad_debt_total > pre.pool.bad_debt_total, "[{ctx}] lenders lost {} without recorded bad debt", -income);
        assert_eq!(assets1, self.ledger.assets(), "[{ctx}] pool assets vs ledger {:?}", self.ledger);
        assert_eq!(post.pool.idle_lamports as i128 - pre.pool.idle_lamports as i128, d_vault - d(post.unearned, pre.unearned), "[{ctx}] idle tracks the vault");

        // share price per tranche never falls unless this transaction recorded bad debt
        if post.pool.bad_debt_total == pre.pool.bad_debt_total {
            for t in [SENIOR, JUNIOR] {
                let (a0, s0) = (pre.pool.tranches[t].assets, pre.pool.tranches[t].shares);
                let (a1, s1) = (post.pool.tranches[t].assets, post.pool.tranches[t].shares);
                if s0 > 0 && s1 > 0 {
                    assert!(price_ge(a1, s1, a0, s0), "[{ctx}] tranche {t} share price fell {a0}/{s0} → {a1}/{s1}");
                }
            }
        } else {
            self.bad_debt_txs += 1;
        }
    }

    fn check_global(&mut self) {
        let ctx = self.ctx();
        let env = &self.env;
        let p = env.pool();
        // invariant 2, and the vault holds exactly rent + idle (+ whatever it held at setup)
        env.assert_vault_invariant();
        let vault = env.lamports(&vault_pda()) as i128;
        let unearned = self.acct::<vouch::DiamondBook>(&diamond_book_pda()).map(|b| b.unearned).unwrap_or(0) as i128;
        assert_eq!(vault - self.rent as i128 - p.idle_lamports as i128 - unearned, self.vault_gap, "[{ctx}] untracked vault lamports");
        // invariant 1 and seller ATAs empty between instructions
        env.assert_mixed_invariants(&self.fx, &self.loans, &self.dloans);
        env.assert_seller_clean(&self.fx);
        let m = env.market(&self.fx);

        let mut recv = 0i128;
        let mut open = 0i128;
        let mut unclosed = 0i128;
        let mut debt_sum = 0u64;
        for k in &self.loans {
            let Some(l) = self.loan_opt(k) else { continue };
            unclosed += 1;
            let o = owed(l.principal, l.rate_bps, l.t0, l.term_end, env.now).unwrap();
            let settled = matches!(l.status, LoanStatus::Repaid | LoanStatus::Closed | LoanStatus::BadDebt);
            assert_eq!(o.debt() == 0, settled, "[{ctx}] debt {} with status {:?} ({k})", o.debt(), l.status);
            assert_eq!(l.principal == 0, settled, "[{ctx}] principal {} with status {:?}", l.principal, l.status);
            assert_eq!(l.is_open(), !settled, "[{ctx}]");
            if l.is_open() {
                open += 1;
                debt_sum += l.principal;
                let b = owed(l.principal, l.rate_bps, l.t0, l.term_end, p.last_accrual_ts).unwrap().base_interest;
                recv += l.principal as i128 + (b as u128 * p.lender_share_bps as u128 / BPS as u128) as i128;
            }
        }
        for k in &self.dloans {
            let Some(l) = self.acct::<DiamondLoan>(k) else { continue };
            unclosed += 1;
            let settled = matches!(l.status, DiamondStatus::Repaid | DiamondStatus::BadDebt | DiamondStatus::Surrendered);
            assert_eq!(l.principal == 0, settled, "[{ctx}] Diamond principal {} with status {:?}", l.principal, l.status);
            assert_eq!(l.is_open(), !settled, "[{ctx}]");
            if l.is_open() {
                open += 1;
                debt_sum += l.principal;
                recv += l.principal as i128;
            }
        }
        assert_eq!(m.total_debt, debt_sum, "[{ctx}] market.total_debt vs Σ principal (Flex + Diamond)");
        assert_eq!(p.total_principal, debt_sum as u128, "[{ctx}] pool.total_principal vs Σ principal");
        // L-8: market.open_loans counts loan accounts not yet closed (settled ones included)
        assert_eq!(m.open_loans as i128, unclosed, "[{ctx}] market.open_loans vs unclosed loans");

        // lenders' claims vs cash + receivables (principal + lender share of accrued base
        // interest). Rounding favours lenders' backing: claims may exceed it only by the
        // per-loan floors; the cash side may run ahead by the floors of every accrual and
        // every re-anchor (dust stays in the pool).
        let claims = p.total_assets() as i128;
        let backing = p.idle_lamports as i128 + recv;
        let gap = claims - backing;
        self.gap_seen = (self.gap_seen.0.max(gap), self.gap_seen.1.max(-gap));
        assert!(gap <= 2 + open, "[{ctx}] lenders' claims {claims} exceed cash + receivables {backing} by {gap}");
        let unabsorbed = p.tranches[SENIOR].assets == 0 && p.tranches[JUNIOR].assets == 0;
        if !unabsorbed {
            let tol = 4 + 2 * open + 2 * self.reanchors + self.accruals;
            assert!(-gap <= tol, "[{ctx}] cash + receivables {backing} exceed claims {claims} by {} (tol {tol})", -gap);
        }
    }

    // -------------------------------------------------------------- op helpers
    fn crank(&mut self) {
        let ix = self.env.ix_crank(&self.fx);
        let k = self.env.keeper.insecure_clone();
        self.tx(Kind::Neutral("crank"), &[ix], &k, &[]);
    }
    /// fresh prior-slot observation, as an origination needs
    fn fresh(&mut self) {
        self.crank();
        self.env.next_slot();
    }
    /// The keeper's cadence before a sale (R6-M1): three confirmation samples in distinct
    /// slots ≥ 2 s apart within 15 s, the sale in a later slot. 15% of the time only the
    /// last crank, so sparse-crank `StaleOracle` refusals stay exercised.
    fn keeper_samples(&mut self) {
        if self.rng.chance(85) {
            self.crank();
            self.env.warp(3);
            self.crank();
            self.env.warp(3);
        }
        self.crank();
        self.env.next_slot();
    }
    fn crank_dense(&mut self, secs: i64) {
        let mut t = 0;
        while t < secs {
            self.env.warp(10);
            self.crank();
            t += 10;
        }
    }
    /// Keepers crank every 60 s for 36 min, so TWAP30 follows the spot price.
    fn settle_oracle(&mut self) {
        for _ in 0..36 {
            self.env.warp(60);
            self.crank();
        }
    }
    fn warp(&mut self, secs: i64) {
        self.env.warp(secs);
        if secs > 30 * 60 {
            self.settle_oracle();
        }
        self.check_global();
    }
    fn open_loans(&self) -> Vec<(usize, Pubkey, Loan)> {
        self.bors
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.loan.and_then(|k| self.loan_opt(&k).map(|l| (i, k, l))))
            .collect()
    }
    fn pick_loan(&mut self, open_only: bool) -> Option<(usize, Pubkey, Loan)> {
        let v: Vec<_> = self.open_loans().into_iter().filter(|(_, _, l)| !open_only || l.is_open()).collect();
        if v.is_empty() {
            return None;
        }
        let i = self.rng.below(v.len() as u64) as usize;
        Some(v[i].clone())
    }
    fn ensure_sol(&mut self, k: &Pubkey, need: u64) {
        if self.env.lamports(k) < need + SOL {
            self.env.svm.airdrop(k, need + 2 * SOL).unwrap();
        }
    }

    // -------------------------------------------------------------- ops
    fn op_deposit(&mut self) {
        let l = self.lenders[self.rng.below(3) as usize].insecure_clone();
        let tranche = self.rng.below(2) as u8;
        let amount = if self.rng.chance(10) { self.rng.range(1, 10_000) } else { self.rng.range(SOL / 10, 400 * SOL) };
        trace(format!("deposit tranche={tranche} amount={amount}"));
        let ix = self.env.ix_deposit(&l.pubkey(), tranche, amount);
        self.tx(Kind::Deposit { tranche, amount }, &[ix], &l, &[]);
    }
    fn op_withdraw_senior(&mut self) {
        let l = self.lenders[self.rng.below(3) as usize].insecure_clone();
        let Some(pos) = self.acct::<LenderPosition>(&lender_pda(0, &l.pubkey())) else { return };
        if pos.shares == 0 {
            return;
        }
        let shares = if self.rng.chance(25) { pos.shares } else { 1 + (pos.shares - 1) * self.rng.range(1, 10_000) as u128 / 10_000 };
        trace(format!("withdraw_senior shares={shares}/{}", pos.shares));
        let ix = self.env.ix_withdraw_senior(&l.pubkey(), shares);
        self.tx(Kind::WithdrawSenior { shares }, &[ix], &l, &[]);
    }
    fn op_process(&mut self) {
        let p = self.env.pool();
        if p.queue.head_seq == p.queue.tail_seq {
            return;
        }
        let reqs: Vec<(u64, Pubkey)> = (p.queue.head_seq..p.queue.tail_seq.min(p.queue.head_seq + 6))
            .filter_map(|s| self.acct::<WithdrawRequest>(&wreq_pda(s)).map(|r| (s, r.owner)))
            .collect();
        let max = self.rng.range(1, 6) as u8;
        trace(format!("process_withdrawals n={} max={max}", reqs.len()));
        let ix = self.env.ix_process(&reqs, max);
        let k = self.env.keeper.insecure_clone();
        self.tx(Kind::Process { max }, &[ix], &k, &[]);
    }
    fn op_request_junior(&mut self) {
        let l = self.lenders[self.rng.below(3) as usize].insecure_clone();
        if self.env.exists(&junstake_pda(&l.pubkey())) {
            return;
        }
        let Some(pos) = self.acct::<LenderPosition>(&lender_pda(1, &l.pubkey())) else { return };
        if pos.shares == 0 {
            return;
        }
        let shares = 1 + (pos.shares - 1) * self.rng.range(1, 10_000) as u128 / 10_000;
        trace(format!("request_junior shares={shares}"));
        let ix = self.env.ix_request_junior(&l.pubkey(), shares);
        self.tx(Kind::Neutral("request_junior"), &[ix], &l, &[]);
    }
    fn op_complete_junior(&mut self) {
        let l = self.lenders[self.rng.below(3) as usize].insecure_clone();
        let Some(u) = self.acct::<JuniorUnstake>(&junstake_pda(&l.pubkey())) else { return };
        let left = u.requested_at + JUNIOR_COOLDOWN_S - self.env.now;
        if left > 0 && self.rng.chance(60) {
            trace(format!("warp {left}s to the end of the junior cooldown"));
            self.warp(left);
        }
        trace("complete_junior".into());
        let ix = self.env.ix_complete_junior(&l.pubkey());
        self.tx(Kind::CompleteJunior { owner: l.pubkey() }, &[ix], &l, &[]);
    }
    fn op_open(&mut self) {
        let free: Vec<usize> = (0..self.bors.len()).filter(|&i| self.bors[i].loan.is_none()).collect();
        if free.is_empty() {
            return;
        }
        let i = free[self.rng.below(free.len() as u64) as usize];
        let b = self.bors[i].kp.insecure_clone();
        let id = self.bors[i].next_id;
        if self.rng.chance(75) {
            self.settle_oracle();
        }
        self.fresh();
        let value = self.rng.range(1, 20) * SOL;
        let c = self.env.tokens_for_value(&self.fx, value).max(1);
        self.env.fund_tokens(&self.fx, &b, c);
        let frac = self.rng.range(40, 115);
        let principal = (value as u128 * self.ltv0 as u128 * frac as u128 / (BPS as u128 * 100)) as u64;
        let principal = principal.max(MIN_PRINCIPAL);
        let terms = tier_params(0).terms;
        let term = terms[self.rng.below(terms.len() as u64) as usize];
        let loan = loan_pda(&b.pubkey(), &self.fx.mint, id);
        trace(format!("open borrower={i} id={id} value={value} c={c} principal={principal} term={term}"));
        let ix = self.env.ix_open(&self.fx, &b.pubkey(), &b.pubkey(), id, c, principal, term);
        // track before sending: the post-transaction invariants must see the new loan
        self.loans.push(loan);
        if self.tx(Kind::Open { loan }, &[ix], &b, &[]).is_some() {
            self.bors[i].next_id += 1;
            self.bors[i].loan = Some(loan);
        } else {
            self.loans.pop();
        }
    }
    fn op_add_collateral(&mut self) {
        let Some((i, k, l)) = self.pick_loan(true) else { return };
        let b = self.bors[i].kp.insecure_clone();
        let x = self.rng.range(1, l.collateral / 2 + 1);
        let bt = ata(&b.pubkey(), &self.fx.mint, &self.fx.mint_owner);
        let have = self.env.token_amount_of(&bt);
        self.env.set_token_amount(&bt, have + x);
        trace(format!("add_collateral borrower={i} x={x}"));
        let ix = self.env.ix_add_collateral(&self.fx, &b.pubkey(), &k, x);
        self.tx(Kind::Neutral("add_collateral"), &[ix], &b, &[]);
    }
    fn op_withdraw_collateral(&mut self) {
        let Some((i, k, l)) = self.pick_loan(true) else { return };
        let b = self.bors[i].kp.insecure_clone();
        if self.rng.chance(50) {
            self.settle_oracle();
        }
        self.fresh();
        let x = if self.rng.chance(10) { l.collateral } else { self.rng.range(1, l.collateral / 2 + 1) };
        trace(format!("withdraw_collateral borrower={i} x={x}/{}", l.collateral));
        let ix = self.env.ix_withdraw_collateral(&self.fx, &b.pubkey(), &k, x);
        self.tx(Kind::WithdrawCollateral { loan: k }, &[ix], &b, &[]);
    }
    fn op_repay(&mut self) {
        let Some((i, k, l)) = self.pick_loan(true) else { return };
        let b = self.bors[i].kp.insecure_clone();
        let debt = l.owed(self.env.now).unwrap().debt();
        let amount = if self.rng.chance(40) { debt + self.rng.range(0, SOL) } else { self.rng.range(1, debt.max(1)) };
        self.ensure_sol(&b.pubkey(), amount);
        trace(format!("repay borrower={i} amount={amount} debt={debt}"));
        let ix = self.env.ix_repay(&self.fx, &b.pubkey(), &k, &b.pubkey(), amount);
        self.tx(Kind::Repay { loan: k, amount }, &[ix], &b, &[]);
    }
    fn op_close(&mut self) {
        let Some((i, k, l)) = self.pick_loan(false) else { return };
        if l.is_open() && !self.rng.chance(15) {
            return;
        }
        let b = self.bors[i].kp.insecure_clone();
        trace(format!("close borrower={i} status={:?}", l.status));
        let ix = self.env.ix_close(&self.fx, &b.pubkey(), &k, &l.rent_payer);
        if self.tx(Kind::Neutral("close_loan"), &[ix], &b, &[]).is_some() {
            assert!(!l.is_open(), "[{}] closed an open loan", self.ctx());
            self.bors[i].loan = None;
        }
    }
    fn move_price(&mut self, crash: bool) {
        let (num, den) = if crash {
            (self.rng.range(20, 65), 100)
        } else if self.price < 0.25 {
            (self.rng.range(110, 160), 100)
        } else if self.price > 3.0 {
            (self.rng.range(60, 90), 100)
        } else {
            (self.rng.range(85, 118), 100)
        };
        if crash && self.price < 0.1 {
            return;
        }
        self.price *= num as f64 / den as f64;
        trace(format!("move_price {num}/{den} (cumulative {:.3})", self.price));
        self.env.move_price(&self.fx, num, den);
        self.check_global();
    }
    fn op_liquidate(&mut self) {
        let Some((i, k, _)) = self.pick_loan(true) else { return };
        let b = self.bors[i].kp.pubkey();
        if self.rng.chance(50) {
            self.move_price(true);
        }
        if self.rng.chance(35) {
            self.crank_dense(130);
        }
        let kp = self.env.keeper.insecure_clone();
        // the keeper's cadence (R6-M1): confirmation samples ≥ 2 s apart, then the flag
        // (85% of the time two cranks before the flag, else one)
        if self.rng.chance(85) {
            self.crank();
            self.env.warp(3);
        }
        self.crank();
        self.env.warp(3);
        let ix = self.env.ix_flag(&self.fx, &k);
        trace(format!("flag+liquidate borrower={i}"));
        self.tx(Kind::Neutral("flag"), &[ix], &kp, &[]);
        self.env.next_slot();
        let ix = self.env.ix_liquidate(&self.fx, &kp.pubkey(), &k, &b);
        self.tx(Kind::Liquidate { loan: k, borrower: b }, &[ix_cu(400_000), ix], &kp, &[]);
    }
    fn op_settle(&mut self) {
        let Some((i, k, l)) = self.pick_loan(true) else { return };
        if l.collateral > 0 && !self.rng.chance(10) {
            return;
        }
        let b = self.bors[i].kp.pubkey();
        if l.collateral == 0 && self.rng.chance(40) {
            // insurance already spent on earlier losses: the waterfall reaches the tranches
            let ins = insurance_pda();
            let mut a = self.env.svm.get_account(&ins).unwrap();
            a.lamports = self.rent + self.rng.range(0, l.principal);
            trace(format!("insurance drained to {}", a.lamports));
            self.env.set(ins, a);
        }
        trace(format!("settle_bad_debt borrower={i} collateral={}", l.collateral));
        let ix = self.env.ix_settle(&self.fx, &k, &b);
        let kp = self.env.keeper.insecure_clone();
        self.tx(Kind::Settle { loan: k }, &[ix], &kp, &[]);
    }

    // -------------------------------------------------------------- Diamond ops (§3.6)
    fn pick_dloan(&mut self, pred: impl Fn(&DiamondLoan) -> bool) -> Option<(usize, Pubkey, DiamondLoan)> {
        let v: Vec<_> = self
            .bors
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.dloan.and_then(|k| self.acct::<DiamondLoan>(&k).map(|l| (i, k, l))))
            .filter(|(_, _, l)| pred(l))
            .collect();
        if v.is_empty() {
            return None;
        }
        let i = self.rng.below(v.len() as u64) as usize;
        Some(v[i].clone())
    }
    fn op_open_diamond(&mut self) {
        let free: Vec<usize> = (0..self.bors.len()).filter(|&i| self.bors[i].loan.is_none() && self.bors[i].dloan.is_none()).collect();
        if free.is_empty() {
            return;
        }
        let i = free[self.rng.below(free.len() as u64) as usize];
        let b = self.bors[i].kp.insecure_clone();
        let id = self.bors[i].next_id;
        if self.rng.chance(75) {
            self.settle_oracle();
        }
        self.fresh();
        let value = self.rng.range(1, 20) * SOL;
        let c = self.env.tokens_for_value(&self.fx, value).max(1);
        self.env.fund_tokens(&self.fx, &b, c);
        let frac = self.rng.range(40, 115);
        let principal = ((value as u128 * DIAMOND_MAX_LTV_BPS as u128 * frac as u128 / (BPS as u128 * 100)) as u64).max(MIN_PRINCIPAL);
        let term = self.rng.range(1, DIAMOND_MAX_TERM_DAYS as u64) as u16;
        let loan = dloan_pda(&b.pubkey(), &self.fx.mint, id);
        trace(format!("open_diamond borrower={i} id={id} value={value} principal={principal} term={term}"));
        let ix = self.env.ix_open_diamond(&self.fx, &b.pubkey(), id, c, principal, term, u64::MAX);
        self.dloans.push(loan);
        if self.tx(Kind::OpenDiamond { loan, term }, &[ix], &b, &[]).is_some() {
            self.bors[i].next_id += 1;
            self.bors[i].dloan = Some(loan);
        } else {
            self.dloans.pop();
        }
    }
    fn op_repay_diamond(&mut self) {
        let Some((i, k, l)) = self.pick_dloan(|l| l.is_open()) else { return };
        let b = self.bors[i].kp.insecure_clone();
        let full = diamond_payoff(l.principal, if l.in_default() { self.penalty_bps } else { 0 }).unwrap();
        let amount = if self.rng.chance(40) { full + self.rng.range(0, SOL) } else { self.rng.range(1, full.max(1)) };
        self.ensure_sol(&b.pubkey(), amount);
        trace(format!("repay_diamond borrower={i} amount={amount} payoff={full} status={:?}", l.status));
        let ix = self.env.ix_repay_diamond(&self.fx, &b.pubkey(), &k, &b.pubkey(), amount);
        self.tx(Kind::RepayDiamond { loan: k, amount }, &[ix], &b, &[]);
    }
    fn op_default_diamond(&mut self) {
        if self.rng.chance(30) {
            // a keeper books the fee earned so far on a running loan
            let Some((i, k, _)) = self.pick_dloan(|l| l.status == DiamondStatus::Active) else { return };
            trace(format!("accrue_diamond_fee borrower={i}"));
            let ix = self.env.ix_accrue_diamond_fee(&k);
            let kp = self.env.keeper.insecure_clone();
            self.tx(Kind::DiamondFee { loan: k, op: "accrue_diamond_fee" }, &[ix], &kp, &[]);
            return;
        }
        let Some((i, k, l)) = self.pick_dloan(|l| l.status == DiamondStatus::Active) else { return };
        let left = l.term_end + DIAMOND_GRACE_S - self.env.now;
        if left > 0 && self.rng.chance(70) {
            trace(format!("warp {left}s past maturity + grace"));
            let extra = self.rng.range(0, 600) as i64;
            self.warp(left + extra);
        }
        trace(format!("mark_diamond_default borrower={i}"));
        let ix = self.env.ix_mark_default(&k);
        let kp = self.env.keeper.insecure_clone();
        self.tx(Kind::DiamondFee { loan: k, op: "mark_diamond_default" }, &[ix], &kp, &[]);
    }
    fn op_slice(&mut self) {
        let recovering = |l: &DiamondLoan| l.status == DiamondStatus::Surrendered && l.collateral > 0;
        let Some((i, k, _)) = self.pick_dloan(|l| l.status == DiamondStatus::Defaulted || recovering(l)) else { return };
        let b = self.bors[i].kp.pubkey();
        if self.rng.chance(20) {
            self.move_price(true);
        }
        if self.rng.chance(50) {
            self.settle_oracle();
        } else if self.rng.chance(60) {
            self.env.warp(DIAMOND_SLICE_SPACING_S);
        }
        self.keeper_samples();
        trace(format!("sell_diamond_slice borrower={i}"));
        let ix = self.env.ix_sell_slice(&self.fx, &self.env.keeper.pubkey(), &k, &b);
        let kp = self.env.keeper.insecure_clone();
        self.tx(Kind::SliceDiamond { loan: k, borrower: b }, &[ix_cu(LIQUIDATE_CU_LIMIT), ix], &kp, &[]);
    }
    fn op_auction(&mut self) {
        let Some((i, k, l)) = self.pick_dloan(|l| l.in_default()) else { return };
        if self.rng.chance(25) {
            // the termination bound: settle surrenders an unsold lot (D4-H1/M1)
            let left = l.default_ends_at() - self.env.now;
            if left > 0 && self.rng.chance(60) {
                trace(format!("warp {left}s to the termination bound"));
                self.warp(left);
            }
            trace(format!("settle_diamond borrower={i}"));
            let b = self.bors[i].kp.pubkey();
            let ix = self.env.ix_settle_diamond(&self.fx, &k, &b);
            let kp = self.env.keeper.insecure_clone();
            self.tx(Kind::SurrenderDiamond { loan: k }, &[ix], &kp, &[]);
            return;
        }
        let b = self.bors[i].kp.pubkey();
        if l.status == DiamondStatus::Defaulted {
            let left = l.defaulted_at + DIAMOND_AUCTION_AFTER_S - self.env.now;
            if left > 0 && self.rng.chance(60) {
                trace(format!("warp {left}s to the stuck bound"));
                self.warp(left);
            }
            self.fresh();
            trace(format!("start_diamond_auction borrower={i}"));
            let ix = self.env.ix_start_diamond_auction(&self.fx, &k);
            let kp = self.env.keeper.insecure_clone();
            self.tx(Kind::Neutral("start_diamond_auction"), &[ix], &kp, &[]);
            return;
        }
        self.env.warp(self.rng.range(1, AUCTION_TAIL_S as u64 + 60) as i64);
        let bidder = self.bidder.insecure_clone();
        self.ensure_sol(&bidder.pubkey(), 100 * SOL);
        let max_tokens = if self.rng.chance(50) { u64::MAX } else { self.rng.range(1, l.collateral.max(1)) };
        trace(format!("bid_diamond_auction borrower={i} max_tokens={max_tokens}"));
        let ix = self.env.ix_bid_diamond(&self.fx, &bidder.pubkey(), &k, &b, max_tokens, 100 * SOL);
        self.tx(Kind::BidDiamond { loan: k, borrower: b }, &[ix], &bidder, &[]);
    }
    fn op_close_diamond(&mut self) {
        let Some((i, k, l)) = self.pick_dloan(|_| true) else { return };
        if l.is_open() && !self.rng.chance(15) {
            return;
        }
        let b = self.bors[i].kp.insecure_clone();
        trace(format!("close_diamond borrower={i} status={:?}", l.status));
        let ix = self.env.ix_close_diamond(&self.fx, &b.pubkey(), &b.pubkey(), &k);
        if self.tx(Kind::Neutral("close_diamond"), &[ix], &b, &[]).is_some() {
            assert!(!l.is_open(), "[{}] closed an open Diamond loan", self.ctx());
            self.bors[i].dloan = None;
        }
    }
    fn op_warp(&mut self) {
        let r = self.rng.below(100);
        let secs = if r < 60 {
            self.rng.range(1, 120)
        } else if r < 85 {
            self.rng.range(120, 3_600)
        } else if r < 97 {
            self.rng.range(3_600, 3 * DAY as u64)
        } else {
            self.rng.range(3 * DAY as u64, 14 * DAY as u64)
        } as i64;
        trace(format!("warp {secs}s"));
        self.warp(secs);
    }

    fn step(&mut self) {
        self.step += 1;
        match self.rng.below(100) {
            0..=8 => self.op_deposit(),
            9..=13 => self.op_withdraw_senior(),
            14..=16 => self.op_process(),
            17..=19 => self.op_request_junior(),
            20..=21 => self.op_complete_junior(),
            22..=32 => self.op_open(),
            33..=36 => self.op_add_collateral(),
            37..=43 => self.op_repay(),
            44..=46 => self.op_withdraw_collateral(),
            47..=49 => self.op_close(),
            50..=57 => self.move_price(false),
            58..=62 => {
                if self.rng.chance(30) {
                    trace("crank_dense 130s".into());
                    self.crank_dense(130)
                } else {
                    trace("crank".into());
                    self.crank()
                }
            }
            63..=71 => self.op_liquidate(),
            72..=73 => self.op_settle(),
            74..=78 => self.op_open_diamond(),
            79..=81 => self.op_repay_diamond(),
            82..=84 => self.op_default_diamond(),
            85..=88 => self.op_slice(),
            89..=91 => self.op_auction(),
            92..=93 => self.op_close_diamond(),
            _ => self.op_warp(),
        }
        self.check_global();
    }
}

fn parse_u64(s: &str) -> u64 {
    let s = s.trim();
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).expect("hex seed"),
        None => s.parse().expect("seed"),
    }
}
fn env_u64(k: &str) -> Option<u64> {
    std::env::var(k).ok().map(|v| parse_u64(&v))
}

fn run_episode(seed: u64, steps: usize) -> (String, BTreeMap<&'static str, (u32, u32)>) {
    TRACE.with(|t| t.borrow_mut().clear());
    let mut fz = Fz::new(seed);
    fz.check_global();
    for _ in 0..steps {
        fz.step();
    }
    let ok: u32 = fz.stats.values().map(|s| s.0).sum();
    let rejected: u32 = fz.stats.values().map(|s| s.1).sum();
    let mut out = format!(
        "seed={seed:#x}: {steps} steps, {ok} txs ok, {rejected} rejected, {} loans, {} bad-debt txs, {} recovery sales, ledger {:?}, claims−backing max +{} / −{}, vault−rent−idle {}\n",
        fz.loans.len(),
        fz.bad_debt_txs,
        fz.recoveries,
        fz.ledger,
        fz.gap_seen.0,
        fz.gap_seen.1,
        fz.vault_gap
    );
    for (k, (a, r)) in &fz.stats {
        out += &format!("    {k:<22} ok {a:>4}  rejected {r:>4}\n");
    }
    for (e, n) in &fz.errors {
        out += &format!("    rejected {e} ×{n}\n");
    }
    (out, fz.stats)
}

#[test]
fn fuzz_lifecycle() {
    let steps = env_u64("FUZZ_STEPS").unwrap_or(300) as usize;
    let seeds: Vec<u64> = match env_u64("FUZZ_SEED") {
        Some(s) => vec![s],
        None => {
            let n = env_u64("FUZZ_EPISODES").unwrap_or(8);
            let base = env_u64("FUZZ_BASE_SEED").unwrap_or(0x0005_EED0_F0C4);
            // episode seeds are SplitMix outputs, not base + i·γ (that only shifts one stream)
            let mut g = Rng(base);
            (0..n).map(|_| g.next()).collect()
        }
    };
    let threads = env_u64("FUZZ_THREADS")
        .map(|t| t as usize)
        .unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8))
        .clamp(1, seeds.len());
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let reports = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(s, || loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= seeds.len() || failed.load(Ordering::SeqCst) {
                        break;
                    }
                    let seed = seeds[i];
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_episode(seed, steps))) {
                        Ok(r) => reports.lock().unwrap().push((i, r)),
                        Err(e) => {
                            failed.store(true, Ordering::SeqCst);
                            let t = TRACE.with(|t| t.borrow().iter().cloned().collect::<Vec<_>>().join("\n    "));
                            eprintln!(
                                "\nFUZZ FAILURE seed={seed:#x}\nreplay: FUZZ_SEED={seed:#x} FUZZ_STEPS={steps} cargo test --test fuzz_lifecycle -- --nocapture\nlast ops:\n    {t}\n"
                            );
                            std::panic::resume_unwind(e);
                        }
                    }
                })
                .unwrap();
        }
    });
    let mut r = reports.into_inner().unwrap();
    r.sort_by_key(|(i, _)| *i);
    let mut total: BTreeMap<&'static str, (u32, u32)> = BTreeMap::new();
    for (_, (s, stats)) in &r {
        println!("{s}");
        for (k, (a, b)) in stats {
            let e = total.entry(k).or_default();
            e.0 += a;
            e.1 += b;
        }
    }
    assert!(!failed.load(Ordering::SeqCst));
    // a fuzzer whose operations all get rejected checks nothing: the default run must
    // land every main instruction at least once
    if seeds.len() >= 4 && steps >= 200 {
        for k in [
            "deposit_senior",
            "deposit_junior",
            "withdraw_senior",
            "request_junior",
            "complete_junior",
            "open_loan",
            "add_collateral",
            "withdraw_collateral",
            "repay",
            "close_loan",
            "flag",
            "liquidate",
            "open_diamond",
            "repay_diamond",
            "mark_diamond_default",
            "sell_diamond_slice",
            "close_diamond",
        ] {
            assert!(total.get(k).is_some_and(|s| s.0 > 0), "coverage: no successful {k} in {} episodes", seeds.len());
        }
    }
}
