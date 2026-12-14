//! §10.3 wind-down: gates on the flag itself, no forced closes, permissionless
//! distribution of insurance and routed backing, permissionless claims paid to
//! the position owner, treasury last.
mod common;
use anchor_lang::prelude::Pubkey;
use anchor_lang::solana_program::instruction::Instruction;
use anchor_lang::{solana_program::system_program, InstructionData, ToAccountMetas};
use common::*;
use solana_keypair::Keypair;
use solana_signer::Signer;
use vouch::constants::*;
use vouch::pump::ata;

const S: usize = 0;
const J: usize = 1;

// ------------------------------------------------------------------ builders
fn enter_wind_down(env: &mut Env) {
    let admin = env.admin.insecure_clone();
    let ix = Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::EnterWindDown {}.data(),
        vouch::accounts::AdminConfig { admin: admin.pubkey(), config: config_pda() }.to_account_metas(None),
    );
    env.ok(&[ix], &admin, &[]);
}

fn ix_distribute() -> Instruction {
    Instruction::new_with_bytes(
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
    )
}

fn ix_sweep_backing(mint: &Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::WindDownSweepBacking { mint: *mint }.data(),
        vouch::accounts::WindDownSweepBacking {
            config: config_pda(),
            pool: pool_pda(),
            pool_vault: vault_pda(),
            backing: backing_pda(mint),
        }
        .to_account_metas(None),
    )
}

fn ix_claim(tranche: u8, owner: &Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::WindDownClaim { tranche }.data(),
        vouch::accounts::WindDownClaim {
            config: config_pda(),
            pool: pool_pda(),
            pool_vault: vault_pda(),
            position: lender_pda(tranche, owner),
            owner: *owner,
            junior_unstake: junstake_pda(owner),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

fn ix_collect(admin: &Pubkey, amount: u64) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::CollectTreasury { amount }.data(),
        vouch::accounts::CollectTreasury {
            admin: *admin,
            config: config_pda(),
            pool: pool_pda(),
            treasury: treasury_pda(),
            insurance: insurance_pda(),
            destination: *admin,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

/// The coin's creator (pool.coin_creator, set here) opens the Backing (L-1).
fn init_backing(env: &mut Env, fx: &Fx, creator: &Keypair) {
    let mut p = env.svm.get_account(&fx.pool).unwrap();
    p.data[211..243].copy_from_slice(creator.pubkey().as_ref());
    env.set(fx.pool, p);
    let ix = Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::InitBacking {}.data(),
        vouch::accounts::InitBacking {
            creator: creator.pubkey(),
            config: config_pda(),
            market: market_pda(&fx.mint),
            amm_pool: fx.pool,
            sharing_config: vouch::pump::sharing_config(&fx.mint),
            backing: backing_pda(&fx.mint),
            fee_sink: fee_sink_pda(&fx.mint),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    );
    env.ok(&[ix], creator, &[]);
}

fn ix_deposit_backing(fx: &Fx, who: &Pubkey, lamports: u64) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::DepositBacking { lamports }.data(),
        vouch::accounts::DepositBacking { depositor: *who, backing: backing_pda(&fx.mint), system_program: system_program::ID }
            .to_account_metas(None),
    )
}

fn ix_sweep_fee_sink(fx: &Fx) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::SweepFeeSink {}.data(),
        vouch::accounts::SweepFeeSink {
            market: market_pda(&fx.mint),
            fee_sink: fee_sink_pda(&fx.mint),
            backing: backing_pda(&fx.mint),
            pool: pool_pda(),
            insurance: insurance_pda(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

fn ix_req_backing(fx: &Fx, owner: &Pubkey, lamports: u64) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::RequestBackingWithdraw { lamports }.data(),
        vouch::accounts::RequestBackingWithdraw {
            owner: *owner,
            market: market_pda(&fx.mint),
            backing: backing_pda(&fx.mint),
            unstake: pda(&[SEED_BUNSTAKE, fx.mint.as_ref(), owner.as_ref()]),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

// ------------------------------------------------------------------ helpers
fn add_lamports(env: &mut Env, k: &Pubkey, lamports: u64) {
    let mut acc = env.svm.get_account(k).unwrap();
    acc.lamports += lamports;
    env.set(*k, acc);
}

fn write_pool(env: &mut Env, p: &vouch::Pool) {
    let mut acc = env.svm.get_account(&pool_pda()).unwrap();
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(p, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(pool_pda(), acc);
}

fn position(env: &Env, tranche: u8, owner: &Pubkey) -> vouch::LenderPosition {
    env.account(&lender_pda(tranche, owner))
}

/// Share value, floor (the program's `shares_value`).
fn value_of(p: &vouch::Pool, t: usize, shares: u128) -> u64 {
    let tr = p.tranches[t];
    if tr.shares == 0 {
        return 0;
    }
    (shares * tr.assets / tr.shares) as u64
}

/// `amount` booked pro rata by tranche assets: junior floor, senior the rest.
fn assert_split(p0: &vouch::Pool, p1: &vouch::Pool, amount: u64) {
    let (s0, j0) = (p0.tranches[S].assets, p0.tranches[J].assets);
    let to_j = if j0 == 0 || p0.tranches[J].shares == 0 { 0 } else { amount as u128 * j0 / (s0 + j0) };
    assert_eq!(p1.tranches[J].assets, j0 + to_j, "junior pro-rata part");
    assert_eq!(p1.tranches[S].assets, s0 + amount as u128 - to_j, "senior gets the rest");
    assert_eq!(p1.tranches[S].shares, p0.tranches[S].shares);
    assert_eq!(p1.tranches[J].shares, p0.tranches[J].shares);
    assert_eq!(p1.idle_lamports, p0.idle_lamports + amount);
}

fn fresh(env: &mut Env, fx: &Fx) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
}

/// 30-day loan of `principal` against collateral worth ≈ `value`.
fn open(env: &mut Env, fx: &Fx, value: u64, principal: u64) -> (Keypair, Pubkey) {
    fresh(env, fx);
    let b = env.user(10);
    let c = env.tokens_for_value(fx, value);
    env.fund_tokens(fx, &b, c);
    let ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, principal, 30);
    env.ok(&[ix], &b, &[]);
    (b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0))
}

struct Lps {
    /// senior whale that leaves first
    w: Keypair,
    a: Keypair,
    b: Keypair,
    c: Keypair,
    d: Keypair,
}

/// `setup_market` with named lenders (senior W 400, A 30, B 10; junior C 0.5,
/// D 0.25 SOL), 5 SOL insurance and a Backing (creator 5 SOL, donation 1 SOL,
/// routed fees 2 SOL).
fn setup(env: &mut Env) -> (Fx, Lps, Keypair) {
    env.initialize();
    env.open_outside_lp();
    let fx = env.load_pump();
    let l = Lps { w: env.user(500), a: env.user(50), b: env.user(20), c: env.user(5), d: env.user(5) };
    for (who, t, amt) in [(&l.w, 0u8, 400 * SOL), (&l.a, 0, 30 * SOL), (&l.b, 0, 10 * SOL), (&l.c, 1, SOL / 2), (&l.d, 1, SOL / 4)] {
        let ix = env.ix_deposit(&who.pubkey(), t, amt);
        env.ok(&[ix], who, &[]);
    }
    add_lamports(env, &insurance_pda(), 5 * SOL);
    env.create_seller_accounts(&fx);
    let ix = env.ix_list_market(&fx, env.list_args(0));
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    let creator = env.user(50);
    init_backing(env, &fx, &creator);
    let ix = ix_deposit_backing(&fx, &creator.pubkey(), 5 * SOL);
    env.ok(&[ix], &creator, &[]);
    let donor = env.user(5);
    let ix = ix_deposit_backing(&fx, &donor.pubkey(), SOL);
    env.ok(&[ix], &donor, &[]);
    add_lamports(env, &fee_sink_pda(&fx.mint), 2 * SOL);
    let ix = ix_sweep_fee_sink(&fx);
    env.ok(&[ix], &donor, &[]);
    env.warp(72 * HOUR); // the old seasoning span keeps this suite's clocks; no wait is required now
    env.crank(&fx);
    env.crank_for(&fx, 35 * 60);
    (fx, l, creator)
}

#[test]
fn wind_down_runs_off_the_book_then_distributes_pro_rata() {
    let mut env = Env::new();
    let (fx, lp, creator) = setup(&mut env);
    let anyone = env.user(20);
    let k = env.keeper.insecure_clone();
    let g = env.guardian.insecure_clone();
    let admin = env.admin.insecure_clone();
    // the market's Flex collateral stays inside k·f_a·R/LTV0 ≈ 11.5 SOL (k ceiling 0.8),
    // top-up below included
    let (b1, l1) = open(&mut env, &fx, 36 * SOL / 10, SOL);
    let (b2, l2) = open(&mut env, &fx, 36 * SOL / 10, SOL);
    env.crank_for(&fx, HOUR); // hourly growth window
    let (b3, l3) = open(&mut env, &fx, 3 * SOL, 2 * SOL / 3);
    // C starts a junior cooldown before the wind-down
    let ix = env.ix_request_junior(&lp.c.pubkey(), (3 * SOL / 10) as u128);
    env.ok(&[ix], &lp.c, &[]);
    env.fails(&[ix_distribute()], &anyone, &[], "NotDistributing");

    enter_wind_down(&mut env);

    // ---- gates hold on the flag itself, also after the guardian clears the scopes
    let b4 = env.user(10);
    let c4 = env.tokens_for_value(&fx, 10 * SOL);
    env.fund_tokens(&fx, &b4, c4);
    let m = env.market(&fx);
    let raise = vouch::RaiseArgs {
        tier: m.tier,
        ltv0_bps: m.ltv0_bps,
        warn_bps: m.warn_bps,
        lt_bps: m.lt_bps,
        lt_full_bps: m.lt_full_bps,
        max_term_days: m.max_term_days,
        base_debt_cap: m.base_debt_cap,
        insider_bps: m.insider_bps,
        status: m.status,
    };
    for round in 0..2 {
        fresh(&mut env, &fx);
        let ix = env.ix_open(&fx, &b4.pubkey(), &b4.pubkey(), 0, c4, SOL, 7);
        env.fails(&[ix], &b4, &[], "WindDown");
        let ix = env.ix_extend(&fx, &b1.pubkey(), &l1, 30);
        env.fails(&[ix], &b1, &[], if round == 0 { "Paused" } else { "WindDown" });
        for (t, who) in [(0u8, &lp.a), (1u8, &lp.c)] {
            let ix = env.ix_deposit(&who.pubkey(), t, SOL);
            env.fails(&[ix], who, &[], "WindDown");
        }
        let ix = env.ix_raise(&fx, raise.clone());
        env.fails(&[ix], &admin, &[], "WindDown");
        if round == 0 {
            let ix = env.ix_set_pause(&g.pubkey(), 0, PAUSE_BORROW | PAUSE_LP_DEPOSIT, false);
            env.ok(&[ix], &g, &[]);
            let cfg: vouch::Config = env.account(&config_pda());
            assert_eq!(cfg.pause_flags & (PAUSE_BORROW | PAUSE_LP_DEPOSIT), 0);
            assert!(cfg.wind_down);
        }
    }

    // ---- nothing is distributed and the treasury stays put while debt > 0
    env.fails(&[ix_distribute()], &anyone, &[], "NotDistributing");
    env.fails(&[ix_sweep_backing(&fx.mint)], &anyone, &[], "NotDistributing");
    env.fails(&[ix_claim(0, &lp.a.pubkey())], &anyone, &[], "NotDistributing");
    env.fails(&[ix_collect(&admin.pubkey(), 1)], &admin, &[], "TreasuryLast");

    // ---- repay and add collateral keep working
    let ix = env.ix_repay(&fx, &b2.pubkey(), &l2, &b2.pubkey(), 3 * SOL / 10);
    env.ok(&[ix], &b2, &[]);
    let extra = env.tokens_for_value(&fx, SOL / 2);
    env.set_token_amount(&ata(&b1.pubkey(), &fx.mint, &fx.mint_owner), extra);
    let c1 = env.loan(&l1).collateral;
    let ix = env.ix_add_collateral(&fx, &b1.pubkey(), &l1, extra);
    env.ok(&[ix], &b1, &[]);
    assert_eq!(env.loan(&l1).collateral, c1 + extra);

    // ---- no forced closes: 13 days on, every loan is open, healthy, in term
    env.warp(JUNIOR_COOLDOWN_S + 1);
    env.crank(&fx);
    env.crank_for(&fx, 35 * 60);
    env.crank_dense(&fx, 130);
    for l in [&l1, &l2, &l3] {
        let ix = env.ix_flag(&fx, l);
        env.ok(&[ix], &k, &[]);
        let loan = env.loan(l);
        assert_eq!(loan.status, vouch::LoanStatus::Active);
        assert_eq!(loan.breach_since, 0);
        assert!(loan.principal > 0 && loan.term_end > env.now);
    }
    env.next_slot();

    // ---- junior complete still works
    let c_before = env.lamports(&lp.c.pubkey());
    let ix = env.ix_complete_junior(&lp.c.pubkey());
    env.ok(&[ix], &lp.c, &[]);
    assert!(env.lamports(&lp.c.pubkey()) > c_before + SOL / 4);

    // ---- liquidation still works (HARD band on loan 3 only)
    env.move_price(&fx, 30, 100);
    // H-1: two post-crash confirmation samples ≥ 2 s apart
    env.warp(3);
    env.crank(&fx);
    env.warp(3);
    env.crank(&fx);
    let ix = env.ix_flag(&fx, &l3);
    env.ok(&[ix], &k, &[]);
    assert_eq!(env.loan(&l3).breach_kind, vouch::BreachKind::Hard);
    env.next_slot();
    let c3 = env.loan(&l3).collateral;
    let ix = env.ix_liquidate(&fx, &k.pubkey(), &l3, &b3.pubkey());
    env.ok(&[ix_cu(400_000), ix], &k, &[]);
    assert!(env.loan(&l3).collateral < c3, "liquidation sold collateral");

    // ---- senior withdrawals: instant while liquidity lasts, then the FIFO queue
    let w_sh = position(&env, 0, &lp.w.pubkey()).shares;
    let w0 = env.lamports(&lp.w.pubkey());
    let ix = env.ix_withdraw_senior(&lp.w.pubkey(), w_sh);
    env.ok(&[ix], &lp.w, &[]);
    assert!(env.lamports(&lp.w.pubkey()) > w0 + 399 * SOL);
    let p = env.pool();
    let a_sh = position(&env, 0, &lp.a.pubkey()).shares;
    let b_sh = position(&env, 0, &lp.b.pubkey()).shares;
    // A takes enough that B's request no longer fits in free liquidity
    let take = p.idle_lamports - (value_of(&p, S, b_sh) - SOL / 2);
    let take_sh = take as u128 * p.tranches[S].shares / p.tranches[S].assets;
    assert!(take_sh + ((SOL / 10) as u128) < a_sh, "A keeps a position");
    let ix = env.ix_withdraw_senior(&lp.a.pubkey(), take_sh);
    env.ok(&[ix], &lp.a, &[]);
    assert_eq!(env.pool().queue.tail_seq, 0, "A paid instantly");
    let b_req = b_sh - (SOL / 5) as u128;
    let ix = env.ix_withdraw_senior(&lp.b.pubkey(), b_req);
    env.ok(&[ix], &lp.b, &[]);
    let p = env.pool();
    assert_eq!(p.queue.tail_seq, 1, "B queued");
    assert_eq!(p.queue.queued_shares, b_req);
    let ix = env.ix_process(&[(0, lp.b.pubkey())], 5);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.pool().queue.head_seq, 0, "not payable yet");

    // D starts a cooldown that is still pending at claim time
    let ix = env.ix_request_junior(&lp.d.pubkey(), (SOL / 20) as u128);
    env.ok(&[ix], &lp.d, &[]);

    // ---- loans run off: anyone repays what is left
    for (b, l) in [(&b1, &l1), (&b2, &l2), (&b3, &l3)] {
        if env.loan(l).principal == 0 {
            continue;
        }
        let ix = env.ix_repay(&fx, &anyone.pubkey(), l, &b.pubkey(), 10 * SOL);
        env.ok(&[ix], &anyone, &[]);
        assert_eq!(env.loan(l).status, vouch::LoanStatus::Repaid);
    }
    assert_eq!(env.pool().total_principal, 0);
    assert_eq!(env.market(&fx).total_debt, 0);
    env.fails(&[ix_collect(&admin.pubkey(), 1)], &admin, &[], "TreasuryLast");

    // ---- routed backing to lenders; the creator's own net deposit stays
    let bk0: vouch::Backing = env.account(&backing_pda(&fx.mint));
    let net = bk0.creator_net();
    assert_eq!(net, 5 * SOL);
    let routed = bk0.balance - net;
    assert!(routed >= 3 * SOL, "donation + routed fees (+ treasury interest share)");
    let p0 = env.pool();
    env.ok(&[ix_sweep_backing(&fx.mint)], &anyone, &[]);
    assert_split(&p0, &env.pool(), routed);
    let bk1: vouch::Backing = env.account(&backing_pda(&fx.mint));
    assert_eq!(bk1.balance, net);
    assert_eq!(bk1.spilled_out, bk0.spilled_out + routed);
    env.fails(&[ix_sweep_backing(&fx.mint)], &anyone, &[], "ZeroAmount");
    let ix = ix_req_backing(&fx, &creator.pubkey(), net);
    env.ok(&[ix], &creator, &[]);

    // ---- insurance to lenders, repeatable as creator rewards keep arriving
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let ins = env.lamports(&insurance_pda()) - rent;
    assert!(ins >= 5 * SOL);
    let p0 = env.pool();
    env.ok(&[ix_distribute()], &anyone, &[]);
    assert_split(&p0, &env.pool(), ins);
    assert_eq!(env.lamports(&insurance_pda()), rent);
    env.fails(&[ix_distribute()], &anyone, &[], "ZeroAmount");
    add_lamports(&mut env, &insurance_pda(), SOL);
    env.fails(&[ix_collect(&admin.pubkey(), 1)], &admin, &[], "TreasuryLast");
    let p0 = env.pool();
    env.ok(&[ix_distribute()], &anyone, &[]);
    assert_split(&p0, &env.pool(), SOL);
    env.assert_vault_invariant();

    // ---- treasury last: collectable once debt and insurance are 0
    let tre = env.lamports(&treasury_pda()) - rent;
    assert!(tre > 0);
    let ix = ix_collect(&admin.pubkey(), tre);
    env.ok(&[ix], &admin, &[]);
    assert_eq!(env.lamports(&treasury_pda()), rent);

    // ---- claims: triggered by a third party, paid to the owner, exact floor pro rata
    let available = env.pool().idle_lamports;
    let mut paid = 0u64;
    env.fails(&[ix_claim(0, &lp.w.pubkey())], &anyone, &[], "InsufficientShares");
    let mut got: Vec<(u128, u64)> = Vec::new();
    for (t, who) in [(0u8, &lp.a), (0u8, &lp.b), (1u8, &lp.c), (1u8, &lp.d)] {
        let p = env.pool();
        let owner = who.pubkey();
        let mut sh = position(&env, t, &owner).shares;
        let mut unstake_rent = 0;
        if t == 1 && env.exists(&junstake_pda(&owner)) {
            let u: vouch::JuniorUnstake = env.account(&junstake_pda(&owner));
            sh += u.shares;
            unstake_rent = env.lamports(&junstake_pda(&owner));
        }
        assert!(sh > 0);
        let expect = value_of(&p, t as usize, sh);
        let tr = p.tranches[t as usize];
        assert!(expect as u128 * tr.shares <= sh * tr.assets, "floor: rounding stays in the pool");
        let before = env.lamports(&owner);
        let caller_before = env.lamports(&anyone.pubkey());
        env.ok(&[ix_claim(t, &owner)], &anyone, &[]);
        assert_eq!(env.lamports(&owner), before + expect + unstake_rent, "payout reaches the owner");
        assert!(env.lamports(&anyone.pubkey()) < caller_before, "the caller only pays the fee");
        assert_eq!(position(&env, t, &owner).shares, 0);
        assert!(!env.exists(&junstake_pda(&owner)), "pending unstake folded and closed");
        paid += expect;
        got.push((sh, expect));
        env.assert_vault_invariant();
    }
    // same price per share within a lamport of rounding, per tranche
    for pair in [(got[0], got[1]), (got[2], got[3])] {
        let ((sa, pa), (sb, pb)) = pair;
        assert_ne!(sa, sb, "different sizes");
        let lhs = pa as u128 * sb;
        let rhs = pb as u128 * sa;
        assert!(lhs.abs_diff(rhs) <= sa + sb, "pro rata: {pa}/{sa} vs {pb}/{sb}");
    }

    // B's queued request is still paid exactly once, by the permissionless queue
    let p = env.pool();
    let req_val = value_of(&p, S, b_req);
    let req_rent = env.lamports(&wreq_pda(0));
    let b0 = env.lamports(&lp.b.pubkey());
    let ix = env.ix_process(&[(0, lp.b.pubkey())], 5);
    env.ok(&[ix], &anyone, &[]);
    assert_eq!(env.lamports(&lp.b.pubkey()), b0 + req_val + req_rent);
    paid += req_val;

    // double claims fail; the folded unstake cannot be cancelled back
    env.fails(&[ix_claim(0, &lp.a.pubkey())], &anyone, &[], "InsufficientShares");
    env.fails(&[ix_claim(0, &lp.b.pubkey())], &anyone, &[], "InsufficientShares");
    env.fails(&[ix_claim(1, &lp.d.pubkey())], &anyone, &[], "InsufficientShares");
    let ix = env.ix_cancel_junior(&lp.d.pubkey());
    env.fails(&[ix], &lp.d, &[], "AccountNotInitialized");

    // totals: paid ≤ available; only the dead shares remain, forever
    let p = env.pool();
    assert!(paid <= available);
    assert_eq!(p.idle_lamports, available - paid);
    assert_eq!(p.tranches[S].shares, DEAD_SHARES_LAMPORTS as u128);
    assert_eq!(p.tranches[J].shares, DEAD_SHARES_LAMPORTS as u128);
    assert!(p.tranches[S].assets >= DEAD_SHARES_LAMPORTS as u128);
    assert!(p.tranches[J].assets >= DEAD_SHARES_LAMPORTS as u128);
    assert!(p.idle_lamports as u128 >= p.tranches[S].assets + p.tranches[J].assets - 2, "vault covers the dead shares");
    env.assert_vault_invariant();
}

#[test]
fn listing_refused_in_wind_down() {
    let mut env = Env::new();
    env.initialize();
    let fx = env.load_pump();
    env.create_seller_accounts(&fx);
    enter_wind_down(&mut env);
    let ix = env.ix_list_market(&fx, env.list_args(0));
    let admin = env.admin.insecure_clone();
    env.fails(&[ix], &admin, &[], "WindDown");
}

#[test]
fn zero_debt_wind_down_voids_wiped_junior_and_respects_lp_pause() {
    let mut env = Env::new();
    env.initialize();
    env.open_outside_lp();
    let anyone = env.user(5);
    let a = env.user(50);
    let b = env.user(50);
    let c = env.user(10);
    for (who, t, amt) in [(&a, 0u8, 30 * SOL), (&b, 0, 7 * SOL), (&c, 1, 2 * SOL)] {
        let ix = env.ix_deposit(&who.pubkey(), t, amt);
        env.ok(&[ix], who, &[]);
    }
    env.fails(&[ix_claim(0, &a.pubkey())], &anyone, &[], "NotDistributing");
    // a bad-debt wipe of the junior tranche (as settle_bad_debt leaves it)
    let mut p = env.pool();
    let j = p.tranches[J].assets as u64;
    p.tranches[J] = vouch::Tranche::default();
    p.junior_epoch += 1;
    p.idle_lamports -= j;
    write_pool(&mut env, &p);
    let mut v = env.svm.get_account(&vault_pda()).unwrap();
    v.lamports -= j;
    env.set(vault_pda(), v);

    enter_wind_down(&mut env);
    add_lamports(&mut env, &insurance_pda(), 3 * SOL);
    let p0 = env.pool();
    env.ok(&[ix_distribute()], &anyone, &[]);
    let p1 = env.pool();
    assert_split(&p0, &p1, 3 * SOL);
    assert_eq!(p1.tranches[J].assets, 0, "all to senior when junior has no assets");
    env.fails(&[ix_claim(1, &c.pubkey())], &anyone, &[], "JuniorEpoch");

    // LP_WITHDRAW pause (≤ 24 h) holds claims, then expires
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_LP_WITHDRAW, 0, false);
    env.ok(&[ix], &g, &[]);
    env.fails(&[ix_claim(0, &a.pubkey())], &anyone, &[], "Paused");
    env.warp(LP_PAUSE_MAX_S + 1);
    for who in [&a, &b] {
        let p = env.pool();
        let sh = position(&env, 0, &who.pubkey()).shares;
        let expect = value_of(&p, S, sh);
        let before = env.lamports(&who.pubkey());
        env.ok(&[ix_claim(0, &who.pubkey())], &anyone, &[]);
        assert_eq!(env.lamports(&who.pubkey()), before + expect);
    }
    let p = env.pool();
    assert_eq!(p.tranches[S].shares, DEAD_SHARES_LAMPORTS as u128);
    env.assert_vault_invariant();
}

// ------------------------------------------------------------------ FreshBudget (owner spec 2026-12-14)
fn ix_sweep_fresh() -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::WindDownSweepFresh {}.data(),
        vouch::accounts::WindDownSweepFresh {
            config: config_pda(),
            pool: pool_pda(),
            pool_vault: vault_pda(),
            fresh_budget: fresh_budget_pda(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

fn ix_fresh_treasury(who: &Pubkey, sweep: bool, amount: u64) -> Instruction {
    let data = if sweep { vouch::instruction::SweepToFresh { amount }.data() } else { vouch::instruction::WithdrawFresh { amount }.data() };
    Instruction::new_with_bytes(
        vouch::ID,
        &data,
        vouch::accounts::FreshTreasury {
            authority: *who,
            config: config_pda(),
            pool: pool_pda(),
            treasury: treasury_pda(),
            fresh_budget: fresh_budget_pda(),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

/// The young-coin FreshBudget never strands SOL: in normal operation the admin can return the
/// part above young debt to the treasury (never below it); in wind-down, once debt is 0, anyone
/// sweeps all of it above rent into the lenders' distribution, and the admin can no longer
/// pull it to the treasury.
#[test]
fn fresh_budget_drains_to_treasury_above_young_debt_and_to_lenders_at_wind_down() {
    let mut env = Env::new();
    let fx = env.setup_unlisted();
    let mut args = env.list_args(2);
    args.graduated_at = env.now - HOUR; // a young coin
    let ix = env.ix_list_market(&fx, args);
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    env.fund_fresh(3 * SOL);
    let rent = env.svm.minimum_balance_for_rent_exemption(0);
    let spendable = |env: &Env| env.lamports(&fresh_budget_pda()).saturating_sub(rent);
    fresh(&mut env, &fx);
    let b = env.user(10);
    let c = env.tokens_for_value(&fx, 4 * SOL);
    env.fund_tokens(&fx, &b, c);
    let ix = env.ix_open(&fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    env.ok(&[ix], &b, &[]);
    let loan = loan_pda(&b.pubkey(), &fx.mint, 0);
    assert_eq!(env.pool().young_debt, 2 * SOL);

    // ---- normal operation: only the part above young debt can go back to the treasury
    let free = spendable(&env) - 2 * SOL;
    env.fails(&[ix_fresh_treasury(&admin.pubkey(), false, free + 1)], &admin, &[], "InsufficientLiquidity");
    let t0 = env.lamports(&treasury_pda());
    env.ok(&[ix_fresh_treasury(&admin.pubkey(), false, free / 2)], &admin, &[]);
    assert_eq!(env.lamports(&treasury_pda()), t0 + free / 2);
    assert_eq!(spendable(&env), 2 * SOL + free - free / 2);

    // ---- wind-down: nothing leaves while the young loan is open
    enter_wind_down(&mut env);
    let anyone = env.user(5);
    env.fails(&[ix_sweep_fresh()], &anyone, &[], "NotDistributing");
    env.fails(&[ix_fresh_treasury(&admin.pubkey(), false, 1)], &admin, &[], "WindDown");
    let k = env.keeper.insecure_clone();
    env.fails(&[ix_fresh_treasury(&k.pubkey(), true, 1)], &k, &[], "WindDown");
    // the loan is repaid: young debt and total debt go to 0
    let ix = env.ix_repay(&fx, &b.pubkey(), &loan, &b.pubkey(), 3 * SOL);
    env.ok(&[ix], &b, &[]);
    assert_eq!(env.pool().young_debt, 0);

    // ---- the whole budget above rent goes to the lenders, booked pro rata; repeatable
    let left = spendable(&env);
    assert!(left > 0);
    let p0 = env.pool();
    env.ok(&[ix_sweep_fresh()], &anyone, &[]);
    assert_eq!(env.lamports(&fresh_budget_pda()), rent);
    assert_split(&p0, &env.pool(), left);
    env.next_slot();
    env.fails(&[ix_sweep_fresh()], &anyone, &[], "ZeroAmount");
    // a later top-up (e.g. a stray transfer) is swept too
    add_lamports(&mut env, &fresh_budget_pda(), SOL);
    env.ok(&[ix_sweep_fresh()], &anyone, &[]);
    assert_eq!(env.lamports(&fresh_budget_pda()), rent);
    env.assert_vault_invariant();
}
