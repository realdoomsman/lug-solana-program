//! Slice 2: listing gates on a real mainnet PumpSwap pool (canonical
//! derivation, Token-2022 allowlist, authorities, mayhem/cashback, R gate,
//! seller accounts), oracle cranks, tighten-only roles, admin raise limits.
mod common;
use common::*;
use solana_account::Account;
use solana_signer::Signer;
use vouch::constants::*;

fn pre_list(env: &mut Env) -> Fx {
    env.initialize();
    let fx = env.load_pump();
    env.create_seller_accounts(&fx);
    fx
}

fn try_list(env: &mut Env, fx: &Fx) -> Result<(), String> {
    let ix = env.ix_list_market(fx, env.list_args(0));
    let admin = env.admin.insecure_clone();
    env.send(&[ix], &admin, &[]).map(|_| ())
}

fn edit(env: &mut Env, k: &Pubkey, f: impl FnOnce(&mut Account)) {
    let mut a = env.svm.get_account(k).unwrap();
    f(&mut a);
    env.set(*k, a);
}

use anchor_lang::prelude::{AccountMeta, Pubkey};

/// InternalReview M-5: with loans open, admin `raise_market` cannot lower LT/LT_full
/// or change the tier (which would make live loans instantly liquidatable).
#[test]
fn m5_raise_market_cannot_lower_live_liquidation_terms() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let (_b, _loan) = env.open_std_loan(&fx, 10 * SOL, 2 * SOL, 7);
    let m = env.market(&fx);
    let args = |lt: u16, lt_full: u16, tier: u8| vouch::RaiseArgs {
        tier,
        ltv0_bps: m.ltv0_bps.min(tier_params(tier).ltv0_bps),
        warn_bps: m.warn_bps.min(tier_params(tier).warn_bps).min(lt),
        lt_bps: lt,
        lt_full_bps: lt_full,
        max_term_days: m.max_term_days.min(*tier_params(tier).terms.last().unwrap()),
        base_debt_cap: m.base_debt_cap,
        insider_bps: m.insider_bps,
        status: m.status,
    };
    let admin = env.admin.insecure_clone();
    let ix = env.ix_raise(&fx, args(m.ltv0_bps + 1, m.lt_full_bps, 0));
    env.fails(&[ix], &admin, &[], "LiveLoanTerms");
    let ix = env.ix_raise(&fx, args(m.lt_bps, m.lt_bps + 1, 0));
    env.fails(&[ix], &admin, &[], "LiveLoanTerms");
    // unchanged terms still go through
    let ix = env.ix_raise(&fx, args(m.lt_bps, m.lt_full_bps, 0));
    env.ok(&[ix], &admin, &[]);
}
#[test]
fn list_real_market_and_crank() {
    let mut env = Env::new();
    let fx = env.setup_market(1);
    let m = env.market(&fx);
    assert_eq!(m.mint, fx.mint);
    assert_eq!(m.amm_pool, fx.pool);
    assert!(m.in_gate_since > 0);
    let allowed: u64 = (18..=23).map(|t| 1u64 << t).sum();
    assert_eq!(m.ext_fingerprint & !allowed, 0);
    assert_ne!(m.ext_fingerprint, 0, "pump create_v2 mints carry metadata extensions");
    // a non-admin cannot list
    let mut env2 = Env::new();
    let fx2 = pre_list(&mut env2);
    let s = env2.user(10);
    let mut ix = env2.ix_list_market(&fx2, env2.list_args(0));
    ix.accounts[0].pubkey = s.pubkey();
    env2.fails(&[ix], &s, &[], "Unauthorized");
}

#[test]
fn listing_rejects_bad_token_2022_extensions() {
    // TransferHook(14), PermanentDelegate(12), TransferFeeConfig(1), MintCloseAuthority(3), Pausable(26)
    for (ty, len) in [(14u16, 64usize), (12, 32), (1, 108), (3, 32), (26, 33)] {
        let mut env = Env::new();
        let fx = pre_list(&mut env);
        edit(&mut env, &fx.mint, |a| {
            a.data.extend_from_slice(&ty.to_le_bytes());
            a.data.extend_from_slice(&(len as u16).to_le_bytes());
            a.data.extend(std::iter::repeat(0u8).take(len));
        });
        let e = try_list(&mut env, &fx).unwrap_err();
        assert!(e.contains("BadExtension"), "ext {ty}: {e}");
    }
}

#[test]
fn listing_rejects_authorities() {
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    edit(&mut env, &fx.mint, |a| {
        a.data[0] = 1;
        a.data[4..36].copy_from_slice(&[7u8; 32]);
    });
    assert!(try_list(&mut env, &fx).unwrap_err().contains("AuthorityPresent"));
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    edit(&mut env, &fx.mint, |a| {
        a.data[46] = 1;
        a.data[50..82].copy_from_slice(&[7u8; 32]);
    });
    assert!(try_list(&mut env, &fx).unwrap_err().contains("AuthorityPresent"));
}

#[test]
fn listing_rejects_fake_pools_and_programs() {
    // 1. a byte-identical copy of the pool at a non-canonical address
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    let fake = Pubkey::new_unique();
    let acc = env.svm.get_account(&fx.pool).unwrap();
    env.set(fake, acc);
    let mut ix = env.ix_list_market(&fx, env.list_args(0));
    ix.accounts[5].pubkey = fake;
    let admin = env.admin.insecure_clone();
    env.fails(&[ix], &admin, &[], "NotCanonicalPool");
    // 2. canonical address but owned by a fake program (spoofed account)
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    edit(&mut env, &fx.pool, |a| a.owner = Pubkey::new_unique());
    assert!(try_list(&mut env, &fx).unwrap_err().contains("BadOwner"));
    // 3. wrong discriminator
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    edit(&mut env, &fx.pool, |a| a.data[0] ^= 0xff);
    assert!(try_list(&mut env, &fx).unwrap_err().contains("BadDiscriminator"));
    // 4. pool creator is not the pump pool-authority PDA
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    edit(&mut env, &fx.pool, |a| a.data[11..43].copy_from_slice(&[3u8; 32]));
    assert!(try_list(&mut env, &fx).unwrap_err().contains("NotCanonicalPool"));
    // 5. substituted vault account
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    let mut ix = env.ix_list_market(&fx, env.list_args(0));
    ix.accounts[6].pubkey = fx.quote_vault;
    let admin = env.admin.insecure_clone();
    env.fails(&[ix], &admin, &[], "BadAddress");
}

#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins the mainnet 150 SOL reserve gate")]
fn listing_rejects_mayhem_cashback_and_low_reserve() {
    for (off, needle) in [(243usize, "MayhemIneligible"), (244, "CashbackIneligible")] {
        let mut env = Env::new();
        let fx = pre_list(&mut env);
        edit(&mut env, &fx.pool, |a| a.data[off] = 1);
        assert!(try_list(&mut env, &fx).unwrap_err().contains(needle));
    }
    // curve mayhem flag
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    edit(&mut env, &fx.curve, |a| a.data[81] = 1);
    assert!(try_list(&mut env, &fx).unwrap_err().contains("MayhemIneligible"));
    // curve not complete
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    edit(&mut env, &fx.curve, |a| a.data[48] = 0);
    assert!(try_list(&mut env, &fx).unwrap_err().contains("CurveNotComplete"));
    // R < 150 SOL
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    env.set_token_amount(&fx.quote_vault, 100 * SOL);
    edit(&mut env, &fx.pool, |a| {
        a.data[271..279].copy_from_slice(&0u64.to_le_bytes());
        a.data[279..287].copy_from_slice(&0u64.to_le_bytes());
    });
    assert!(try_list(&mut env, &fx).unwrap_err().contains("ReserveTooLow"));
}

#[test]
fn listing_rejects_vouch_mint_and_missing_seller_accounts() {
    let mut env = Env::new();
    env.initialize();
    let fx = env.load_pump();
    // seller accounts not pre-created
    let e = try_list(&mut env, &fx).unwrap_err();
    assert!(e.contains("BadSellerAccounts") || e.contains("AccountTooShort") || e.contains("BadOwner"), "{e}");
    // vouch mint: re-initialize a config whose vouch_mint is the collateral mint is not
    // possible (one config); instead check the constant path via a mint equal to config.vouch_mint
    let c: vouch::Config = env.account(&config_pda());
    assert_eq!(c.vouch_mint, Pubkey::new_from_array([9; 32]));
    let mut ix = env.ix_list_market(&fx, env.list_args(0));
    let vm = c.vouch_mint;
    let vmarket = market_pda(&vm);
    ix.accounts[2].pubkey = vm;
    ix.accounts[3].pubkey = vmarket;
    ix.accounts[4].pubkey = oracle_pda(&vmarket);
    ix.accounts[11].pubkey = seller_pda(&vmarket);
    let admin = env.admin.insecure_clone();
    env.fails(&[ix], &admin, &[], "VouchMintForbidden");
}

#[test]
fn bad_risk_params_rejected() {
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    let admin = env.admin.insecure_clone();
    // owner spec 2026-12-14 bounds, each on the TIER preset (83/87/90/90) so only the bound
    // under test is broken: one tier (0), LTV0 ≤ 8,300, LT and LT_full ≤ TIER (90%, under the
    // 9,500 hard cap), LT_full ≥ LT, X ≤ 100%, graduation not in the future, a non-zero
    // reference price
    for f in [
        |a: &mut vouch::ListArgs| a.tier = 1,
        |a: &mut vouch::ListArgs| a.ltv0_bps = 8_301,
        |a: &mut vouch::ListArgs| {
            a.lt_bps = 9_001;
            a.lt_full_bps = 9_001;
        },
        |a: &mut vouch::ListArgs| a.lt_full_bps = a.lt_bps - 1,
        |a: &mut vouch::ListArgs| a.max_term_days = 31,
        |a: &mut vouch::ListArgs| a.insider_bps = 10_001,
        |a: &mut vouch::ListArgs| a.graduated_at = i64::MAX,
        |a: &mut vouch::ListArgs| a.ref_price_q64 = 0,
    ] {
        let mut args = env.list_args(2);
        f(&mut args);
        let ix = env.ix_list_market(&fx, args);
        env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
    }
    // a reference measured more than 72 h before execution refuses the listing
    let mut args = env.list_args(2);
    args.ref_ts = env.now - 72 * 3_600 - 1;
    let ix = env.ix_list_market(&fx, args);
    env.fails(&[ix], &admin, &[], "StaleOracle");
    // control: the unmodified TIER preset lists (X = 100% and a 72 h old reference included)
    let mut args = env.list_args(2);
    args.insider_bps = 10_000;
    args.ref_ts = env.now - 72 * 3_600;
    let ix = env.ix_list_market(&fx, args);
    env.ok(&[ix], &admin, &[]);
}

#[test]
fn tighten_only_and_raise_limits() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let att = env.attestor.insecure_clone();
    let g = env.guardian.insecure_clone();
    // attestor can lower LTV0 and raise X, never the reverse
    let ix = env.ix_tighten(&fx, &att.pubkey(), vouch::TightenArgs { ltv0_bps: Some(2_000), insider_bps: Some(500), ..Default::default() });
    env.ok(&[ix], &att, &[]);
    let ix = env.ix_tighten(&fx, &att.pubkey(), vouch::TightenArgs { ltv0_bps: Some(2_500), ..Default::default() });
    env.fails(&[ix], &att, &[], "NotTightening");
    let ix = env.ix_tighten(&fx, &att.pubkey(), vouch::TightenArgs { insider_bps: Some(100), ..Default::default() });
    env.fails(&[ix], &att, &[], "NotTightening");
    // only guardian may change status; attestor cannot
    let ix = env.ix_tighten(&fx, &att.pubkey(), vouch::TightenArgs { status: Some(vouch::MarketStatus::Frozen), ..Default::default() });
    env.fails(&[ix], &att, &[], "Unauthorized");
    let ix = env.ix_tighten(&fx, &g.pubkey(), vouch::TightenArgs { status: Some(vouch::MarketStatus::ReduceOnly), ..Default::default() });
    env.ok(&[ix], &g, &[]);
    let ix = env.ix_tighten(&fx, &g.pubkey(), vouch::TightenArgs { status: Some(vouch::MarketStatus::Active), ..Default::default() });
    env.fails(&[ix], &g, &[], "NotTightening");
    // strangers cannot tighten
    let s = env.user(1);
    let ix = env.ix_tighten(&fx, &s.pubkey(), vouch::TightenArgs::default());
    env.fails(&[ix], &s, &[], "Unauthorized");
    // admin raise: ≤ 2× per 24 h, and inside tier constants
    let m = env.market(&fx);
    let mut raise = vouch::RaiseArgs {
        tier: 0,
        ltv0_bps: 3_000,
        warn_bps: 4_000,
        lt_bps: 5_000,
        lt_full_bps: 6_000,
        max_term_days: 30,
        base_debt_cap: m.base_debt_cap * 2,
        insider_bps: 0,
        status: vouch::MarketStatus::Active,
    };
    let admin = env.admin.insecure_clone();
    let ix = env.ix_raise(&fx, raise.clone());
    env.ok(&[ix], &admin, &[]);
    raise.base_debt_cap = m.base_debt_cap * 3;
    let ix = env.ix_raise(&fx, raise.clone());
    env.fails(&[ix], &admin, &[], "RaiseLimit");
    env.warp(DAY + 1);
    let ix = env.ix_raise(&fx, raise.clone());
    env.ok(&[ix], &admin, &[]);
    raise.ltv0_bps = 8_301;
    let ix = env.ix_raise(&fx, raise);
    env.fails(&[ix], &admin, &[], "ParamOutOfBounds");
}

#[test]
#[cfg_attr(feature = "devnet-gates", ignore = "pins the mainnet 150 SOL reserve gate")]
fn crank_validates_market_accounts() {
    let mut env = Env::new();
    let fx = env.setup_market(1);
    // substituted pool account in the crank group
    let mut ix = env.ix_crank(&fx);
    ix.accounts[4].pubkey = fx.quote_vault;
    let k = env.keeper.insecure_clone();
    env.fails(&[ix], &k, &[], "BadAddress");
    // spacing: two cranks in the same minute append one ring entry
    env.warp(61);
    env.crank(&fx);
    env.next_slot();
    env.crank(&fx);
    // the borrow gate resets when R stays below 150 SOL for ≥ 60 s (M-4: one
    // observation is not enough). A real thin pool: an LP withdrawal scales both
    // reserves at an unchanged price (F-4: a dump that only moves the price does not count)
    let v = env.token_amount_of(&fx.quote_vault);
    let b = env.token_amount_of(&fx.base_vault);
    env.set_token_amount(&fx.base_vault, (b as u128 * (100 * SOL) as u128 / v as u128) as u64);
    env.move_price(&fx, 100 * SOL, v);
    let mut p = env.svm.get_account(&fx.pool).unwrap();
    p.data[271..287].copy_from_slice(&[0u8; 16]);
    env.set(fx.pool, p);
    env.warp(61);
    env.crank(&fx);
    assert!(env.market(&fx).in_gate_since > 0, "one low observation does not reset seasoning");
    env.warp(61);
    env.crank(&fx);
    assert_eq!(env.market(&fx).in_gate_since, 0);
}

fn oracle_p_stable(env: &Env, fx: &Fx) -> u128 {
    let o = env.svm.get_account(&oracle_pda(&market_pda(&fx.mint))).unwrap().data;
    // p_stable_q64 follows obs, last, prior: 8 + 32 + 64*48 + 32 + 32
    let off = 8 + 32 + 64 * 48 + 32 + 32;
    u128::from_le_bytes(o[off..off + 16].try_into().unwrap())
}

/// InternalReview M-4: an atomic [dump → crank → rebuy] must neither reset seasoning
/// (borrow DoS for 72 h) nor crash the stable price.
#[test]
fn m4_one_slot_dump_cannot_reset_seasoning_or_crash_stable_price() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.crank_dense(&fx, 130);
    let gate0 = env.market(&fx).in_gate_since;
    let stable0 = oracle_p_stable(&env, &fx);
    assert!(gate0 > 0);
    // R ≈ 5k SOL → below 150 SOL for one slot
    env.move_price(&fx, 2, 100);
    env.crank(&fx);
    env.move_price(&fx, 100, 2);
    env.next_slot();
    env.crank_dense(&fx, 30);
    assert_eq!(env.market(&fx).in_gate_since, gate0, "seasoning reset by a one-slot dump");
    assert!(oracle_p_stable(&env, &fx) * 10 >= stable0 * 9, "stable price crashed by a one-slot dump");
}


/// F-4 (InternalReview-2): on a quiet market, two [dump → crank → rebuy] bundles 60 s
/// apart with no honest observation in between must not reset seasoning. The R gate
/// reads R at the slow anchor price, which a dump does not move.
#[test]
fn f4_two_dump_bundles_cannot_reset_seasoning() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.crank_dense(&fx, 130);
    let gate0 = env.market(&fx).in_gate_since;
    assert!(gate0 > 0);
    for _ in 0..3 {
        // R ≈ 5k SOL → ≈ 100 SOL inside the bundle
        env.move_price(&fx, 2, 100);
        env.crank(&fx);
        env.move_price(&fx, 100, 2);
        env.warp(MIN_OBS_SPACING_S);
    }
    assert_eq!(env.market(&fx).in_gate_since, gate0, "seasoning reset by dump bundles 60 s apart");
}

/// InternalReview M-5, the exploit itself: a loan healthy under the terms it was opened
/// with (LTV ≈ 33% after a −25% move, LT 50%) must not become liquidatable because admin
/// re-parameterises the market to LT 31% / LT_full 32%. Against the pre-fix binary
/// (1faf142) the raise went through and the keeper sold the loan's collateral.
#[test]
fn m5_admin_cannot_make_a_healthy_loan_liquidatable() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    // 25% LTV (2 SOL on 8 SOL: under the ≈ 2.4 SOL per-loan manipulation cap at k = 0.8)
    let (b, loan) = env.open_std_loan(&fx, 8 * SOL, 2 * SOL, 7);
    env.move_price(&fx, 75, 100);
    let m = env.market(&fx);
    let admin = env.admin.insecure_clone();
    let lowered = vouch::RaiseArgs {
        tier: m.tier,
        ltv0_bps: m.ltv0_bps,
        warn_bps: 3_100,
        lt_bps: 3_100,
        lt_full_bps: 3_200,
        max_term_days: m.max_term_days,
        base_debt_cap: m.base_debt_cap,
        insider_bps: m.insider_bps,
        status: m.status,
    };
    let ix = env.ix_raise(&fx, lowered);
    let _ = env.send(&[ix], &admin, &[]);
    // keepers then try the HARD path: two observations ≥ 2 s apart, flag, liquidate
    let k = env.keeper.insecure_clone();
    env.warp(3);
    env.crank(&fx);
    env.warp(3);
    let ix = env.ix_flag(&fx, &loan);
    env.ok(&[ix], &k, &[]);
    env.next_slot();
    let c0 = env.loan(&loan).collateral;
    let ix = env.ix_liquidate(&fx, &k.pubkey(), &loan, &b.pubkey());
    let r = env.send(&[ix_cu(LIQUIDATE_CU_LIMIT), ix], &k, &[]);
    assert_eq!(env.loan(&loan).collateral, c0, "a loan healthy under its own terms was liquidated after admin lowered LT");
    assert!(r.unwrap_err().contains("Healthy"));
    assert_eq!(env.market(&fx).lt_bps, m.lt_bps, "LT lowered under a live loan");
}

/// InternalReview-3 R3-1: a market upgraded from b9eb59d can under-count `open_loans` (it
/// used to drop at Repaid, now at close). The M-5 guard also holds while debt or collateral
/// is on the books, so a zero counter cannot reopen the raise path under a live loan.
#[test]
fn r3_1_live_loan_terms_hold_with_an_undercounted_open_loans() {
    let mut env = Env::new();
    let fx = env.setup_market(0);
    env.warp(20);
    env.crank(&fx);
    env.next_slot();
    let _ = env.open_std_loan(&fx, 10 * SOL, 2 * SOL, 7);
    let k = market_pda(&fx.mint);
    let mut m: vouch::Market = env.account(&k);
    m.open_loans = 0;
    let mut acc = env.svm.get_account(&k).unwrap();
    let mut data = Vec::new();
    anchor_lang::AccountSerialize::try_serialize(&m, &mut data).unwrap();
    acc.data[..data.len()].copy_from_slice(&data);
    env.set(k, acc);
    let admin = env.admin.insecure_clone();
    let lowered = vouch::RaiseArgs {
        tier: m.tier,
        ltv0_bps: m.ltv0_bps,
        warn_bps: 3_100,
        lt_bps: 3_100,
        lt_full_bps: 3_200,
        max_term_days: m.max_term_days,
        base_debt_cap: m.base_debt_cap,
        insider_bps: m.insider_bps,
        status: m.status,
    };
    let ix = env.ix_raise(&fx, lowered);
    env.fails(&[ix], &admin, &[], "LiveLoanTerms");
}

/// `migrate_oracle` grows a v1 oracle (the pre-confirmation-ring layout) to the current one.
/// No v1 oracle exists anywhere (nothing is deployed), so the upgrade test no longer reaches
/// this path; a truncated current oracle stands in for one. Oracle readers refuse the v1
/// account cleanly, the migration keeps the v1 bytes and sets the v2 defaults, and a second
/// migration or one aimed at another account is refused.
#[test]
fn migrate_oracle_grows_a_v1_oracle_and_refuses_anything_else() {
    use vouch::state::oracle::{ORACLE_LEN, ORACLE_V1_LEN};
    let mut env = Env::new();
    let fx = env.setup_market(0);
    let market = market_pda(&fx.mint);
    let oracle = oracle_pda(&market);
    let mut acc = env.svm.get_account(&oracle).unwrap();
    acc.data.truncate(ORACLE_V1_LEN);
    let v1 = acc.data.clone();
    env.set(oracle, acc);
    let k = env.keeper.insecure_clone();
    env.warp(60);
    let ix = env.ix_crank(&fx);
    env.fails(&[ix], &k, &[], "OracleNotMigrated");
    let payer = env.user(1);
    let ix = env.ix_migrate_oracle(&fx, &payer.pubkey());
    env.ok(&[ix], &payer, &[]);
    let o2 = env.svm.get_account(&oracle).unwrap();
    assert_eq!(o2.data.len(), ORACLE_LEN);
    assert_eq!(&o2.data[..ORACLE_V1_LEN], &v1[..], "v1 ring and prices preserved");
    assert!(o2.lamports >= env.svm.minimum_balance_for_rent_exemption(ORACLE_LEN));
    let ov2: &vouch::Oracle = anchor_lang::__private::bytemuck::from_bytes(&o2.data[8..ORACLE_LEN]);
    assert_eq!((ov2.market, ov2.manip_k_bps, ov2.conf_count), (market, DEFAULT_MANIP_K_BPS, 0));
    env.next_slot();
    let ix = env.ix_crank(&fx);
    env.ok(&[ix], &k, &[]);
    // a second migration, or one aimed at another vouch account, is refused
    let ix = env.ix_migrate_oracle(&fx, &payer.pubkey());
    env.fails(&[ix], &payer, &[], "BadAddress");
    for sub in [market, pool_pda(), config_pda()] {
        let mut ix = env.ix_migrate_oracle(&fx, &payer.pubkey());
        for m in ix.accounts.iter_mut().filter(|m| m.pubkey == oracle) {
            m.pubkey = sub;
        }
        env.fails(&[ix], &payer, &[], "ConstraintSeeds");
    }
}

/// R7-M2: the seller base ATA is a deterministic address anyone can fund. One base unit sent
/// there before listing used to fail `list_market` with SellerDirty forever (and, after a
/// listing, `reclaim_market`). Listing now goes through and reclaim burns the dust under the
/// seller's signature before closing the ATA.
#[test]
fn r7_m2_seller_dust_blocks_neither_listing_nor_reclaim() {
    let mut env = Env::new();
    let fx = pre_list(&mut env);
    let market = market_pda(&fx.mint);
    let seller_base = vouch::pump::ata(&seller_pda(&market), &fx.mint, &fx.mint_owner);
    // a real transfer_checked of 1 base unit from a stranger's own tokens
    let griefer = env.user(1);
    let from = env.fund_tokens(&fx, &griefer, 1);
    let decimals = env.svm.get_account(&fx.mint).unwrap().data[44];
    let mut data = vec![12u8];
    data.extend_from_slice(&1u64.to_le_bytes());
    data.push(decimals);
    let send_dust = anchor_lang::solana_program::instruction::Instruction {
        program_id: fx.mint_owner,
        accounts: vec![
            AccountMeta::new(from, false),
            AccountMeta::new_readonly(fx.mint, false),
            AccountMeta::new(seller_base, false),
            AccountMeta::new_readonly(griefer.pubkey(), true),
        ],
        data,
    };
    env.ok(&[send_dust], &griefer, &[]);
    assert_eq!(env.token_amount_of(&seller_base), 1);
    try_list(&mut env, &fx).unwrap_or_else(|e| panic!("1 unit of dust blocked the listing: {e}"));
    assert_eq!(env.market(&fx).seller_base_ata, seller_base);
    let supply = |env: &Env| u64::from_le_bytes(env.svm.get_account(&fx.mint).unwrap().data[36..44].try_into().unwrap());
    let supply0 = supply(&env);
    env.warp(RECLAIM_IDLE_S + 1);
    let admin = env.admin.insecure_clone();
    let ix = env.ix_reclaim(&fx);
    env.ok(&[ix], &admin, &[]);
    assert!(!env.exists(&market), "market reclaimed");
    assert!(!env.exists(&seller_base), "seller base ATA closed");
    assert_eq!(supply(&env), supply0 - 1, "the dust was burned, not left behind");
}
