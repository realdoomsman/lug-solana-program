//! pump / PumpSwap / pump-fees account readers and the shared exit quote
//! (SPEC §4.1, 09 §2, §5.2). External accounts are owner-, discriminator- and
//! address-checked, then read by offset with zero padding for short legacy
//! layouts (never the raw IDL `Account<T>`).
use crate::constants::*;
use crate::error::VouchError;
use crate::math::*;
use anchor_lang::prelude::*;

// ------------------------------------------------------------------ byte readers
#[inline]
pub fn rd_u8(d: &[u8], off: usize) -> u8 {
    d.get(off).copied().unwrap_or(0)
}
#[inline]
pub fn rd_u16(d: &[u8], off: usize) -> u16 {
    u16::from_le_bytes(rd_bytes(d, off))
}
#[inline]
pub fn rd_u32(d: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(rd_bytes(d, off))
}
#[inline]
pub fn rd_u64(d: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(rd_bytes(d, off))
}
#[inline]
pub fn rd_u128(d: &[u8], off: usize) -> u128 {
    u128::from_le_bytes(rd_bytes(d, off))
}
#[inline]
pub fn rd_i128(d: &[u8], off: usize) -> i128 {
    i128::from_le_bytes(rd_bytes(d, off))
}
#[inline]
pub fn rd_pubkey(d: &[u8], off: usize) -> Pubkey {
    Pubkey::new_from_array(rd_bytes(d, off))
}
/// `N` bytes at `off`, zero-padded past the end of `d`. The in-bounds case is one fixed-size
/// copy (CU: a byte loop with a bounds check per byte cost ~5× more on SBF).
#[inline]
fn rd_bytes<const N: usize>(d: &[u8], off: usize) -> [u8; N] {
    let mut b = [0u8; N];
    match off.checked_add(N).and_then(|end| d.get(off..end)) {
        Some(s) => b.copy_from_slice(s),
        None => {
            for (i, o) in b.iter_mut().enumerate() {
                *o = d.get(off.wrapping_add(i)).copied().unwrap_or(0);
            }
        }
    }
    b
}

/// Owner + discriminator check for an external Anchor account.
pub fn check_external(ai: &AccountInfo, owner: &Pubkey, disc: &[u8; 8]) -> Result<()> {
    require_keys_eq!(*ai.owner, *owner, VouchError::BadOwner);
    let d = ai.try_borrow_data()?;
    require!(d.len() >= 8, VouchError::AccountTooShort);
    require!(&d[..8] == disc, VouchError::BadDiscriminator);
    Ok(())
}

// ------------------------------------------------------------------ PDAs
pub fn pool_authority(mint: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"pool-authority", mint.as_ref()], &PUMP).0
}
/// Canonical PumpSwap pool: `["pool", u16_le(0), pool_authority(mint), mint, WSOL]` @ AMM.
pub fn canonical_pool(mint: &Pubkey) -> (Pubkey, Pubkey) {
    let auth = pool_authority(mint);
    let pool = Pubkey::find_program_address(
        &[b"pool", &0u16.to_le_bytes(), auth.as_ref(), mint.as_ref(), WSOL.as_ref()],
        &PUMP_AMM,
    )
    .0;
    (pool, auth)
}
pub fn bonding_curve(mint: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"bonding-curve", mint.as_ref()], &PUMP).0
}
pub fn amm_uva(user: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"user_volume_accumulator", user.as_ref()], &PUMP_AMM).0
}
pub fn amm_event_authority() -> Pubkey {
    AMM_EVENT_AUTHORITY
}
pub fn sharing_config(mint: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"sharing-config", mint.as_ref()], &PUMP_FEES).0
}
pub fn ata(owner: &Pubkey, mint: &Pubkey, token_program: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(
        &[owner.as_ref(), token_program.as_ref(), mint.as_ref()],
        &ATA_PROGRAM,
    )
    .0
}

// ------------------------------------------------------------------ AMM Pool (09 §2.3)
#[derive(Clone, Copy, Debug, Default)]
pub struct AmmPool {
    pub index: u16,
    pub creator: Pubkey,
    pub base_mint: Pubkey,
    pub quote_mint: Pubkey,
    pub lp_mint: Pubkey,
    pub pool_base_token_account: Pubkey,
    pub pool_quote_token_account: Pubkey,
    pub lp_supply: u64,
    pub coin_creator: Pubkey,
    pub is_mayhem_mode: bool,
    pub is_cashback_coin: bool,
    pub virtual_quote_reserves: i128,
    pub creator_fee_bps: u64,
    pub is_holder_reward: bool,
    pub protocol_fees: u64,
    pub creator_fees: u64,
}

impl AmmPool {
    pub fn parse(d: &[u8]) -> Self {
        AmmPool {
            index: rd_u16(d, 9),
            creator: rd_pubkey(d, 11),
            base_mint: rd_pubkey(d, 43),
            quote_mint: rd_pubkey(d, 75),
            lp_mint: rd_pubkey(d, 107),
            pool_base_token_account: rd_pubkey(d, 139),
            pool_quote_token_account: rd_pubkey(d, 171),
            lp_supply: rd_u64(d, 203),
            coin_creator: rd_pubkey(d, 211),
            is_mayhem_mode: rd_u8(d, 243) != 0,
            is_cashback_coin: rd_u8(d, 244) != 0,
            virtual_quote_reserves: rd_i128(d, 245),
            creator_fee_bps: rd_u64(d, 261),
            is_holder_reward: rd_u8(d, 270) != 0,
            protocol_fees: rd_u64(d, 271),
            creator_fees: rd_u64(d, 279),
        }
    }
    pub fn load(ai: &AccountInfo) -> Result<Self> {
        check_external(ai, &PUMP_AMM, &DISC_AMM_POOL)?;
        let d = ai.try_borrow_data()?;
        require!(d.len() >= 243, VouchError::AccountTooShort);
        Ok(Self::parse(&d))
    }
}

// ------------------------------------------------------------------ AMM GlobalConfig (09 §2.4)
#[derive(Clone, Copy, Debug, Default)]
pub struct AmmGlobal {
    pub disable_flags: u8,
    pub creator_fee_configurable: bool,
    pub max_configurable_creator_fee_bps: u64,
}
pub const AMM_GLOBAL_BUYBACK_OFF: usize = 643;
/// `GlobalConfig.disable_flags` bit 4 = sell disabled (pump_amm IDL: bit 0 create
/// pool, 1 deposit, 2 withdraw, 3 buy, 4 sell). Only this bit stops VOUCH sales (N-3).
pub const AMM_DISABLE_SELL: u8 = 1 << 4;

impl AmmGlobal {
    pub fn parse(d: &[u8]) -> Self {
        AmmGlobal {
            disable_flags: rd_u8(d, 56),
            creator_fee_configurable: rd_u8(d, 940) != 0,
            max_configurable_creator_fee_bps: rd_u64(d, 941),
        }
    }
    pub fn load(ai: &AccountInfo) -> Result<Self> {
        require_keys_eq!(ai.key(), AMM_GLOBAL_CONFIG, VouchError::BadAddress);
        check_external(ai, &PUMP_AMM, &DISC_AMM_GLOBAL_CONFIG)?;
        Ok(Self::parse(&ai.try_borrow_data()?))
    }
    /// `GlobalConfig.buyback_fee_recipients[i]`
    pub fn buyback_recipient(d: &[u8], i: usize) -> Pubkey {
        rd_pubkey(d, AMM_GLOBAL_BUYBACK_OFF + 32 * i)
    }
    /// Pump has disabled `sell` (the only venue VOUCH sells on).
    pub fn sell_disabled(&self) -> bool {
        self.disable_flags & AMM_DISABLE_SELL != 0
    }
}

// ------------------------------------------------------------------ fee tiers (09 §2.5)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fees {
    pub lp_bps: u64,
    pub protocol_bps: u64,
    pub creator_bps: u64,
}

/// Select the AMM fee tier for `mcap` from a pump-fees FeeConfig: the last tier
/// with threshold <= mcap, tiers[0] if below all, flat fees if no tiers.
pub fn select_fee_tier(d: &[u8], mcap: u128) -> Result<Fees> {
    let flat = Fees { lp_bps: rd_u64(d, 41), protocol_bps: rd_u64(d, 49), creator_bps: rd_u64(d, 57) };
    let n = rd_u32(d, 65) as usize;
    if n == 0 {
        return Ok(flat);
    }
    require!(d.len() >= 69 + 40 * n, VouchError::AccountTooShort);
    let tier_at = |i: usize| {
        let o = 69 + 40 * i;
        Fees { lp_bps: rd_u64(d, o + 16), protocol_bps: rd_u64(d, o + 24), creator_bps: rd_u64(d, o + 32) }
    };
    let mut chosen = tier_at(0);
    for i in 0..n {
        let thr = rd_u128(d, 69 + 40 * i);
        if mcap >= thr {
            chosen = tier_at(i);
        } else {
            break;
        }
    }
    Ok(chosen)
}

/// Share of the pool's LP (bps) that can never claim lp fees back: pool.lp_supply
/// counts every LP token the pool issued, the LP mint's supply only the ones still
/// in someone's wallet. Pump's migration burns its LP (mainnet: mint supply 0.6% of
/// lp_supply on the ANSEM pool), so close to 100% is locked on canonical pools.
/// `None` (LP mint not supplied) counts as 0% locked.
pub fn lp_locked_bps(pool: &AmmPool, lp_mint: Option<&AccountInfo>) -> Result<u64> {
    let Some(m) = lp_mint else { return Ok(0) };
    require_keys_eq!(m.key(), pool.lp_mint, VouchError::BadAddress);
    require!(*m.owner == SPL_TOKEN || *m.owner == TOKEN_2022, VouchError::BadOwner);
    let d = m.try_borrow_data()?;
    require!(d.len() >= 82 && d[45] == 1, VouchError::AccountTooShort);
    let outstanding = rd_u64(&d, 36);
    if pool.lp_supply == 0 {
        return Ok(0);
    }
    let locked = pool.lp_supply.saturating_sub(outstanding) as u128;
    Ok((locked * BPS as u128 / pool.lp_supply as u128) as u64)
}

/// f_a: the fee an attacker pays per side and cannot recapture (docs/oracle-attack.md):
/// protocol + lp × locked share, minimised over every fee tier (the flat fee when
/// there are none). The creator fee is excluded (a creator-attacker collects it).
/// The minimum over tiers means an mcap move or a creator fee change can never
/// push the cost below the f used.
pub fn attack_fee_bps(d: &[u8], lp_locked_bps: u64) -> Result<u64> {
    let f = |lp: u64, pro: u64| pro + lp * lp_locked_bps / BPS;
    let n = rd_u32(d, 65) as usize;
    if n == 0 {
        return Ok(f(rd_u64(d, 41), rd_u64(d, 49)));
    }
    require!(d.len() >= 69 + 40 * n, VouchError::AccountTooShort);
    Ok((0..n)
        .map(|i| {
            let o = 69 + 40 * i;
            f(rd_u64(d, o + 16), rd_u64(d, o + 24))
        })
        .min()
        .unwrap_or(0))
}

// ------------------------------------------------------------------ exit quote (§4.1)
/// Everything the quote needs, read from accounts in the same instruction.
#[derive(Clone, Copy, Debug, Default)]
pub struct PoolSnapshot {
    /// B: pool base vault amount
    pub base: u64,
    /// V: pool quote vault amount
    pub quote_vault: u64,
    /// Qe = V + vqr (effective quote reserves)
    pub qe: u128,
    /// R_real = V - protocol_fees - creator_fees
    pub r_real: u64,
    pub fees: Fees,
    /// live creator bps (pool override if configurable, else tier)
    pub cre_bps_live: u64,
    /// worst-case creator bps for origination (§4.4)
    pub cre_bps_worst: u64,
    pub has_coin_creator: bool,
    pub mcap: u128,
    pub supply: u64,
}

impl PoolSnapshot {
    pub fn build(
        pool: &AmmPool,
        base: u64,
        quote_vault: u64,
        mint_supply: u64,
        global: &AmmGlobal,
        fee_config: &[u8],
    ) -> Result<Self> {
        require!(base > 0, VouchError::NotSellable);
        let qe_i = (quote_vault as i128)
            .checked_add(pool.virtual_quote_reserves)
            .ok_or_else(err_math)?;
        require!(qe_i > 0, VouchError::NotSellable);
        let qe = qe_i as u128;
        let r_real = quote_vault
            .saturating_sub(pool.protocol_fees)
            .saturating_sub(pool.creator_fees);
        let supply = if pool.is_mayhem_mode { MAYHEM_SUPPLY } else { mint_supply };
        let mcap = mul_div_floor(qe, supply as u128, base as u128)?;
        let fees = select_fee_tier(fee_config, mcap)?;
        let cre_bps_live = if global.creator_fee_configurable && pool.creator_fee_bps > 0 {
            pool.creator_fee_bps
        } else {
            fees.creator_bps
        };
        let cre_bps_worst = cre_bps_live.max(global.max_configurable_creator_fee_bps);
        Ok(PoolSnapshot {
            base,
            quote_vault,
            qe,
            r_real,
            fees,
            cre_bps_live,
            cre_bps_worst,
            has_coin_creator: pool.coin_creator != Pubkey::default(),
            mcap,
            supply: mint_supply,
        })
    }

    /// The same pool after a trade in this instruction (F-3): fresh vault balances and
    /// the re-read pool account, so Qe and R_real reflect this trade's parked protocol
    /// and creator fees and any vqr change. The fee tier is kept from the pre-trade read
    /// (post-sale health only).
    pub fn after_trade(&self, pool: &AmmPool, base: u64, quote_vault: u64) -> Self {
        let qe = (quote_vault as i128).saturating_add(pool.virtual_quote_reserves).max(1) as u128;
        let r_real = quote_vault.saturating_sub(pool.protocol_fees).saturating_sub(pool.creator_fees);
        PoolSnapshot { base: base.max(1), quote_vault, qe, r_real, ..*self }
    }

    /// p_mid = Qe / B as q64.64 lamports per base unit.
    pub fn p_mid_q64(&self) -> Result<u128> {
        mul_div_floor(self.qe, Q64, self.base as u128)
    }

    pub fn gross(&self, q: u64) -> Result<u64> {
        to_u64(mul_div_floor(self.qe, q as u128, (self.base as u128) + (q as u128))?)
    }

    /// Exact pump `sell_v2` net output for `q` base units with creator bps `cre`.
    /// Returns (net, sellable): `sellable` is false when gross - lp > R_real.
    pub fn quote_with(&self, q: u64, cre: u64) -> Result<(u64, bool)> {
        if q == 0 {
            return Ok((0, true));
        }
        self.net_of_gross(self.gross(q)?, cre)
    }

    /// Net output and sellability for a given gross quote amount (fees ceil per fee).
    pub fn net_of_gross(&self, gross: u64, cre: u64) -> Result<(u64, bool)> {
        let lp = bps_ceil(gross, self.fees.lp_bps)?;
        let pro = bps_ceil(gross, self.fees.protocol_bps)?;
        let cr = if self.has_coin_creator { bps_ceil(gross, cre)? } else { 0 };
        let out_wo_lp = gross.saturating_sub(lp);
        let sellable = out_wo_lp <= self.r_real;
        let capped = out_wo_lp.min(self.r_real);
        Ok((capped.saturating_sub(pro).saturating_sub(cr), sellable))
    }

    /// Strict quote: errors if not fully sellable (origination, sale min_out).
    pub fn quote_sell(&self, q: u64) -> Result<u64> {
        let (net, ok) = self.quote_with(q, self.cre_bps_live)?;
        require!(ok, VouchError::NotSellable);
        Ok(net)
    }
    pub fn quote_sell_worst(&self, q: u64) -> Result<u64> {
        let (net, ok) = self.quote_with(q, self.cre_bps_worst)?;
        require!(ok, VouchError::NotSellable);
        Ok(net)
    }
    /// Valuation quote: clamps at R_real instead of failing (health checks).
    pub fn value(&self, q: u64) -> Result<u64> {
        Ok(self.quote_with(q, self.cre_bps_live)?.0)
    }

    pub fn all_in_fee_bps_worst(&self) -> u64 {
        self.fees.lp_bps + self.fees.protocol_bps + self.cre_bps_worst
    }
}

// ------------------------------------------------------------------ bonding curve (09 §2.1)
pub struct CurveFlags {
    pub complete: bool,
    pub creator: Pubkey,
    pub is_mayhem_mode: bool,
    pub is_cashback_coin: bool,
    pub is_holder_reward: bool,
}
pub fn load_curve(ai: &AccountInfo, mint: &Pubkey) -> Result<CurveFlags> {
    require_keys_eq!(ai.key(), bonding_curve(mint), VouchError::BadAddress);
    check_external(ai, &PUMP, &DISC_BONDING_CURVE)?;
    let d = ai.try_borrow_data()?;
    Ok(CurveFlags {
        complete: rd_u8(&d, 48) != 0,
        creator: rd_pubkey(&d, 49),
        is_mayhem_mode: rd_u8(&d, 81) != 0,
        is_cashback_coin: rd_u8(&d, 82) != 0,
        is_holder_reward: rd_u8(&d, 124) != 0,
    })
}

// ------------------------------------------------------------------ sharing config (09 §2.6)
/// Returns true when the config routes fees to `sink` irrevocably:
/// status Active, admin_revoked, `sink` a shareholder with share > 0.
pub fn sharing_config_routes_to(d: &[u8], mint: &Pubkey, sink: &Pubkey) -> bool {
    if d.len() < 80 || d[..8] != DISC_SHARING_CONFIG {
        return false;
    }
    if rd_u8(d, 10) != 1 || rd_pubkey(d, 11) != *mint || rd_u8(d, 75) != 1 {
        return false;
    }
    let n = rd_u32(d, 76) as usize;
    if n > 10 {
        return false;
    }
    (0..n).any(|i| {
        let o = 80 + 34 * i;
        rd_pubkey(d, o) == *sink && rd_u16(d, o + 32) > 0
    })
}

// ------------------------------------------------------------------ token readers
pub fn token_amount(ai: &AccountInfo) -> Result<u64> {
    require!(
        *ai.owner == SPL_TOKEN || *ai.owner == TOKEN_2022,
        VouchError::BadOwner
    );
    let d = ai.try_borrow_data()?;
    require!(d.len() >= 165, VouchError::AccountTooShort);
    Ok(rd_u64(&d, 64))
}
pub fn token_owner_mint(ai: &AccountInfo) -> Result<(Pubkey, Pubkey)> {
    require!(
        *ai.owner == SPL_TOKEN || *ai.owner == TOKEN_2022,
        VouchError::BadOwner
    );
    let d = ai.try_borrow_data()?;
    require!(d.len() >= 165, VouchError::AccountTooShort);
    Ok((rd_pubkey(&d, 32), rd_pubkey(&d, 0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fee_config_mainnet() -> Vec<u8> {
        // AMM FeeConfig tiers (09 §2.5): first three tiers are enough for the test
        let tiers: [(u128, u64, u64, u64); 3] = [
            (0, 2, 93, 30),
            (420_000_000_000, 20, 5, 95),
            (1_470_000_000_000, 20, 5, 90),
        ];
        let mut d = vec![0u8; 69 + 40 * tiers.len()];
        d[..8].copy_from_slice(&DISC_FEE_CONFIG);
        d[41..49].copy_from_slice(&25u64.to_le_bytes());
        d[49..57].copy_from_slice(&5u64.to_le_bytes());
        d[65..69].copy_from_slice(&(tiers.len() as u32).to_le_bytes());
        for (i, t) in tiers.iter().enumerate() {
            let o = 69 + 40 * i;
            d[o..o + 16].copy_from_slice(&t.0.to_le_bytes());
            d[o + 16..o + 24].copy_from_slice(&t.1.to_le_bytes());
            d[o + 24..o + 32].copy_from_slice(&t.2.to_le_bytes());
            d[o + 32..o + 40].copy_from_slice(&t.3.to_le_bytes());
        }
        d
    }

    /// 09 §6.2: mainnet `sell_v2` simulation, reproduced to the lamport.
    #[test]
    fn quote_matches_mainnet_sell_v2() {
        let pool = AmmPool {
            virtual_quote_reserves: 17_454_412_700,
            coin_creator: Pubkey::new_unique(),
            protocol_fees: 0,
            creator_fees: 0,
            ..Default::default()
        };
        let global = AmmGlobal { disable_flags: 0, creator_fee_configurable: true, max_configurable_creator_fee_bps: 300 };
        let snap = PoolSnapshot::build(
            &pool,
            118_853_695_577_820,
            134_474_119_454,
            966_997_156_790_281,
            &global,
            &fee_config_mainnet(),
        )
        .unwrap();
        let a = 2_793_638_473_308u64;
        assert_eq!(snap.gross(a).unwrap(), 3_489_048_041);
        assert_eq!(snap.fees, Fees { lp_bps: 20, protocol_bps: 5, creator_bps: 95 });
        assert_eq!(snap.quote_sell(a).unwrap(), 3_447_179_462);
        // worst creator fee 300 bps lowers the origination quote
        assert!(snap.quote_sell_worst(a).unwrap() < 3_447_179_462);
        // raw vault without vqr would be ~11.5% lower: effective reserves matter
        let p = snap.p_mid_q64().unwrap();
        assert!(p > 0);
    }

    /// F-3: after a sell that parks this sale's protocol and creator fees in the quote
    /// vault, R_real is the new vault minus the new parked fees. The old `with_vaults`
    /// (pre-sale fees + vault delta) overstated it by exactly the fees parked by the sale.
    #[test]
    fn after_trade_uses_the_post_sale_parked_fees() {
        let mut pool = AmmPool { virtual_quote_reserves: 1_000, coin_creator: Pubkey::new_unique(), protocol_fees: 7_000, creator_fees: 3_000, ..Default::default() };
        let global = AmmGlobal { disable_flags: 0, creator_fee_configurable: true, max_configurable_creator_fee_bps: 300 };
        let snap = PoolSnapshot::build(&pool, 1_000_000_000, 5_000_000_000, 10_000_000_000, &global, &fee_config_mainnet()).unwrap();
        assert_eq!(snap.r_real, 5_000_000_000 - 10_000);
        // a sale pays out 49_000_000 and parks 50_000 + 950_000 of fees in the vault
        let v2 = 5_000_000_000 - 49_000_000;
        pool.protocol_fees += 50_000;
        pool.creator_fees += 950_000;
        let s2 = snap.after_trade(&pool, 1_010_000_000, v2);
        assert_eq!(s2.r_real, v2 - (7_000 + 50_000) - (3_000 + 950_000));
        assert_eq!(s2.qe, v2 as u128 + 1_000);
        let old_with_vaults = (snap.r_real as i128 + (v2 as i128 - 5_000_000_000)) as u64;
        assert_eq!(old_with_vaults - s2.r_real, 1_000_000, "the old formula overstated R_real by the parked fees");
    }

    #[test]
    fn tier_below_all_uses_first() {
        let mut d = fee_config_mainnet();
        // raise tier0 threshold above mcap
        d[69..85].copy_from_slice(&(10u128).to_le_bytes());
        assert_eq!(select_fee_tier(&d, 5).unwrap().protocol_bps, 93);
        assert_eq!(select_fee_tier(&d, 2_000_000_000_000).unwrap().creator_bps, 90);
    }

    #[test]
    fn unsellable_is_flagged_and_clamped() {
        let pool = AmmPool { virtual_quote_reserves: 1_000_000_000_000, ..Default::default() };
        let global = AmmGlobal::default();
        let snap = PoolSnapshot::build(&pool, 1_000_000, 10_000_000_000, 1_000_000_000, &global, &fee_config_mainnet()).unwrap();
        let (net, ok) = snap.quote_with(1_000_000, 0).unwrap();
        assert!(!ok);
        assert!(net <= snap.r_real);
        assert!(snap.quote_sell(1_000_000).is_err());
    }

    #[test]
    fn short_accounts_zero_pad() {
        let d = vec![1u8; 100];
        let p = AmmPool::parse(&d);
        assert_eq!(p.protocol_fees, 0);
        assert_eq!(p.virtual_quote_reserves, 0);
    }
}
