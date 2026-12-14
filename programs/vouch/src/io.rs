//! Shared account groups: the market price set (read-only pump accounts) and
//! the sale set (writable pump accounts + seller PDA accounts, §6.7).
use crate::constants::*;
use crate::error::VouchError;
use crate::mint_check::{recheck_mint, MintInfo};
use crate::pump::*;
use crate::state::*;
use anchor_lang::prelude::*;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::Token;
use anchor_spl::token_interface::TokenInterface;

/// Market + oracle + the canonical pool read set. Pump accounts are read-only
/// so pricing never write-locks the pool.
#[derive(Accounts)]
pub struct PriceAccounts<'info> {
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_ORACLE, market.key().as_ref()], bump = market.oracle_bump)]
    pub oracle: AccountLoader<'info, Oracle>,
    /// CHECK: canonical PumpSwap pool stored at listing; owner + discriminator checked on read
    #[account(address = market.amm_pool)]
    pub amm_pool: UncheckedAccount<'info>,
    /// CHECK: pool base vault (address from Market)
    #[account(address = market.base_vault)]
    pub pool_base_vault: UncheckedAccount<'info>,
    /// CHECK: pool quote vault (address from Market)
    #[account(address = market.quote_vault)]
    pub pool_quote_vault: UncheckedAccount<'info>,
    /// CHECK: collateral mint; fingerprint re-checked on read
    #[account(address = market.mint)]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: AMM GlobalConfig (constant address, owner + discriminator checked)
    #[account(address = AMM_GLOBAL_CONFIG)]
    pub amm_global: UncheckedAccount<'info>,
    /// CHECK: AMM FeeConfig (constant address, owner + discriminator checked)
    #[account(address = AMM_FEE_CONFIG)]
    pub amm_fee_config: UncheckedAccount<'info>,
    /// CHECK: the pool's LP mint; key checked against pool.lp_mint on read (locked LP share)
    pub lp_mint: UncheckedAccount<'info>,
}

/// Same price set with writable pump accounts plus everything `sell_v2` needs.
#[derive(Accounts)]
pub struct SaleAccounts<'info> {
    #[account(mut, seeds = [SEED_MARKET, market.mint.as_ref()], bump = market.bump)]
    pub market: Box<Account<'info, Market>>,
    #[account(mut, seeds = [SEED_ORACLE, market.key().as_ref()], bump = market.oracle_bump)]
    pub oracle: AccountLoader<'info, Oracle>,
    /// CHECK: canonical pool (address from Market)
    #[account(mut, address = market.amm_pool)]
    pub amm_pool: UncheckedAccount<'info>,
    /// CHECK: pool base vault
    #[account(mut, address = market.base_vault)]
    pub pool_base_vault: UncheckedAccount<'info>,
    /// CHECK: pool quote vault
    #[account(mut, address = market.quote_vault)]
    pub pool_quote_vault: UncheckedAccount<'info>,
    /// CHECK: collateral mint
    #[account(address = market.mint)]
    pub mint: UncheckedAccount<'info>,
    /// CHECK: AMM GlobalConfig
    #[account(address = AMM_GLOBAL_CONFIG)]
    pub amm_global: UncheckedAccount<'info>,
    /// CHECK: AMM FeeConfig
    #[account(address = AMM_FEE_CONFIG)]
    pub amm_fee_config: UncheckedAccount<'info>,
    /// CHECK: data-less system-owned seller PDA ["seller", market]
    #[account(mut, address = market.seller)]
    pub seller: UncheckedAccount<'info>,
    /// CHECK: seller base ATA (pre-created at listing)
    #[account(mut, address = market.seller_base_ata)]
    pub seller_base_ata: UncheckedAccount<'info>,
    /// CHECK: seller WSOL ATA (pre-created at listing, closed + re-created per sale)
    #[account(mut, address = market.seller_wsol_ata)]
    pub seller_wsol_ata: UncheckedAccount<'info>,
    /// CHECK: AMM user_volume_accumulator of the seller (pre-created, D16)
    #[account(mut, address = market.seller_uva)]
    pub seller_uva: UncheckedAccount<'info>,
    /// CHECK: WSOL ATA of one of GlobalConfig.buyback_fee_recipients; membership verified in code
    #[account(mut)]
    pub buyback_recipient_ata: UncheckedAccount<'info>,
    /// CHECK: AMM ["__event_authority"]; re-derived in code
    pub amm_event_authority: UncheckedAccount<'info>,
    /// CHECK: pump AMM program
    #[account(address = PUMP_AMM)]
    pub amm_program: UncheckedAccount<'info>,
    #[account(address = market.mint_owner)]
    pub base_token_program: Interface<'info, TokenInterface>,
    pub quote_token_program: Program<'info, Token>,
    /// CHECK: WSOL mint
    #[account(address = WSOL)]
    pub wsol_mint: UncheckedAccount<'info>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
    /// CHECK: the pool's LP mint; key checked against pool.lp_mint on read (locked LP share)
    pub lp_mint: UncheckedAccount<'info>,
}

/// Live pricing inputs read in-instruction.
pub struct Px {
    pub snap: PoolSnapshot,
    pub p_mid: u128,
    pub mint: MintInfo,
    pub global: AmmGlobal,
    /// f_a, bps: the per-side fee an attacker cannot recapture (pump::attack_fee_bps)
    pub attack_fee_bps: u64,
    /// share of the pool's LP still outstanding (could recapture lp fees), bps; 10_000 when
    /// the LP mint was not read
    pub lp_outstanding_bps: u64,
}

impl Px {
    /// R_locked at the anchor price p_ref (`risk::reserve_at_anchor` on the constant-product
    /// reserve, scaled by the locked LP share): what the sale window and the add_collateral
    /// bound size on, so a dump cannot shrink them.
    pub fn r_locked_at(&self, p_ref: u128) -> Result<u64> {
        self.r_locked_of(crate::risk::reserve_at_anchor(self.snap.r_real, self.snap.qe, self.p_mid, p_ref)?)
    }
    /// `r_locked_at` from a reserve already priced at the anchor (`Prices::r_ref`).
    pub fn r_locked_of(&self, r_ref: u64) -> Result<u64> {
        crate::math::bps_floor(r_ref, BPS - self.lp_outstanding_bps)
    }
    /// R_locked at the guard price p_guard = min(p_mid, TWAP30, stable price)
    /// (`risk::reserve_at_price` on the constant-product reserve, scaled by the locked LP
    /// share): the open-time manipulation cap sizes on this, so a same-slot pump (which lifts
    /// R_real and p_mid together) cannot raise it, nor can a pump held through a listing (the
    /// stable price starts at min(spot, screener reference) and rises ≤ 6%/h), while a dump
    /// below them still lowers it (review 9 follow-up).
    pub fn r_locked_guarded(&self, prices: &Prices) -> Result<u64> {
        let p_guard = prices.twap30.unwrap_or(self.p_mid).min(self.p_mid).min(prices.p_stable);
        self.r_locked_of(crate::risk::reserve_at_price(self.snap.r_real, self.snap.qe, self.p_mid, p_guard)?)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn read_px(
    market: &Market,
    amm_pool: &AccountInfo,
    base_vault: &AccountInfo,
    quote_vault: &AccountInfo,
    mint: &AccountInfo,
    amm_global: &AccountInfo,
    fee_config: &AccountInfo,
    lp_mint: Option<&AccountInfo>,
) -> Result<Px> {
    let pool = AmmPool::load(amm_pool)?;
    require_keys_eq!(pool.pool_base_token_account, market.base_vault, VouchError::BadAddress);
    require_keys_eq!(pool.pool_quote_token_account, market.quote_vault, VouchError::BadAddress);
    let mint_info = recheck_mint(mint, &market.mint_owner, market.ext_fingerprint)?;
    let global = AmmGlobal::load(amm_global)?;
    check_external(fee_config, &PUMP_FEES, &DISC_FEE_CONFIG)?;
    let b = token_amount(base_vault)?;
    let v = token_amount(quote_vault)?;
    let fc = fee_config.try_borrow_data()?;
    let snap = PoolSnapshot::build(&pool, b, v, mint_info.supply, &global, &fc)?;
    // caps are 0 without the LP mint (list_market, crank_prices do not need them)
    let (locked, attack_fee_bps) = match lp_mint {
        Some(_) => {
            let locked = lp_locked_bps(&pool, lp_mint)?;
            (locked, attack_fee_bps(&fc, locked)?)
        }
        None => (0, 0),
    };
    let p_mid = snap.p_mid_q64()?;
    Ok(Px { snap, p_mid, mint: mint_info, global, attack_fee_bps, lp_outstanding_bps: BPS - locked })
}

impl<'info> PriceAccounts<'info> {
    pub fn px(&self) -> Result<Px> {
        read_px(
            &self.market,
            &self.amm_pool,
            &self.pool_base_vault,
            &self.pool_quote_vault,
            &self.mint,
            &self.amm_global,
            &self.amm_fee_config,
            Some(&self.lp_mint),
        )
    }
    pub fn observe(&mut self, px: &Px) -> Result<Prices> {
        let k = self.market.key();
        observe(k, &mut self.market, &self.oracle, px)
    }
}

impl<'info> SaleAccounts<'info> {
    pub fn px(&self) -> Result<Px> {
        read_px(
            &self.market,
            &self.amm_pool,
            &self.pool_base_vault,
            &self.pool_quote_vault,
            &self.mint,
            &self.amm_global,
            &self.amm_fee_config,
            Some(&self.lp_mint),
        )
    }
    pub fn observe(&mut self, px: &Px) -> Result<Prices> {
        let k = self.market.key();
        observe(k, &mut self.market, &self.oracle, px)
    }

    /// Re-derive the event authority and check the buyback recipient against
    /// GlobalConfig.buyback_fee_recipients (09 §3.2). Only pump's sell-disabled bit
    /// stops a sale; create-pool/deposit/withdraw/buy flags do not (N-3).
    pub fn validate_venue(&self) -> Result<()> {
        require_keys_eq!(self.amm_event_authority.key(), amm_event_authority(), VouchError::BadAddress);
        let g = self.amm_global.try_borrow_data()?;
        require!(!AmmGlobal::parse(&g).sell_disabled(), VouchError::VenueDisabled);
        // Accept any SPL Token WSOL account owned by a listed recipient (the
        // live ones are their ATAs; pump itself only needs a token account).
        let acc = &self.buyback_recipient_ata;
        require_keys_eq!(*acc.owner, SPL_TOKEN, VouchError::BadBuybackRecipient);
        let (owner, mint) = token_owner_mint(acc)?;
        require_keys_eq!(mint, WSOL, VouchError::BadBuybackRecipient);
        let ok = (0..8).any(|i| {
            let r = AmmGlobal::buyback_recipient(&g, i);
            r != Pubkey::default() && r == owner
        });
        require!(ok, VouchError::BadBuybackRecipient);
        Ok(())
    }
}

/// Prices for decisions. Everything except `p_mid` comes from earlier slots.
pub struct Prices {
    pub p_mid: u128,
    /// clamped, spaced ring: borrowing power, dislocation anchor
    pub twap30: Option<u128>,
    /// unclamped TWAP_2m from the confirmation ring: liquidation/protection confirmations
    pub twap_conf: Option<u128>,
    /// origination staleness only (one raw sample; never a liquidation confirmation, H-1)
    pub last_prior: Option<(i64, u128)>,
    /// HARD/SOFT-1 confirmation: two prior-slot confirmation samples (Oracle::confirm_pair)
    pub p_confirm: Option<u128>,
    /// breach cure (R7-M1): the lower of the same two samples (Oracle::cure_pair)
    pub p_cure: Option<u128>,
    /// keeper-sale anchor (R6-M1/L1, `Oracle::sale_anchor`): the median of the three newest
    /// earlier-slot confirmation samples, all ≤ 15 s old; the confirmation pair on a young
    /// ring; `None` = stale
    pub p_sale_anchor: Option<u128>,
    /// the newest earlier-slot confirmation sample, ≤ 15 s old: decides and prices the
    /// confirmed-slide floor of HARD/Expiry sales (K-22, `sale_min_out`)
    pub p_sale_newest: Option<u128>,
    pub p_stable: u128,
    pub appended: bool,
    pub twap30_now: u128,
    pub manip_k_bps: u16,
    /// max(p_mid, TWAP30): the slow anchor the sale window and the R gate price at
    pub p_ref: u128,
    /// real quote reserve at `p_ref` (`risk::reserve_at_anchor`): the R gate, and the sale
    /// window through `Px::r_locked_of` (one square root per instruction, CU)
    pub r_ref: u64,
}

/// Read prior-slot TWAPs/last first, then record this observation (§4.2).
pub fn observe(market_key: Pubkey, market: &mut Market, oracle: &AccountLoader<Oracle>, px: &Px) -> Result<Prices> {
    let clock = Clock::get()?;
    require!(oracle.as_ref().data_len() >= ORACLE_LEN, VouchError::OracleNotMigrated);
    let mut o = oracle.load_mut()?;
    require_keys_eq!(o.market, market_key, VouchError::BadAddress);
    let twap30 = o.twap(TWAP30_S, clock.slot);
    let last_prior = o.last_prior(clock.slot);
    // one pass over the confirmation ring: TWAP_2m, the HARD/SOFT-1 confirmation (the
    // higher of the two newest samples), the breach-cure price (the lower) and the sale anchor
    let c = o.conf_reads(TWAP2M_S, clock.slot, clock.unix_timestamp);
    let twap_conf = c.twap_conf;
    let (p_confirm, p_cure) = (c.pair.map(|(a, b)| a.max(b)), c.pair.map(|(a, b)| a.min(b)));
    let r = o.observe_with(clock.slot, clock.unix_timestamp, px.p_mid, twap30, twap_conf)?;
    // R gate (M-4, F-4): evaluated on R_ref = R·√(max(p_mid, TWAP30)/p_mid), the reserve
    // at the slow anchor price, so a dump (R and p_mid fall together) does not read as
    // a thin pool while an LP withdrawal (R falls at the same price) still does. A run
    // of R_ref < 150 SOL resets seasoning only once it has lasted ≥ 60 s with no
    // healthy observation in between.
    let p_ref = twap30.unwrap_or(px.p_mid).max(px.p_mid);
    let r_gate = crate::risk::reserve_at_anchor(px.snap.r_real, px.snap.qe, px.p_mid, p_ref)?;
    if r_gate < MIN_R_LAMPORTS {
        if o.r_low_since == 0 {
            o.r_low_since = clock.unix_timestamp;
        } else if clock.unix_timestamp - o.r_low_since >= MIN_OBS_SPACING_S {
            market.update_gate(r_gate, clock.unix_timestamp);
        }
    } else {
        o.r_low_since = 0;
        market.update_gate(r_gate, clock.unix_timestamp);
    }
    Ok(Prices {
        p_mid: px.p_mid,
        twap30,
        twap_conf,
        last_prior,
        p_confirm,
        p_cure,
        p_sale_anchor: c.sale_anchor,
        p_sale_newest: c.newest,
        p_stable: r.p_stable_q64,
        appended: r.appended,
        twap30_now: r.twap30_q64,
        // a k stored before MAX_MANIP_K_BPS was lowered (review 9 R9-I1) reads as the ceiling
        manip_k_bps: o.manip_k_bps.min(MAX_MANIP_K_BPS),
        p_ref,
        r_ref: r_gate,
    })
}
