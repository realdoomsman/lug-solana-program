//! Program upgrade against populated state (SPEC §6.11, README gap 15).
//!
//! Account layouts freeze at the first deploy (README "Upgrades"). Nothing has been
//! deployed yet, so the baseline is the frozen pre-deploy layout, commit e09c1ae (Flex and
//! Diamond, the loan-level penalty, the Diamond floor and recovery fields), built by
//! scripts/build-test-fixtures.sh into the gitignored fixtures/vouch_e09c1ae.so. It is
//! deployed at `vouch::ID` through the upgradeable loader with `admin` as upgrade authority,
//! populated with every account type (Flex and Diamond loans, a defaulted Diamond loan, a
//! queued withdrawal, a junior unstake, a creator Backing), then upgraded to
//! target/deploy/vouch.so by real BPF-upgradeable-loader instructions (buffer + Write,
//! ExtendProgram, Upgrade) signed by the authority. Every later upgrade must keep it green.
mod adv;
mod common;
use adv::*;
use anchor_lang::prelude::AccountMeta;
use anchor_lang::solana_program::instruction::Instruction;
use anchor_lang::solana_program::{bpf_loader_upgradeable, system_instruction, system_program};
use anchor_lang::{InstructionData, ToAccountMetas};
use common::*;
use solana_signer::Signer;
use vouch::constants::*;
use vouch::state::oracle::ORACLE_LEN;
use vouch::state::POOL_LEN;

type Kp = solana_keypair::Keypair;
type Pk = anchor_lang::prelude::Pubkey;

const BASE_SO: &str = "vouch_e09c1ae.so";
/// DEFAULT_PENALTY_BPS of the baseline (5%); loans opened by it keep it after the upgrade
const BASE_PENALTY_BPS: u16 = 500;
/// MAX_MANIP_K_BPS of the baseline (2.0)
const BASE_MAX_MANIP_K_BPS: u16 = 20_000;
/// UpgradeableLoaderState::size_of_buffer_metadata / size_of_programdata_metadata
const BUFFER_META: usize = 37;
const PROGRAMDATA_META: usize = 45;
const RENT_SYSVAR: Pk = Pk::from_str_const("SysvarRent111111111111111111111111111111111");
const CLOCK_SYSVAR: Pk = Pk::from_str_const("SysvarC1ock11111111111111111111111111111111");

fn set_upgrade_authority(env: &mut Env, auth: &Pk) {
    let pd = programdata_pda();
    let mut acc = env.svm.get_account(&pd).unwrap();
    acc.data[12] = 1;
    acc.data[13..45].copy_from_slice(auth.as_ref());
    env.set(pd, acc);
}

fn loader_ix(data: Vec<u8>, accounts: Vec<AccountMeta>) -> Instruction {
    Instruction { program_id: bpf_loader_upgradeable::ID, accounts, data }
}

/// Upgrade `vouch::ID` to `so` the way a deployer does: write a buffer, grow the
/// programdata account if needed, then `Upgrade` signed by the upgrade authority.
fn loader_upgrade(env: &mut Env, so: &[u8]) {
    let admin = env.admin.insecure_clone();
    let a = admin.pubkey();
    let buffer = Kp::new();
    let space = BUFFER_META + so.len();
    let lamports = env.svm.minimum_balance_for_rent_exemption(space);
    let create = system_instruction::create_account(&a, &buffer.pubkey(), lamports, space as u64, &bpf_loader_upgradeable::ID);
    // InitializeBuffer
    let init = loader_ix(0u32.to_le_bytes().to_vec(), vec![AccountMeta::new(buffer.pubkey(), false), AccountMeta::new_readonly(a, false)]);
    env.ok(&[create, init], &admin, &[&buffer]);
    const CHUNK: usize = 900;
    for (i, chunk) in so.chunks(CHUNK).enumerate() {
        // Write { offset: u32, bytes: Vec<u8> }
        let mut data = 1u32.to_le_bytes().to_vec();
        data.extend_from_slice(&((i * CHUNK) as u32).to_le_bytes());
        data.extend_from_slice(&(chunk.len() as u64).to_le_bytes());
        data.extend_from_slice(chunk);
        let w = loader_ix(data, vec![AccountMeta::new(buffer.pubkey(), false), AccountMeta::new_readonly(a, true)]);
        env.ok(&[w], &admin, &[]);
    }
    let pd = programdata_pda();
    let cur = env.svm.get_account(&pd).unwrap().data.len() - PROGRAMDATA_META;
    if so.len() > cur {
        // ExtendProgram { additional_bytes: u32 } (the loader in litesvm 0.15 / Agave 4.1
        // has no ExtendProgramChecked)
        let mut data = 6u32.to_le_bytes().to_vec();
        data.extend_from_slice(&((so.len() - cur) as u32).to_le_bytes());
        let ext = loader_ix(
            data,
            vec![
                AccountMeta::new(pd, false),
                AccountMeta::new(vouch::ID, false),
                AccountMeta::new_readonly(system_program::ID, false),
                AccountMeta::new(a, true),
            ],
        );
        env.ok(&[ext], &admin, &[]);
        env.next_slot();
    }
    // Upgrade
    let up = loader_ix(
        3u32.to_le_bytes().to_vec(),
        vec![
            AccountMeta::new(pd, false),
            AccountMeta::new(vouch::ID, false),
            AccountMeta::new(buffer.pubkey(), false),
            AccountMeta::new(a, false),
            AccountMeta::new_readonly(RENT_SYSVAR, false),
            AccountMeta::new_readonly(CLOCK_SYSVAR, false),
            AccountMeta::new_readonly(a, true),
        ],
    );
    env.ok(&[up], &admin, &[]);
    assert!(!env.exists(&buffer.pubkey()), "Upgrade drains the buffer");
    env.next_slot();
    let acc = env.svm.get_account(&pd).unwrap();
    assert_eq!(&acc.data[PROGRAMDATA_META..PROGRAMDATA_META + so.len()], so, "programdata holds the new ELF");
    assert!(acc.data[PROGRAMDATA_META + so.len()..].iter().all(|b| *b == 0));
    assert_eq!((acc.data[12], &acc.data[13..45]), (1, a.as_ref()), "authority still Some(admin)");
}

/// init_backing; the pool's coin_creator stands in for the coin's creator (L-1).
fn ix_init_backing(env: &mut Env, fx: &Fx, creator: &Pk) -> Instruction {
    let mut p = env.svm.get_account(&fx.pool).unwrap();
    p.data[211..243].copy_from_slice(creator.as_ref());
    env.set(fx.pool, p);
    let sharing = Pk::find_program_address(&[b"sharing-config", fx.mint.as_ref()], &PUMP_FEES).0;
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::InitBacking {}.data(),
        vouch::accounts::InitBacking {
            creator: *creator,
            config: config_pda(),
            market: market_pda(&fx.mint),
            amm_pool: fx.pool,
            sharing_config: sharing,
            backing: backing_pda(&fx.mint),
            fee_sink: fee_sink_pda(&fx.mint),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

fn ix_deposit_backing(fx: &Fx, who: &Pk, lamports: u64) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::DepositBacking { lamports }.data(),
        vouch::accounts::DepositBacking { depositor: *who, backing: backing_pda(&fx.mint), system_program: system_program::ID }
            .to_account_metas(None),
    )
}

/// The Pool in either layout: an account written by the baseline (before `migrate_pool`)
/// reads with the appended FreshBudget fields at zero.
fn pool_any(env: &Env) -> vouch::Pool {
    let mut d = env.svm.get_account(&pool_pda()).unwrap().data;
    d.resize(POOL_LEN, 0);
    anchor_lang::AccountDeserialize::try_deserialize(&mut &d[..]).unwrap()
}

/// Write `p` back in the account's own layout (a baseline Pool drops the appended fields).
fn write_pool(env: &mut Env, p: &vouch::Pool) {
    let mut acc = env.svm.get_account(&pool_pda()).unwrap();
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(p, &mut data).unwrap();
    let n = acc.data.len();
    acc.data.copy_from_slice(&data[..n]);
    env.set(pool_pda(), acc);
}

/// Move `lamports` of idle liquidity out of the vault as if lent (+) or back (−).
fn emulate_lent(env: &mut Env, lamports: i64) {
    let mut p = pool_any(env);
    p.idle_lamports = (p.idle_lamports as i64 - lamports) as u64;
    p.total_principal = (p.total_principal as i128 + lamports as i128) as u128;
    write_pool(env, &p);
    let mut v = env.svm.get_account(&vault_pda()).unwrap();
    v.lamports = (v.lamports as i64 - lamports) as u64;
    env.set(vault_pda(), v);
}

fn ix_migrate_pool(payer: &Pk) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::MigratePool {}.data(),
        vouch::accounts::MigratePool { payer: *payer, pool: pool_pda(), system_program: system_program::ID }.to_account_metas(None),
    )
}

fn ix_migrate_market(payer: &Pk, market: &Pk) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::MigrateMarket {}.data(),
        vouch::accounts::MigrateMarket { payer: *payer, market: *market, system_program: system_program::ID }.to_account_metas(None),
    )
}

/// `Env::open_outside_lp` on a baseline Pool (`Env::params` reads the current layout).
fn open_outside_lp_base(env: &mut Env) {
    let p = pool_any(env);
    let c: vouch::Config = env.account(&config_pda());
    let a = vouch::ParamsArgs {
        lender_share_bps: p.lender_share_bps,
        insurance_share_bps: p.insurance_share_bps,
        treasury_share_bps: p.treasury_share_bps,
        rate: p.rate,
        util_cap_bps: p.util_cap_bps,
        junior_min_bps: p.junior_min_bps,
        junior_weight_bps: p.junior_weight_bps,
        origination_bps: c.origination_bps,
        penalty_bps: c.penalty_bps,
        max_loan: c.max_loan,
        max_book: c.max_book,
        outside_lp_enabled: true,
        team_registry_hash: c.team_registry_hash,
    };
    let ix = env.ix_set_params(a, &env.admin.pubkey());
    let admin = env.admin.insecure_clone();
    env.ok(&[ix], &admin, &[]);
}

/// `Env::ix_withdraw_senior` with the queue tail read from a Pool in either layout.
fn ix_withdraw_senior_base(env: &Env, owner: &Pk, shares: u128) -> Instruction {
    Instruction::new_with_bytes(
        vouch::ID,
        &vouch::instruction::WithdrawSenior { shares }.data(),
        vouch::accounts::WithdrawSenior {
            owner: *owner,
            config: config_pda(),
            pool: pool_pda(),
            pool_vault: vault_pda(),
            position: lender_pda(0, owner),
            request: wreq_pda(pool_any(env).queue.tail_seq),
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

struct Pop {
    fx: Fx,
    lp: Kp,
    lp2: Kp,
    creator: Kp,
    b1: Kp,
    loan1: Pk,
    b2: Kp,
    loan2: Pk,
    /// a running 7-day Diamond loan and a defaulted 1-day one
    db: Kp,
    dloan: Pk,
    xb: Kp,
    xloan: Pk,
}

/// Flex loan open on the baseline: 2 SOL against ~10 SOL of collateral. The baseline's
/// `open_loan` has no `fresh_budget` account (it sits before `token_program` now).
fn open_flex(env: &mut Env, fx: &Fx) -> (Kp, Pk) {
    env.warp(20);
    env.crank(fx);
    env.next_slot();
    let b = env.user(10);
    let c = env.tokens_for_value(fx, 10 * SOL);
    env.fund_tokens(fx, &b, c);
    let mut ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, 2 * SOL, 7);
    ix.accounts.retain(|m| m.pubkey != fresh_budget_pda());
    env.ok(&[ix], &b, &[]);
    (b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0))
}

/// Deploy the baseline program and populate every account type with it.
fn populate_base() -> (Env, Pop) {
    let mut env = Env::new();
    env.svm.add_program(vouch::ID, &fixture_so(BASE_SO)).unwrap();
    let admin = env.admin.insecure_clone();
    set_upgrade_authority(&mut env, &admin.pubkey());
    env.next_slot();

    env.initialize();
    open_outside_lp_base(&mut env);
    let fx = env.load_pump();
    let lp = env.user(5_000);
    for (t, amt) in [(0u8, 3_000 * SOL), (1, 1_000 * SOL)] {
        let ix = env.ix_deposit(&lp.pubkey(), t, amt);
        env.ok(&[ix], &lp, &[]);
    }
    let lp2 = env.user(100);
    let ix = env.ix_deposit(&lp2.pubkey(), 0, 50 * SOL);
    env.ok(&[ix], &lp2, &[]);
    let ins = insurance_pda();
    let mut acc = env.svm.get_account(&ins).unwrap();
    acc.lamports += 100 * SOL;
    env.set(ins, acc);
    env.create_seller_accounts(&fx);
    let ix = env.ix_list_market(&fx, env.list_args(0));
    env.ok(&[ix], &admin, &[]);
    // as setup_market at the baseline's k ceiling (2.0; now 0.8, R9-I1): loans sized for the
    // §3.7 caps, not the listing k·f_a·R. The stored k survives the upgrade as it is.
    env.set_manip_k(&fx, BASE_MAX_MANIP_K_BPS);
    let creator = env.user(100);
    let ix = ix_init_backing(&mut env, &fx, &creator.pubkey());
    env.ok(&[ix], &creator, &[]);
    let ix = ix_deposit_backing(&fx, &creator.pubkey(), 20 * SOL);
    env.ok(&[ix], &creator, &[]);
    env.enable_diamond(&fx);
    // seasoning + TWAP30
    env.warp(72 * HOUR); // the old seasoning span keeps this suite's clocks; no wait is required now
    env.crank(&fx);
    env.crank_for(&fx, 35 * 60);
    let (b1, loan1) = open_flex(&mut env, &fx);
    let (b2, loan2) = open_flex(&mut env, &fx);
    // loan 1 carries an armed take-profit rule (it reads the oracle ring)
    let mut r = vouch::ProtectionArgs::default();
    r.tp = vouch::PriceRule { armed: true, trigger_q64: 1, sell_bps: 1_000, persist_s: 60 };
    let ix = env.ix_set_protection(&fx, &b1.pubkey(), &loan1, r);
    env.ok(&[ix], &b1, &[]);
    // Diamond: a 1-day loan that defaults, then (an hour later) a running 7-day loan
    let (xb, xloan) = env.open_diamond(&fx, 20 * SOL, 4 * SOL, 1);
    env.crank_for(&fx, 3_600);
    env.next_slot();
    let (db, dloan) = env.open_diamond(&fx, 20 * SOL, 4 * SOL, 7);
    env.warp(env.dloan(&xloan).term_end + DIAMOND_GRACE_S - env.now + 1);
    let ix = env.ix_mark_default(&xloan);
    env.ok(&[ix], &lp, &[]);
    env.crank_for(&fx, 35 * 60);
    // a queued senior withdrawal (liquidity short while it is requested, as in fifo_queue_pays_in_order)
    let short = pool_any(&env).idle_lamports as i64 - 10 * SOL as i64;
    emulate_lent(&mut env, short);
    let shares = env.account::<vouch::LenderPosition>(&lender_pda(0, &lp2.pubkey())).shares;
    let ix = ix_withdraw_senior_base(&env, &lp2.pubkey(), shares);
    env.ok(&[ix], &lp2, &[]);
    emulate_lent(&mut env, -short);
    // let the baseline program itself write the Pool last
    let ix = env.ix_deposit(&lp.pubkey(), 0, SOL);
    env.ok(&[ix], &lp, &[]);
    assert_eq!(pool_any(&env).queue.tail_seq, 1, "request queued");
    // a junior unstake in cooldown
    let ix = env.ix_request_junior(&lp.pubkey(), 100 * SOL as u128);
    env.ok(&[ix], &lp, &[]);
    // the baseline layout: Pool and Market read by the current types only after migration
    assert_eq!(env.svm.get_account(&pool_pda()).unwrap().data.len(), vouch::state::POOL_V1_LEN);
    assert_eq!(env.svm.get_account(&market_pda(&fx.mint)).unwrap().data.len(), vouch::state::MARKET_V1_LEN);
    (env, Pop { fx, lp, lp2, creator, b1, loan1, b2, loan2, db, dloan, xb, xloan })
}

fn program_accounts(env: &Env, p: &Pop) -> Vec<Pk> {
    let market = market_pda(&p.fx.mint);
    let mut keys = vec![
        config_pda(),
        pool_pda(),
        market,
        oracle_pda(&market),
        diamond_pda(&market),
        diamond_book_pda(),
        p.loan1,
        p.loan2,
        p.dloan,
        p.xloan,
        lender_pda(0, &p.lp.pubkey()),
        lender_pda(1, &p.lp.pubkey()),
        lender_pda(0, &p.lp2.pubkey()),
        wreq_pda(0),
        junstake_pda(&p.lp.pubkey()),
        backing_pda(&p.fx.mint),
        vault_pda(),
        insurance_pda(),
        treasury_pda(),
        env.loan(&p.loan1).vault,
        env.loan(&p.loan2).vault,
        env.dloan(&p.dloan).vault,
        env.dloan(&p.xloan).vault,
    ];
    for b in [&p.b1, &p.b2, &p.db, &p.xb] {
        keys.push(lock_pda(&market, &b.pubkey()));
        keys.push(borrower_pda(&b.pubkey()));
    }
    keys
}

#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "the e09c1ae baseline binary has the mainnet gates")]
fn upgrade_from_the_frozen_layout_keeps_populated_state_working() {
    let (mut env, p) = populate_base();
    let fx = &p.fx;
    let market = market_pda(&fx.mint);
    let keys = program_accounts(&env, &p);
    let before = snap(&env, &keys);

    loader_upgrade(&mut env, program_so());
    let admin = env.admin.insecure_clone();
    let k = env.keeper.insecure_clone();
    // the upgrade itself touches no program state
    before.assert_unchanged(&env, &admin.pubkey(), u64::MAX, "upgrade");

    // (o) Pool and Market in the baseline layout: every instruction that loads them is refused
    // with AccountDidNotDeserialize and moves nothing, until `migrate_pool`/`migrate_market`
    let shares2 = env.account::<vouch::LenderPosition>(&lender_pda(0, &p.lp.pubkey())).shares;
    let refused: Vec<(&str, Instruction, &Kp)> = vec![
        ("crank_prices", env.ix_crank(fx), &k),
        ("deposit", env.ix_deposit(&p.lp.pubkey(), 0, SOL), &p.lp),
        ("withdraw_senior", ix_withdraw_senior_base(&env, &p.lp.pubkey(), shares2 / 10), &p.lp),
        ("repay", env.ix_repay(fx, &p.b1.pubkey(), &p.loan1, &p.b1.pubkey(), SOL / 2), &p.b1),
        ("flag_liquidatable", env.ix_flag(fx, &p.loan2), &k),
        ("liquidate", env.ix_liquidate(fx, &k.pubkey(), &p.loan2, &p.b2.pubkey()), &k),
    ];
    for (what, ix, payer) in refused {
        let e = env.send(&[ix_cu(400_000), ix], payer, &[]).unwrap_err();
        assert_eq!(err_label(&e), "AccountDidNotDeserialize", "{what}: {e}");
        env.next_slot();
    }
    before.assert_unchanged(&env, &k.pubkey(), 0, "refused on the baseline layout");

    // migrate: permissionless, the payer funds the extra rent; only the appended bytes change
    let payer = env.user(1);
    let (pool_v1, market_v1) = (env.svm.get_account(&pool_pda()).unwrap().data, env.svm.get_account(&market).unwrap().data);
    // a Market migration refuses any other account (discriminator), and Pool's seeds bind it
    let e = env.send(&[ix_migrate_market(&payer.pubkey(), &config_pda())], &payer, &[]).unwrap_err();
    assert_eq!(err_label(&e), "BadAddress", "{e}");
    let mut ix = ix_migrate_pool(&payer.pubkey());
    ix.accounts[1].pubkey = market;
    let e = env.send(&[ix], &payer, &[]).unwrap_err();
    assert_eq!(err_label(&e), "ConstraintSeeds", "{e}");
    env.ok(&[ix_migrate_pool(&payer.pubkey()), ix_migrate_market(&payer.pubkey(), &market)], &payer, &[]);
    let (pool_v2, market_v2) = (env.svm.get_account(&pool_pda()).unwrap().data, env.svm.get_account(&market).unwrap().data);
    assert_eq!((pool_v2.len(), market_v2.len()), (vouch::state::POOL_LEN, vouch::state::MARKET_LEN));
    assert_eq!(pool_v2[..pool_v1.len()], pool_v1[..], "Pool v1 bytes untouched");
    assert_eq!(market_v2[..market_v1.len()], market_v1[..], "Market v1 bytes untouched");
    let pool = env.pool();
    let fresh_bump = Pk::find_program_address(&[SEED_FRESH_BUDGET, pool_pda().as_ref()], &vouch::ID).1;
    assert_eq!((pool.young_debt, pool.fresh_bump, pool.fresh_sweep_bps, pool.fresh_last_sweep_ts), (0, fresh_bump, 0, 0));
    let m: vouch::Market = env.account(&market);
    let backing_bump = Pk::find_program_address(&[SEED_BACKING, fx.mint.as_ref()], &vouch::ID).1;
    let diamond_bump = Pk::find_program_address(&[SEED_DIAMOND, market.as_ref()], &vouch::ID).1;
    assert_eq!((m.backing_bump, m.diamond_bump), (backing_bump, diamond_bump));
    for a in [pool_pda(), market] {
        let acc = env.svm.get_account(&a).unwrap();
        assert!(acc.lamports >= env.svm.minimum_balance_for_rent_exemption(acc.data.len()), "rent-exempt after growing");
    }
    // idempotent: a second run is a no-op
    env.next_slot();
    let migrated = snap(&env, &[pool_pda(), market]);
    env.ok(&[ix_migrate_pool(&payer.pubkey()), ix_migrate_market(&payer.pubkey(), &market)], &payer, &[]);
    migrated.assert_unchanged(&env, &payer.pubkey(), 0, "second migration");

    // (i) every account deserializes with the new types
    let cfg: vouch::Config = env.account(&config_pda());
    assert_eq!(cfg.admin, admin.pubkey());
    assert_eq!((pool.queue.head_seq, pool.queue.tail_seq), (0, 1));
    assert_eq!(m.mint, fx.mint);
    assert!(m.has_backing);
    assert_eq!(env.svm.get_account(&oracle_pda(&market)).unwrap().data.len(), ORACLE_LEN);
    let (l1, l2): (vouch::Loan, vouch::Loan) = (env.loan(&p.loan1), env.loan(&p.loan2));
    assert_eq!((l1.principal, l2.principal), (2 * SOL, 2 * SOL));
    // a loan keeps the penalty it was opened with (the baseline's 5% default)
    assert_eq!((l1.penalty_bps, l2.penalty_bps), (BASE_PENALTY_BPS, BASE_PENALTY_BPS));
    assert!(l1.protection.tp.armed);
    let (d, x) = (env.dloan(&p.dloan), env.dloan(&p.xloan));
    assert_eq!((d.status, x.status), (vouch::DiamondStatus::Active, vouch::DiamondStatus::Defaulted));
    assert_eq!(x.fee_lender_booked, x.fee_lender, "fee earned at the default");
    let dm = env.dmarket(fx);
    assert!(dm.enabled);
    assert_eq!(dm.debt, 8 * SOL);
    assert_eq!(env.dbook().principal, 8 * SOL);
    for b in [&p.b1, &p.b2, &p.db, &p.xb] {
        let _: vouch::LoanLock = env.account(&lock_pda(&market, &b.pubkey()));
        let _: vouch::Borrower = env.account(&borrower_pda(&b.pubkey()));
    }
    for (t, o) in [(0u8, &p.lp), (1, &p.lp), (0, &p.lp2)] {
        let pos: vouch::LenderPosition = env.account(&lender_pda(t, &o.pubkey()));
        assert_eq!(pos.owner, o.pubkey());
    }
    let wr: vouch::WithdrawRequest = env.account(&wreq_pda(0));
    assert_eq!((wr.seq, wr.owner), (0, p.lp2.pubkey()));
    let ju: vouch::JuniorUnstake = env.account(&junstake_pda(&p.lp.pubkey()));
    assert_eq!(ju.shares, 100 * SOL as u128);
    let bk: vouch::Backing = env.account(&backing_pda(&fx.mint));
    // 20 SOL deposited plus the treasury share of the Diamond fees (routed to the Backing)
    assert!(bk.balance >= 20 * SOL && bk.balance < 20 * SOL + SOL / 100, "{}", bk.balance);
    env.assert_mixed_invariants(fx, &[p.loan1, p.loan2], &[p.dloan, p.xloan]);

    // R9-I1: the market keeps the baseline's stored k = 2.0 through the upgrade, and it is read
    // as the ceiling 0.8. The two ≈ 10 SOL Flex bags (≈ 20 SOL of spot value) fit the Flex
    // collateral bound at k = 2.0 (≈ 29 SOL) but not at 0.8 (≈ 11.5 SOL): a new borrow, even
    // the smallest, is refused
    let od = env.svm.get_account(&oracle_pda(&market)).unwrap().data;
    let o: vouch::state::Oracle = anchor_lang::__private::bytemuck::pod_read_unaligned(&od[8..ORACLE_LEN]);
    assert_eq!(o.manip_k_bps, BASE_MAX_MANIP_K_BPS, "the stored k is unchanged by the upgrade");
    env.crank(fx);
    env.next_slot();
    let nb = env.user(10);
    let cn = env.tokens_for_value(fx, SOL / 10);
    env.fund_tokens(fx, &nb, cn);
    let ix = env.ix_open(fx, &nb.pubkey(), &nb.pubkey(), 0, cn, MIN_PRINCIPAL, 7);
    env.fails(&[ix], &nb, &[], "ManipulationCap");

    // (ii) every flow keeps working on the upgraded program
    env.crank(fx);
    env.keeper_samples(fx);
    // Diamond: the defaulted loan's slices repay it (the sale window is sized at k = 0.8, so
    // it can take more than one) and return the rest; the running loan repays (no grace used)
    // and both close with every unsold token back
    for n in 0.. {
        assert!(n < 10, "the default sale did not finish");
        let ix = env.ix_sell_slice(fx, &k.pubkey(), &p.xloan, &p.xb.pubkey());
        env.ok(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[]);
        if env.dloan(&p.xloan).status == vouch::DiamondStatus::Repaid {
            break;
        }
        env.warp(DIAMOND_SLICE_SPACING_S);
        env.crank(fx);
        env.keeper_samples(fx);
    }
    let ix = env.ix_repay_diamond(fx, &p.db.pubkey(), &p.dloan, &p.db.pubkey(), u64::MAX);
    env.ok(&[ix], &p.db, &[]);
    for (b, l) in [(&p.db, &p.dloan), (&p.xb, &p.xloan)] {
        let ix = env.ix_close_diamond(fx, &b.pubkey(), &b.pubkey(), l);
        env.ok(&[ix], b, &[]);
    }
    assert_eq!(env.dbook().principal, 0);
    // Flex: repay; add_collateral reads the clamped k too: the ≈ 20 SOL book is over the
    // bound at 0.8 (not at 2.0) and loan 1 is far below LTV0, so a top-up is refused and
    // changes nothing
    let ix = env.ix_repay(fx, &p.b1.pubkey(), &p.loan1, &p.b1.pubkey(), SOL / 2);
    env.ok(&[ix], &p.b1, &[]);
    let add = env.tokens_for_value(fx, SOL);
    env.set_token_amount(&vouch::pump::ata(&p.b1.pubkey(), &fx.mint, &fx.mint_owner), add);
    let c1 = env.loan(&p.loan1).collateral;
    let ix = env.ix_add_collateral(fx, &p.b1.pubkey(), &p.loan1, add);
    env.fails(&[ix], &p.b1, &[], "ManipulationCap");
    assert_eq!(env.loan(&p.loan1).collateral, c1);
    // backing and junior unstake remain usable
    let bk0 = env.account::<vouch::Backing>(&backing_pda(&fx.mint)).balance;
    let ix = ix_deposit_backing(fx, &p.creator.pubkey(), SOL);
    env.ok(&[ix], &p.creator, &[]);
    assert_eq!(env.account::<vouch::Backing>(&backing_pda(&fx.mint)).balance, bk0 + SOL);
    let ix = env.ix_cancel_junior(&p.lp.pubkey());
    env.ok(&[ix], &p.lp, &[]);
    assert!(!env.exists(&junstake_pda(&p.lp.pubkey())));
    // a crash, dense keeper cranks (confirmation ring), HARD liquidation of loan 2
    env.move_price(fx, 30, 100);
    env.crank_dense(fx, 130);
    let ix = env.ix_flag(fx, &p.loan2);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    assert_eq!(env.loan(&p.loan2).breach_kind, vouch::BreachKind::Hard);
    let ix = env.ix_liquidate(fx, &k.pubkey(), &p.loan2, &p.b2.pubkey());
    env.ok(&[ix_cu(400_000), ix], &k, &[]);
    // at the default manipulation cap the sale-time window (H-2) can clamp the HARD
    // sale; then the loan is cured (breach cleared) rather than repaid
    let l2 = env.loan(&p.loan2);
    assert!(
        l2.status == vouch::LoanStatus::Repaid || l2.breach_since == 0,
        "HARD sale neither repaid nor cured the loan: {:?}",
        l2.status
    );
    env.assert_vault_invariant();
    env.assert_collateral_invariant(fx, &[p.loan1, p.loan2]);
    env.assert_seller_clean(fx);
    // the queued request is paid, then an instant senior withdrawal
    let lp2_0 = env.lamports(&p.lp2.pubkey());
    let anyone = env.user(1);
    let ix = env.ix_process(&[(0, p.lp2.pubkey())], 4);
    env.ok(&[ix], &anyone, &[]);
    assert!(env.lamports(&p.lp2.pubkey()) >= lp2_0 + 49 * SOL);
    assert_eq!(env.pool().queue.head_seq, 1);
    assert!(!env.exists(&wreq_pda(0)));
    let lp0 = env.lamports(&p.lp.pubkey());
    let ix = env.ix_withdraw_senior(&p.lp.pubkey(), 100 * SOL as u128);
    env.ok(&[ix], &p.lp, &[]);
    assert!(env.lamports(&p.lp.pubkey()) > lp0 + 99 * SOL, "instant withdrawal");
    assert_eq!(env.pool().queue.tail_seq, 1, "not queued");
    // full repay and close both Flex loans
    let ix = env.ix_repay(fx, &p.b1.pubkey(), &p.loan1, &p.b1.pubkey(), u64::MAX);
    env.ok(&[ix], &p.b1, &[]);
    if env.loan(&p.loan2).status != vouch::LoanStatus::Repaid {
        let ix = env.ix_repay(fx, &p.b2.pubkey(), &p.loan2, &p.b2.pubkey(), u64::MAX);
        env.ok(&[ix], &p.b2, &[]);
    }
    for (b, l) in [(&p.b1, &p.loan1), (&p.b2, &p.loan2)] {
        let ix = env.ix_close(fx, &b.pubkey(), l, &b.pubkey());
        env.ok(&[ix], b, &[]);
    }
    assert_eq!(env.market(fx).total_collateral, 0);
    env.assert_vault_invariant();
    env.assert_seller_clean(fx);

    // (iii) migrate_oracle refuses an oracle that already has the current layout
    let payer = env.user(1);
    let oracle = oracle_pda(&market);
    let o_now = env.svm.get_account(&oracle).unwrap().data;
    let ix = env.ix_migrate_oracle(fx, &payer.pubkey());
    let e = env.send(&[ix], &payer, &[]).unwrap_err();
    assert_eq!(err_label(&e), "BadAddress", "{e}");
    for (what, sub) in [("market account", market), ("pool account", pool_pda()), ("config account", config_pda())] {
        let ix = swap(&env.ix_migrate_oracle(fx, &payer.pubkey()), &oracle, &sub);
        let e = env.send(&[ix], &payer, &[]).unwrap_err();
        assert_eq!(err_label(&e), "ConstraintSeeds", "{what}: {e}");
    }
    assert_eq!(env.svm.get_account(&oracle).unwrap().data, o_now, "oracle untouched by the refused migrations");
}

// ===================================================================================== Limits
/// The binary deployed on mainnet at `vouch::ID` (release bda5988,
/// ops/mainnet/rollback/bda5988/ARTIFACT.md), copied into the gitignored fixtures by
/// `scripts/build-test-fixtures.sh mainnet`, which checks its SHA-256 (18031ce5…7634).
const MAINNET_SO: &str = "vouch_bda5988.so";
const MAINNET_SO_LEN: usize = 1_672_360;

/// The Limits upgrade over state written by the mainnet release: no account changes size or
/// moves, the launch limits hold until `set_limits`, then a raised equity share opens a loan
/// above the old per-coin cap, and repay, liquidation and the guardian pause keep working.
#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "the mainnet binary has the mainnet gates")]
fn upgrade_from_the_mainnet_release_adds_limits_without_migration() {
    let so = fixture_so(MAINNET_SO);
    assert_eq!(so.len(), MAINNET_SO_LEN, "{MAINNET_SO} is not the mainnet release binary");
    let mut env = Env::new();
    env.svm.add_program(vouch::ID, &so).unwrap();
    let admin = env.admin.insecure_clone();
    set_upgrade_authority(&mut env, &admin.pubkey());
    env.next_slot();

    // populate on the mainnet binary: 100 SOL of LP capital, so the 7.5% equity share (7.5 SOL)
    // binds below k·f_a·R (≈ 9.5 SOL at the k ceiling)
    env.initialize();
    env.open_outside_lp();
    let fx = env.load_pump();
    let lp = env.user(200);
    for (t, amt) in [(0u8, 60 * SOL), (1, 40 * SOL)] {
        let ix = env.ix_deposit(&lp.pubkey(), t, amt);
        env.ok(&[ix], &lp, &[]);
    }
    let ins = insurance_pda();
    let mut acc = env.svm.get_account(&ins).unwrap();
    acc.lamports += 100 * SOL;
    env.set(ins, acc);
    env.create_seller_accounts(&fx);
    let ix = env.ix_list_market(&fx, env.list_args(2));
    env.ok(&[ix], &admin, &[]);
    env.set_manip_k(&fx, MAX_MANIP_K_BPS);
    env.warp(72 * HOUR);
    env.crank(&fx);
    env.crank_for(&fx, 35 * 60);
    let fx = &fx;
    let market = market_pda(&fx.mint);
    // two loans at the old per-loan ceiling (25% of 7.5 SOL), an hour apart (growth window);
    // the ix carries `limits` last, which the mainnet program ignores
    let mut loans = vec![];
    for _ in 0..2 {
        env.warp(20);
        env.crank(fx);
        env.next_slot();
        let b = env.user(10);
        // the market's Flex collateral stays under k·f_a·R/LTV0 (≈ 11.5 SOL of spot value)
        let c = env.tokens_for_value(fx, 3 * SOL);
        env.fund_tokens(fx, &b, c);
        let ix = env.ix_open(fx, &b.pubkey(), &b.pubkey(), 0, c, 3 * SOL / 2, 7);
        env.ok(&[ix], &b, &[]);
        loans.push((b.insecure_clone(), loan_pda(&b.pubkey(), &fx.mint, 0)));
        env.warp(HOUR);
    }
    let old_cap = env.market(fx).debt_cap;
    let equity = env.pool().total_assets();
    assert_eq!(old_cap, (equity * 750 / BPS as u128) as u64, "the equity share binds on the mainnet binary");
    let keys = [config_pda(), pool_pda(), market, oracle_pda(&market), loans[0].1, loans[1].1, vault_pda(), insurance_pda(), treasury_pda()];
    let lens: Vec<usize> = keys.iter().map(|k| env.svm.get_account(k).unwrap().data.len()).collect();
    let before = snap(&env, &keys);

    loader_upgrade(&mut env, program_so());
    before.assert_unchanged(&env, &admin.pubkey(), u64::MAX, "upgrade");
    // same layouts: nothing to migrate, every account reads with the new types
    assert_eq!(lens, keys.iter().map(|k| env.svm.get_account(k).unwrap().data.len()).collect::<Vec<_>>());
    assert_eq!(env.svm.get_account(&pool_pda()).unwrap().data.len(), POOL_LEN);
    assert_eq!(env.svm.get_account(&market).unwrap().data.len(), vouch::state::MARKET_LEN);
    let cfg: vouch::Config = env.account(&config_pda());
    assert_eq!(cfg.admin, admin.pubkey());
    let _: vouch::Pool = env.account(&pool_pda());
    let _: vouch::Market = env.account(&market);
    for (_, l) in &loans {
        assert_eq!(env.loan(l).principal, 3 * SOL / 2);
    }
    assert!(!env.exists(&limits_pda()));

    // the launch limits until set_limits: 2 SOL is above the old per-loan share
    let k = env.keeper.insecure_clone();
    env.crank(fx);
    env.next_slot();
    let nb = env.user(10);
    let cn = env.tokens_for_value(fx, 3 * SOL);
    env.fund_tokens(fx, &nb, cn);
    let ix = env.ix_open(fx, &nb.pubkey(), &nb.pubkey(), 0, cn, 2 * SOL, 7);
    env.fails(&[ix], &nb, &[], "LoanCap");
    // an un-updated client (no `limits` account) is refused
    let mut ix = env.ix_open(fx, &nb.pubkey(), &nb.pubkey(), 0, cn, SOL, 7);
    ix.accounts.pop();
    env.fails(&[ix], &nb, &[], "AccountNotEnoughKeys");
    // guardian pause and unpause of borrows
    let g = env.guardian.insecure_clone();
    let ix = env.ix_set_pause(&g.pubkey(), PAUSE_BORROW, 0, false);
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_open(fx, &nb.pubkey(), &nb.pubkey(), 0, cn, SOL, 7);
    env.fails(&[ix], &nb, &[], "Paused");
    let ix = env.ix_set_pause(&g.pubkey(), 0, PAUSE_BORROW, false);
    env.ok(&[ix], &g, &[]);

    // set_limits: 15% equity share, 1% R start → a loan above the old cap opens
    let mut a = Env::default_limits();
    a.token_cap_equity_bps = 1_500;
    a.cap_start_r_bps = 100;
    env.set_limits(a);
    env.next_slot();
    let ix = env.ix_open(fx, &nb.pubkey(), &nb.pubkey(), 0, cn, 2 * SOL, 7);
    env.ok(&[ix], &nb, &[]);
    let m = env.market(fx);
    assert!(m.debt_cap > old_cap, "cap {} not above the old {old_cap}", m.debt_cap);
    assert_eq!(m.total_debt, 5 * SOL);

    // repay and a HARD liquidation on the upgraded program
    let (b0, l0) = &loans[0];
    let ix = env.ix_repay(fx, &b0.pubkey(), l0, &b0.pubkey(), u64::MAX);
    env.ok(&[ix], b0, &[]);
    assert_eq!(env.loan(l0).status, vouch::LoanStatus::Repaid);
    let (b1, l1) = &loans[1];
    env.move_price(fx, 30, 100);
    env.crank_dense(fx, 130);
    let ix = env.ix_flag(fx, l1);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    assert_eq!(env.loan(l1).breach_kind, vouch::BreachKind::Hard);
    let ix = env.ix_liquidate(fx, &k.pubkey(), l1, &b1.pubkey());
    env.ok(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[]);
    // −70% leaves 3 SOL of collateral worth ≈ 0.9 SOL against 1.5 SOL: the whole bag is sold and the
    // shortfall written off through the §6.10 waterfall (or, clamped by the sale window, cured)
    let l = env.loan(l1);
    assert!(
        matches!(l.status, vouch::LoanStatus::Repaid | vouch::LoanStatus::BadDebt) || l.breach_since == 0,
        "HARD sale neither closed nor cured the loan: {:?}",
        l.status
    );
    if l.status == vouch::LoanStatus::BadDebt {
        assert_eq!((l.collateral, l.principal), (0, 0));
        assert!(env.pool().bad_debt_total > 0);
    }
    env.assert_vault_invariant();
    env.assert_seller_clean(fx);
}
