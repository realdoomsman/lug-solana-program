//! list_market, tighten_market, raise_market, block/unblock_wallet,
//! crank_prices, reclaim_market (§3.4, §4.2, §6.5).
use crate::constants::*;
use crate::cpi::*;
use crate::error::VouchError;
use crate::events::*;
use crate::io::read_px;
use crate::mint_check::check_mint_eligible;
use crate::pump::*;
use crate::state::*;
use crate::util::*;
use anchor_lang::prelude::*;
use anchor_spl::token::Token;
use anchor_spl::token_interface::TokenInterface;

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct ListArgs {
    pub tier: u8,
    pub ltv0_bps: u16,
    pub warn_bps: u16,
    pub lt_bps: u16,
    pub lt_full_bps: u16,
    pub max_term_days: u16,
    pub base_debt_cap: u64,
    pub insider_bps: u16,
    /// read off chain from the migrate tx; bounded by `now`. No age gate: it only decides
    /// whether the coin's loans count against the pool's young-coin debt cap.
    pub graduated_at: i64,
    /// screener reference price, q64.64 lamports per base unit (the min(spot, 24 h TWAP) the
    /// mcap screen used). The stable price starts at min(p_mid, this).
    pub ref_price_q64: u128,
    /// when the reference price was measured (unix s): ≤ now and ≥ now − MAX_REF_AGE_S
    pub ref_ts: i64,
}

#[derive(Accounts)]
pub struct ListMarket<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    /// CHECK: collateral mint; eligibility checked in code
    pub mint: UncheckedAccount<'info>,
    #[account(init, payer = admin, space = 8 + Market::INIT_SPACE, seeds = [SEED_MARKET, mint.key().as_ref()], bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(init, payer = admin, space = 8 + std::mem::size_of::<Oracle>(), seeds = [SEED_ORACLE, market.key().as_ref()], bump)]
    pub oracle: AccountLoader<'info, Oracle>,
    /// CHECK: canonical pool; re-derived and decoded in code
    pub amm_pool: UncheckedAccount<'info>,
    /// CHECK: must equal pool.pool_base_token_account
    pub pool_base_vault: UncheckedAccount<'info>,
    /// CHECK: must equal pool.pool_quote_token_account
    pub pool_quote_vault: UncheckedAccount<'info>,
    /// CHECK: pump ["bonding-curve", mint]; re-derived in code
    pub bonding_curve: UncheckedAccount<'info>,
    /// CHECK: AMM GlobalConfig
    #[account(address = AMM_GLOBAL_CONFIG)]
    pub amm_global: UncheckedAccount<'info>,
    /// CHECK: AMM FeeConfig
    #[account(address = AMM_FEE_CONFIG)]
    pub amm_fee_config: UncheckedAccount<'info>,
    /// CHECK: data-less seller PDA
    #[account(seeds = [SEED_SELLER, market.key().as_ref()], bump)]
    pub seller: UncheckedAccount<'info>,
    /// CHECK: pre-created ATA(seller, mint, mint_owner)
    pub seller_base_ata: UncheckedAccount<'info>,
    /// CHECK: pre-created ATA(seller, WSOL, SPL Token)
    pub seller_wsol_ata: UncheckedAccount<'info>,
    /// CHECK: pre-created AMM ["user_volume_accumulator", seller]
    pub seller_uva: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

fn check_seller_token_account(ai: &AccountInfo, seller: &Pubkey, mint: &Pubkey, token_program: &Pubkey) -> Result<()> {
    require_keys_eq!(ai.key(), ata(seller, mint, token_program), VouchError::BadSellerAccounts);
    require_keys_eq!(*ai.owner, *token_program, VouchError::BadSellerAccounts);
    let (owner, m) = token_owner_mint(ai)?;
    require_keys_eq!(owner, *seller, VouchError::BadSellerAccounts);
    require_keys_eq!(m, *mint, VouchError::BadSellerAccounts);
    Ok(())
}

pub fn handle_list_market(ctx: Context<ListMarket>, args: ListArgs) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let mint_key = a.mint.key();
    require!(!a.config.wind_down, VouchError::WindDown);
    require_keys_neq!(mint_key, a.config.vouch_mint, VouchError::VouchMintForbidden);
    require_keys_neq!(mint_key, WSOL, VouchError::IneligibleMint);
    let mint_info = check_mint_eligible(&a.mint)?;
    let mint_owner = *a.mint.owner;

    // canonical PumpSwap pool is the root of trust (§3.4, 09 §1)
    let (canon, auth) = canonical_pool(&mint_key);
    require_keys_eq!(a.amm_pool.key(), canon, VouchError::NotCanonicalPool);
    let pool = AmmPool::load(&a.amm_pool)?;
    require_keys_eq!(pool.creator, auth, VouchError::NotCanonicalPool);
    require!(pool.index == 0, VouchError::NotCanonicalPool);
    require_keys_eq!(pool.base_mint, mint_key, VouchError::NotCanonicalPool);
    require_keys_eq!(pool.quote_mint, WSOL, VouchError::QuoteNotWsol);
    require_keys_eq!(pool.pool_base_token_account, a.pool_base_vault.key(), VouchError::BadAddress);
    require_keys_eq!(pool.pool_quote_token_account, a.pool_quote_vault.key(), VouchError::BadAddress);
    require!(!pool.is_mayhem_mode, VouchError::MayhemIneligible);
    require!(!pool.is_cashback_coin, VouchError::CashbackIneligible);
    let curve = load_curve(&a.bonding_curve, &mint_key)?;
    require!(curve.complete, VouchError::CurveNotComplete);
    require!(!curve.is_mayhem_mode, VouchError::MayhemIneligible);
    require!(!curve.is_cashback_coin, VouchError::CashbackIneligible);

    // seller accounts pre-created by ops (D16). Tokens already in the seller base ATA do not
    // block the listing (R7-M2): anyone can fund this deterministic address, and every sale
    // measures base and quote by delta (`execute_sale`, invariant 8); `reclaim_market` burns them.
    let seller = a.seller.key();
    require!(a.seller.data_is_empty(), VouchError::BadSellerAccounts);
    check_seller_token_account(&a.seller_base_ata, &seller, &mint_key, &mint_owner)?;
    check_seller_token_account(&a.seller_wsol_ata, &seller, &WSOL, &SPL_TOKEN)?;
    require_keys_eq!(a.seller_uva.key(), amm_uva(&seller), VouchError::BadSellerAccounts);
    check_external(&a.seller_uva, &PUMP_AMM, &DISC_UVA)?;
    require_keys_eq!(rd_pubkey(&a.seller_uva.try_borrow_data()?, 8), seller, VouchError::BadSellerAccounts);

    Market::validate_risk_params(args.tier, args.ltv0_bps, args.warn_bps, args.lt_bps, args.lt_full_bps, args.max_term_days)?;
    require!(args.insider_bps <= BPS as u16, VouchError::ParamOutOfBounds);
    require!(args.graduated_at > 0 && args.graduated_at <= n.ts, VouchError::ParamOutOfBounds);
    // fail closed: no reference, or one measured too long before execution, refuses the listing
    require!(args.ref_price_q64 > 0, VouchError::ParamOutOfBounds);
    require!(args.ref_ts <= n.ts && n.ts - args.ref_ts <= MAX_REF_AGE_S, VouchError::StaleOracle);

    let m = &mut a.market;
    m.mint = mint_key;
    m.mint_owner = mint_owner;
    m.decimals = mint_info.decimals;
    m.ext_fingerprint = mint_info.ext_mask;
    m.amm_pool = canon;
    m.base_vault = pool.pool_base_token_account;
    m.quote_vault = pool.pool_quote_token_account;
    m.venue = Venue::PumpSwap;
    m.seller = seller;
    m.seller_base_ata = a.seller_base_ata.key();
    m.seller_wsol_ata = a.seller_wsol_ata.key();
    m.seller_uva = a.seller_uva.key();
    m.tier = args.tier;
    m.graduated_at = args.graduated_at;
    m.listed_at = n.ts;
    m.in_gate_since = 0;
    m.ltv0_bps = args.ltv0_bps;
    m.warn_bps = args.warn_bps;
    m.lt_bps = args.lt_bps;
    m.lt_full_bps = args.lt_full_bps;
    m.max_term_days = args.max_term_days;
    m.insider_bps = args.insider_bps;
    m.borrow_hold_until = 0;
    m.base_debt_cap = args.base_debt_cap;
    m.debt_cap = args.base_debt_cap;
    m.per_wallet_cap_bps = PER_WALLET_CAP_BPS;
    m.fee_routed = false;
    m.fee_route_broken = false;
    m.has_backing = false;
    m.holder_reward = pool.is_holder_reward || curve.is_holder_reward;
    m.status = MarketStatus::Active;
    m.raise_window_start = n.ts;
    m.raise_window_base = args.base_debt_cap;
    m.empty_since = n.ts;
    m.oracle_bump = ctx.bumps.oracle;
    m.seller_bump = ctx.bumps.seller;
    m.bump = ctx.bumps.market;
    m.backing_bump = Pubkey::find_program_address(&[SEED_BACKING, mint_key.as_ref()], &crate::ID).1;
    m.diamond_bump = Pubkey::find_program_address(&[SEED_DIAMOND, m.key().as_ref()], &crate::ID).1;

    // live read: R gate, then oracle (§4.3). The stable price starts at min(p_mid, the
    // screener's reference price): a pump held into a predictable listing cannot lift the
    // borrowing price above the reference, which comes from hours of trading before the
    // proposal; with no wait after listing this is what replaces the old 72 h seasoning
    // against pump-then-list (ops/lug/OWNER-SPEC.md).
    let px = read_px(m, &a.amm_pool, &a.pool_base_vault, &a.pool_quote_vault, &a.mint, &a.amm_global, &a.amm_fee_config, None)?;
    require!(px.snap.r_real >= MIN_R_LAMPORTS, VouchError::ReserveTooLow);
    m.update_gate(px.snap.r_real, n.ts);
    let mkey = m.key();
    a.oracle.load_init()?.init(mkey, n.slot, n.ts, px.p_mid, px.p_mid.min(args.ref_price_q64));

    emit!(MarketListed {
        slot: n.slot,
        ts: n.ts,
        mint: mint_key,
        tier: args.tier,
        ltv0: args.ltv0_bps,
        lt: args.lt_bps,
        lt_full: args.lt_full_bps,
        base_debt_cap: args.base_debt_cap,
        insider_bps: args.insider_bps,
        by_role: 0
    });
    Ok(())
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Default)]
pub struct TightenArgs {
    pub ltv0_bps: Option<u16>,
    pub base_debt_cap: Option<u64>,
    pub insider_bps: Option<u16>,
    pub borrow_hold_until: Option<i64>,
    pub reset_seasoning: bool,
    pub status: Option<MarketStatus>,
}

#[derive(Accounts)]
pub struct TightenMarket<'info> {
    pub authority: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
}

fn status_rank(s: MarketStatus) -> u8 {
    match s {
        MarketStatus::Active => 0,
        MarketStatus::ReduceOnly => 1,
        MarketStatus::Frozen => 2,
    }
}

/// Guardian or risk_attestor: can only tighten (§6.2).
pub fn handle_tighten_market(ctx: Context<TightenMarket>, args: TightenArgs) -> Result<()> {
    let n = now()?;
    let who = ctx.accounts.authority.key();
    let c = &ctx.accounts.config;
    let is_guardian = who == c.guardian;
    let is_attestor = who == c.risk_attestor;
    require!(is_guardian || is_attestor, VouchError::Unauthorized);
    let m = &mut ctx.accounts.market;
    if let Some(v) = args.ltv0_bps {
        require!(v <= m.ltv0_bps, VouchError::NotTightening);
        m.ltv0_bps = v;
        m.warn_bps = m.warn_bps.max(v);
    }
    if let Some(v) = args.base_debt_cap {
        require!(v <= m.base_debt_cap, VouchError::NotTightening);
        m.base_debt_cap = v;
        m.debt_cap = m.debt_cap.min(v);
    }
    if let Some(v) = args.insider_bps {
        require!(v >= m.insider_bps, VouchError::NotTightening);
        m.insider_bps = v;
    }
    if let Some(v) = args.borrow_hold_until {
        require!(v >= m.borrow_hold_until, VouchError::NotTightening);
        m.borrow_hold_until = v;
    }
    if args.reset_seasoning {
        m.in_gate_since = 0;
    }
    if let Some(s) = args.status {
        require!(is_guardian, VouchError::Unauthorized);
        require!(status_rank(s) >= status_rank(m.status), VouchError::NotTightening);
        m.status = s;
    }
    emit!(MarketTightened {
        slot: n.slot,
        ts: n.ts,
        mint: m.mint,
        tier: m.tier,
        ltv0: m.ltv0_bps,
        lt: m.lt_bps,
        lt_full: m.lt_full_bps,
        base_debt_cap: m.base_debt_cap,
        insider_bps: m.insider_bps,
        borrow_hold_until: m.borrow_hold_until,
        status: status_rank(m.status),
        by_role: if is_guardian { 1 } else { 2 }
    });
    Ok(())
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct RaiseArgs {
    pub tier: u8,
    pub ltv0_bps: u16,
    pub warn_bps: u16,
    pub lt_bps: u16,
    pub lt_full_bps: u16,
    pub max_term_days: u16,
    pub base_debt_cap: u64,
    pub insider_bps: u16,
    pub status: MarketStatus,
}

#[derive(Accounts)]
pub struct RaiseMarket<'info> {
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
}

/// Admin (48 h timelock in Squads): set any market param inside the tier
/// constants; caps rise at most 2× per 24 h (§3.7).
pub fn handle_raise_market(ctx: Context<RaiseMarket>, a: RaiseArgs) -> Result<()> {
    let n = now()?;
    require!(!ctx.accounts.config.wind_down, VouchError::WindDown);
    Market::validate_risk_params(a.tier, a.ltv0_bps, a.warn_bps, a.lt_bps, a.lt_full_bps, a.max_term_days)?;
    require!(a.insider_bps <= BPS as u16, VouchError::ParamOutOfBounds);
    let m = &mut ctx.accounts.market;
    // M-5: live loans keep their liquidation terms; with loans open, LT/LT_full may
    // only rise and the tier cannot change. Debt outstanding also counts: a market upgraded
    // from b9eb59d can under-count `open_loans` (it now drops at close, R3-1).
    if m.open_loans > 0 || m.total_debt > 0 || m.total_collateral > 0 {
        require!(
            a.tier == m.tier && a.lt_bps >= m.lt_bps && a.lt_full_bps >= m.lt_full_bps,
            VouchError::LiveLoanTerms
        );
    }
    if n.ts - m.raise_window_start >= DAY {
        m.raise_window_start = n.ts;
        m.raise_window_base = m.base_debt_cap;
    }
    if a.base_debt_cap > m.base_debt_cap {
        let limit = (m.raise_window_base as u128 * MAX_RAISE_PER_DAY_MULT).min(u64::MAX as u128) as u64;
        require!(a.base_debt_cap <= limit, VouchError::RaiseLimit);
    }
    m.tier = a.tier;
    m.ltv0_bps = a.ltv0_bps;
    m.warn_bps = a.warn_bps;
    m.lt_bps = a.lt_bps;
    m.lt_full_bps = a.lt_full_bps;
    m.max_term_days = a.max_term_days;
    m.base_debt_cap = a.base_debt_cap;
    m.insider_bps = a.insider_bps;
    m.status = a.status;
    emit!(MarketRaised {
        slot: n.slot,
        ts: n.ts,
        mint: m.mint,
        tier: m.tier,
        ltv0: m.ltv0_bps,
        lt: m.lt_bps,
        lt_full: m.lt_full_bps,
        base_debt_cap: m.base_debt_cap,
        insider_bps: m.insider_bps,
        status: status_rank(m.status),
        by_role: 0
    });
    Ok(())
}

#[derive(Accounts)]
#[instruction(wallet: Pubkey)]
pub struct BlockWallet<'info> {
    #[account(mut)]
    pub risk_attestor: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = risk_attestor @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(
        init,
        payer = risk_attestor,
        space = 8 + BlockedWallet::INIT_SPACE,
        seeds = [SEED_BLOCKED, market.key().as_ref(), wallet.as_ref()],
        bump
    )]
    pub blocked: Box<Account<'info, BlockedWallet>>,
    pub system_program: Program<'info, System>,
}

pub fn handle_block_wallet(ctx: Context<BlockWallet>, wallet: Pubkey, reason_code: u16) -> Result<()> {
    let n = now()?;
    let b = &mut ctx.accounts.blocked;
    b.market = ctx.accounts.market.key();
    b.wallet = wallet;
    b.reason_code = reason_code;
    b.created_at = n.ts;
    b.bump = ctx.bumps.blocked;
    emit!(WalletBlocked { slot: n.slot, ts: n.ts, market: b.market, wallet, reason_code, blocked: true });
    Ok(())
}

#[derive(Accounts)]
pub struct UnblockWallet<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(mut, close = admin, seeds = [SEED_BLOCKED, blocked.market.as_ref(), blocked.wallet.as_ref()], bump = blocked.bump)]
    pub blocked: Box<Account<'info, BlockedWallet>>,
}

pub fn handle_unblock_wallet(ctx: Context<UnblockWallet>) -> Result<()> {
    let n = now()?;
    let b = &ctx.accounts.blocked;
    emit!(WalletBlocked { slot: n.slot, ts: n.ts, market: b.market, wallet: b.wallet, reason_code: b.reason_code, blocked: false });
    Ok(())
}

#[derive(Accounts)]
pub struct CrankPrices<'info> {
    /// CHECK: AMM GlobalConfig
    #[account(address = AMM_GLOBAL_CONFIG)]
    pub amm_global: UncheckedAccount<'info>,
    /// CHECK: AMM FeeConfig
    #[account(address = AMM_FEE_CONFIG)]
    pub amm_fee_config: UncheckedAccount<'info>,
    // remaining: ≤ 8 × [market (mut), oracle (mut), amm_pool, base_vault, quote_vault, mint]
}

/// Permissionless; writes `last` every call and appends a spaced ring entry (§4.2).
pub fn handle_crank_prices<'info>(ctx: Context<'info, CrankPrices<'info>>) -> Result<()> {
    let n = now()?;
    let rem = ctx.remaining_accounts;
    require!(rem.len() % 6 == 0, VouchError::BadAddress);
    require!(rem.len() / 6 <= MAX_CRANK_MARKETS, VouchError::TooManyMarkets);
    for g in rem.chunks(6) {
        let mut market: Account<'info, Market> = Account::try_from(&g[0])?;
        require!(g[0].is_writable && g[1].is_writable, VouchError::BadAddress);
        let (expect_oracle, _) = (
            Pubkey::create_program_address(&[SEED_ORACLE, g[0].key.as_ref(), &[market.oracle_bump]], &crate::ID)
                .map_err(|_| VouchError::BadAddress)?,
            0,
        );
        require_keys_eq!(g[1].key(), expect_oracle, VouchError::BadAddress);
        require_keys_eq!(g[2].key(), market.amm_pool, VouchError::BadAddress);
        require_keys_eq!(g[3].key(), market.base_vault, VouchError::BadAddress);
        require_keys_eq!(g[4].key(), market.quote_vault, VouchError::BadAddress);
        require_keys_eq!(g[5].key(), market.mint, VouchError::BadAddress);
        let oracle: AccountLoader<'info, Oracle> = AccountLoader::try_from(&g[1])?;
        let px = read_px(&market, &g[2], &g[3], &g[4], &g[5], &ctx.accounts.amm_global, &ctx.accounts.amm_fee_config, None)?;
        let mkey = market.key();
        let pr = crate::io::observe(mkey, &mut market, &oracle, &px)?;
        market.exit(&crate::ID)?;
        emit!(PriceObserved {
            slot: n.slot,
            ts: n.ts,
            market: mkey,
            p_mid_q64: px.p_mid,
            twap30_q64: pr.twap30_now,
            p_stable_q64: pr.p_stable,
            r_real: px.snap.r_real,
            in_gate_since: market.in_gate_since,
            appended: pr.appended
        });
    }
    Ok(())
}

#[derive(Accounts)]
pub struct ReclaimMarket<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump, has_one = admin @ VouchError::Unauthorized)]
    pub config: Box<Account<'info, Config>>,
    #[account(seeds = [SEED_POOL], bump = pool.bump)]
    pub pool: Box<Account<'info, Pool>>,
    #[account(mut, seeds = [SEED_TREASURY, pool.key().as_ref()], bump = pool.treasury_bump)]
    pub treasury: SystemAccount<'info>,
    #[account(mut, close = treasury, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, close = treasury, seeds = [SEED_ORACLE, market.key().as_ref()], bump = market.oracle_bump)]
    pub oracle: AccountLoader<'info, Oracle>,
    /// CHECK: DiamondMarket PDA (may not exist); closed with the market (D4-L4)
    #[account(mut, seeds = [SEED_DIAMOND, market.key().as_ref()], bump = market.diamond_bump)]
    pub diamond: UncheckedAccount<'info>,
    /// CHECK: seller PDA
    #[account(mut, address = market.seller)]
    pub seller: UncheckedAccount<'info>,
    /// CHECK: seller base ATA
    #[account(mut, address = market.seller_base_ata)]
    pub seller_base_ata: UncheckedAccount<'info>,
    /// CHECK: seller WSOL ATA
    #[account(mut, address = market.seller_wsol_ata)]
    pub seller_wsol_ata: UncheckedAccount<'info>,
    /// CHECK: seller AMM UVA
    #[account(mut, address = market.seller_uva)]
    pub seller_uva: UncheckedAccount<'info>,
    /// CHECK: AMM event authority (re-derived)
    pub amm_event_authority: UncheckedAccount<'info>,
    /// CHECK: pump AMM
    #[account(address = PUMP_AMM)]
    pub amm_program: UncheckedAccount<'info>,
    #[account(address = market.mint_owner)]
    pub base_token_program: Interface<'info, TokenInterface>,
    pub quote_token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
    /// CHECK: the market's mint; writable for the dust burn (R7-M2)
    #[account(mut, address = market.mint)]
    pub mint: UncheckedAccount<'info>,
}

/// Debt 0 and collateral 0 for 30 days: close the seller UVA and ATAs and the market
/// accounts, including its DiamondMarket (D4-L4: a relisted market starts with Diamond off
/// and needs a fresh `raise_diamond`); all rent returns to the treasury (§6.7). Tokens
/// someone sent to the seller base ATA are burned under the seller's signature first, so
/// a donation cannot block the close (R7-M2).
pub fn handle_reclaim_market(ctx: Context<ReclaimMarket>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let m = &a.market;
    require!(m.total_debt == 0 && m.total_collateral == 0 && m.open_loans == 0, VouchError::MarketBusy);
    require!(m.empty_since > 0 && n.ts - m.empty_since >= RECLAIM_IDLE_S, VouchError::MarketBusy);
    require_keys_eq!(a.amm_event_authority.key(), amm_event_authority(), VouchError::BadAddress);
    let mkey = m.key();
    let seeds: &[&[u8]] = &[SEED_SELLER, mkey.as_ref(), &[m.seller_bump]];
    let before = a.treasury.lamports();
    if a.seller_uva.owner == &PUMP_AMM {
        amm_close_uva(&a.seller, &a.seller_uva, &a.amm_event_authority, &a.amm_program, &[seeds])?;
    }
    let treasury_ai = a.treasury.to_account_info();
    if a.seller_base_ata.owner == &m.mint_owner {
        let dust = token_amount(&a.seller_base_ata)?;
        token_burn(&a.base_token_program, &a.seller_base_ata, &a.mint, &a.seller, dust, m.decimals, &[seeds])?;
        token_close(&a.base_token_program, &a.seller_base_ata, &treasury_ai, &a.seller, &[seeds])?;
    }
    if a.seller_wsol_ata.owner == &SPL_TOKEN {
        token_close(&a.quote_token_program, &a.seller_wsol_ata, &treasury_ai, &a.seller, &[seeds])?;
    }
    let l = a.seller.lamports();
    sol_transfer(&a.system_program.to_account_info(), &a.seller, &treasury_ai, l, &[seeds])?;
    if a.diamond.owner == &crate::ID && !a.diamond.data_is_empty() {
        let dm = DiamondMarket::try_deserialize(&mut &a.diamond.try_borrow_data()?[..])?;
        require!(dm.open_loans == 0 && dm.debt == 0 && dm.collateral == 0, VouchError::MarketBusy);
        close_program_account(&a.diamond, &treasury_ai)?;
    }
    emit!(MarketReclaimed { slot: n.slot, ts: n.ts, mint: m.mint, lamports: a.treasury.lamports() - before });
    Ok(())
}

#[derive(Accounts)]
pub struct SetManipK<'info> {
    pub authority: Signer<'info>,
    #[account(seeds = [SEED_CONFIG], bump = config.bump)]
    pub config: Box<Account<'info, Config>>,
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_ORACLE, market.key().as_ref()], bump = market.oracle_bump)]
    pub oracle: AccountLoader<'info, Oracle>,
}

/// Manipulation cap k (bps). Admin (48 h Squads timelock) sets any value up to
/// MAX_MANIP_K_BPS; guardian and attestor may only lower it.
pub fn handle_set_manip_k(ctx: Context<SetManipK>, k_bps: u16) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let who = a.authority.key();
    let c = &a.config;
    require!(k_bps <= MAX_MANIP_K_BPS, VouchError::ParamOutOfBounds);
    require!(a.oracle.as_ref().data_len() >= ORACLE_LEN, VouchError::OracleNotMigrated);
    let mut o = a.oracle.load_mut()?;
    let old = o.manip_k_bps;
    if who != c.admin {
        require!(who == c.guardian || who == c.risk_attestor, VouchError::Unauthorized);
        require!(k_bps <= old, VouchError::NotTightening);
    }
    o.manip_k_bps = k_bps;
    emit!(ManipKSet { slot: n.slot, ts: n.ts, market: a.market.key(), old_k_bps: old, new_k_bps: k_bps, by: who });
    Ok(())
}

#[derive(Accounts)]
pub struct MigrateOracle<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    /// CHECK: v1 or v2 Oracle PDA; owner and discriminator checked in code (a v1
    /// account is too short for AccountLoader)
    #[account(mut, seeds = [SEED_ORACLE, market.key().as_ref()], bump = market.oracle_bump)]
    pub oracle: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Permissionless: grow a v1 Oracle to the v2 layout (confirmation ring,
/// manipulation k, dislocation budget). The payer funds the extra rent.
pub fn handle_migrate_oracle(ctx: Context<MigrateOracle>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let ai = a.oracle.to_account_info();
    require_keys_eq!(*ai.owner, crate::ID, VouchError::BadOwner);
    let old_len = ai.data_len();
    require!(old_len == ORACLE_V1_LEN, VouchError::BadAddress);
    require!(ai.try_borrow_data()?[..8] == *Oracle::DISCRIMINATOR, VouchError::BadAddress);
    let need = Rent::get()?.minimum_balance(ORACLE_LEN).saturating_sub(ai.lamports());
    if need > 0 {
        sol_transfer(&a.system_program.to_account_info(), &a.payer.to_account_info(), &ai, need, &[])?;
    }
    ai.resize(ORACLE_LEN)?;
    let mut d = ai.try_borrow_mut_data()?;
    let o: &mut Oracle = anchor_lang::__private::bytemuck::from_bytes_mut(&mut d[8..ORACLE_LEN]);
    require_keys_eq!(o.market, a.market.key(), VouchError::BadAddress);
    o.init_v2();
    emit!(OracleMigrated { slot: n.slot, ts: n.ts, market: a.market.key(), old_len: old_len as u32, new_len: ORACLE_LEN as u32 });
    Ok(())
}

// ------------------------------------------------------------------ layout migrations
// Pool and Market grew at their end for the owner spec of 2026-12-14 (FreshBudget, stored
// Backing/DiamondMarket bumps). An account written by the earlier layout is too short for
// `Account<T>`: every instruction that loads it fails with AccountDidNotDeserialize, without
// touching state, until it is migrated. Both migrations are permissionless (the payer funds
// the extra rent), only grow, write only the appended bytes and do nothing on an account
// that already has the current layout.

/// Top up `ai` to the rent minimum of `new_len` from `payer`, then grow it (zero-filled).
fn grow<'info>(sys: &AccountInfo<'info>, payer: &AccountInfo<'info>, ai: &AccountInfo<'info>, new_len: usize) -> Result<()> {
    let need = Rent::get()?.minimum_balance(new_len).saturating_sub(ai.lamports());
    sol_transfer(sys, payer, ai, need, &[])?;
    ai.resize(new_len)?;
    Ok(())
}

/// Owner and discriminator of a program account read as raw bytes; returns its length.
fn raw_account_len(ai: &AccountInfo, disc: &[u8]) -> Result<usize> {
    require_keys_eq!(*ai.owner, crate::ID, VouchError::BadOwner);
    let d = ai.try_borrow_data()?;
    require!(d.len() >= 8 && d[..8] == *disc, VouchError::BadAddress);
    Ok(d.len())
}

#[derive(Accounts)]
pub struct MigratePool<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    /// CHECK: the Pool PDA in either layout (a v1 account is too short for `Account<Pool>`);
    /// owner, discriminator and length checked in code
    #[account(mut, seeds = [SEED_POOL], bump)]
    pub pool: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Permissionless: grow a v1 Pool to POOL_LEN. The appended fields start at zero
/// (`young_debt` 0 is exact: the v1 program never lent on a coin younger than 7 days;
/// sweeps off until `set_fresh_sweep`), except `fresh_bump`, the FreshBudget PDA's
/// canonical bump.
pub fn handle_migrate_pool(ctx: Context<MigratePool>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let ai = a.pool.to_account_info();
    let old_len = raw_account_len(&ai, Pool::DISCRIMINATOR)?;
    if old_len == POOL_LEN {
        return Ok(());
    }
    require!(old_len == POOL_V1_LEN, VouchError::BadAddress);
    grow(&a.system_program.to_account_info(), &a.payer.to_account_info(), &ai, POOL_LEN)?;
    let fresh_bump = Pubkey::find_program_address(&[SEED_FRESH_BUDGET, ai.key.as_ref()], &crate::ID).1;
    let mut d = ai.try_borrow_mut_data()?;
    d[POOL_V1_LEN..].fill(0);
    d[POOL_FRESH_BUMP_OFFSET] = fresh_bump;
    emit!(LayoutMigrated { slot: n.slot, ts: n.ts, kind: 0, account: ai.key(), old_len: old_len as u32, new_len: POOL_LEN as u32 });
    Ok(())
}

#[derive(Accounts)]
pub struct MigrateMarket<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    /// CHECK: a Market PDA in either layout; owner, discriminator, length and the
    /// ["market", mint] address (mint read from the account) checked in code
    #[account(mut)]
    pub market: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

/// Permissionless: grow a v1 Market to MARKET_LEN and store the canonical bumps of the
/// coin's Backing and DiamondMarket PDAs, as `list_market` does.
pub fn handle_migrate_market(ctx: Context<MigrateMarket>) -> Result<()> {
    let n = now()?;
    let a = ctx.accounts;
    let ai = a.market.to_account_info();
    let old_len = raw_account_len(&ai, Market::DISCRIMINATOR)?;
    if old_len == MARKET_LEN {
        return Ok(());
    }
    require!(old_len == MARKET_V1_LEN, VouchError::BadAddress);
    // mint is the first field
    let mint = Pubkey::new_from_array(ai.try_borrow_data()?[8..40].try_into().unwrap());
    let (expect, _) = Pubkey::find_program_address(&[SEED_MARKET, mint.as_ref()], &crate::ID);
    require_keys_eq!(ai.key(), expect, VouchError::BadAddress);
    grow(&a.system_program.to_account_info(), &a.payer.to_account_info(), &ai, MARKET_LEN)?;
    let backing_bump = Pubkey::find_program_address(&[SEED_BACKING, mint.as_ref()], &crate::ID).1;
    let diamond_bump = Pubkey::find_program_address(&[SEED_DIAMOND, ai.key.as_ref()], &crate::ID).1;
    let mut d = ai.try_borrow_mut_data()?;
    d[MARKET_V1_LEN] = backing_bump;
    d[MARKET_V1_LEN + 1] = diamond_bump;
    emit!(LayoutMigrated { slot: n.slot, ts: n.ts, kind: 1, account: ai.key(), old_len: old_len as u32, new_len: MARKET_LEN as u32 });
    Ok(())
}
