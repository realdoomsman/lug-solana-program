# Sustained-dump attack on liquidations: model, break-even, defences

Status: implemented in commits 02b5145 (cap at open, dislocation budget) and the H-2 fix
(sale-time cap on every sale path). Model test: `programs/vouch/tests/test_oracle_attack.rs`.
On-chain enforcement tests: `test_liquidation.rs` `h2_*`.

## 1. The attack

VOUCH prices and sells collateral on a single venue: the coin's canonical PumpSwap pool. The
manipulation we need to defend against goes like this:

1. The attacker sells Δx tokens into the pool. The price drops from p0 to p_d = (1−δ)·p0.
2. They hold the price down. We assume **no arbitrageur buys the dip** for as long as the
   attack needs; nobody is guaranteed to arb a thin memecoin pool within minutes.
3. Our keepers see breached loans and sell collateral into the depressed pool, through
   HARD/SOFT-1 after two confirmation samples, SOFT-2/ADL/SL after TWAP_2m, at expiry, or in
   auction fills. `min_out` is measured against the same depressed quote, so it protects
   nothing here.
4. The attacker buys back until the pool's base reserve is x0 again. They end up holding the
   tokens we sold, bought at the depressed price.

Victims: borrowers (collateral sold cheap) and, on deep dumps, lenders (bad debt).

## 2. Model

The pool is constant product (x tokens, y = R SOL), with p0 = R/x0.

- **Dump.** Selling to price (1−δ)p0 needs x1 = x0/√(1−δ). The attacker receives
  Q1 = R(1 − √(1−δ))(1 − f_a).
- **Engine.** The program's rules decide what gets sold:
  - HARD: LTV_spot ≥ 60%, sell until proceeds ≥ D(1+π).
  - SOFT-1: ≤ 20% of collateral, sized back to LTV0.
  - SOFT-2: ≤ 50% per round.
  - π = 5%, and the penalty is capped at D·π.
  Our sales pay the full tier fee f_s.
- **Buy-back.** The attacker restores x0 and pays Q2.

PnL = Q1 − Q2 + s·p0, where s is the number of tokens our sales put into the pool, marked at
the pre-dump price. Marking at p0 favours the attacker: it ignores the impact of reselling s.

To first order:

  G ≈ P·δ/(1−δ),   C ≈ 2·f_a·R·(1 − √(1−δ)) + f_a·P

where P is the proceeds of our sales. G is bounded by the collateral's value at p0. C is
bounded by 2·f_a·R. Both scale linearly with R, so **the break-even is a ratio**
(book / (f_a·R)) and does not depend on pool size.

**Which fee.** f_a is the per-side fee the attacker *cannot recapture*:
- **Protocol fee:** always lost (it goes to pump).
- **LP fee:** lost in proportion to the LP that nobody can withdraw. The program reads it
  on chain: locked share = 1 − LP_mint.supply / pool.lp_supply.
  - Pump's migration burns its LP. ArbSpeedStudy (`research/arbspeed/results/lp_holders.json`)
    found the LP mint supply is 0 in 2,298 of 2,307 canonical pools (99.6%).
  - The ANSEM fixture pool has 0.61% outstanding (a third-party LP), so its locked share is
    99.39%.
- **Creator fee:** excluded. The attacker may be the creator, who collects it back.

The program takes `f_a = min over every FeeConfig tier of (protocol + lp × locked)`
(`pump::attack_fee_bps`). The minimum over tiers means neither an mcap move (which changes
tier) nor a creator fee change can push the attacker's cost below the f used for the cap. On
mainnet today, f_a = 5 + 20 × 0.9939 ≈ 24.9 bps, floored to 24.

The caps are sized on **R_locked = R_real × (1 − outstanding)**, the reserve whose LP fee
nobody can recapture. **Markets with more than 1% of their LP outstanding take no new
borrows** (`LpNotLocked`). The LP mint is read on every price read (`lp_mint` in
`PriceAccounts`/`SaleAccounts`), and its key is checked against `pool.lp_mint`. That makes the
25 bps provable on chain for ~99.6% of canonical pools. Tests:
`lp_lock_gates_borrows_and_sizes_the_cap` and `lp_lock_scales_the_manipulation_cap`.

## 3. Break-even

The worst case is searched over dump depth δ ∈ (0, 0.98) and book LTV ∈ {2%, 5%, 10%, 20%,
30%, 33%}. 33% is LTV0 plus a full term of interest. Results:
- Collateral value: V*/(f_a·R) ≈ 1.28 at LTV 30%, 1.16 at 49.9%, 1.75 at 2%.
- Expressed as a debt cap at LTV0: **k\* ≈ 0.39** (`break_even_k_and_margin` prints 0.3909
  for the mainnet fee config). InternalReview reproduced k* ≈ 0.385 analytically.
- Above k*, the optimum is a deep dump (δ ≈ 0.7–0.95) that fire-sells collateral on the
  one-slot HARD path. It is not the 2-minute SOFT-2 path.

A debt cap alone is not enough. A low-LTV loan carries more collateral per lamport of debt,
and the gain is bounded by collateral, not debt. So the cap is enforced on both.

## 4. Defences (all on chain)

1. **Manipulation cap at open** (`open_loan`). Market debt ≤ k·f_a·R_locked (one more `min` in
   `effective_debt_cap`). The market's collateral spot value after the loan must be
   ≤ k·f_a·R_locked / LTV0. New borrows are refused while the market's current book exceeds the
   live cap (`ManipulationCap`). R_locked is the locked-LP share of the real reserve at
   p_guard = min(p_mid, TWAP30, stable price) on the pool's constant product
   (`Px::r_locked_guarded`), so neither a same-slot pump nor a pump held through a listing (the
   stable price starts at min(spot, screener reference)) can raise the cap, and a dump still
   lowers it (review 9 follow-up). A k stored above MAX_MANIP_K_BPS before the ceiling was
   lowered reads as the ceiling.
2. **Sale-time cap on forced sales** (H-2, F-1). Forced paths: HARD, SOFT-1, SOFT-2, Expiry,
   auction fills, ADL and SL. Voluntary paths (`repay_with_collateral`, take-profit) are not
   charged; §4.2 has why.
   - The anchor value of collateral force-sold per market per 120 s window must be
     ≤ k·f_a·R_ref/LTV0, with k_sale = max(k, default) (N-1) and the tier LTV0 (N-2).
   - Values are taken at the anchor so a dump can't shrink them: p_ref = max(p_mid, clamped
     TWAP30) and R_ref = R_real + Qe·(√(p_ref/p_mid) − 1) (the curve is on Qe = R_real +
     virtual reserves, so this undoes a dump exactly; `risk::reserve_at_anchor`), times the
     locked LP share.
   - Liquidations and auction fills sell up to the room left and the rest waits for the next
     window. ADL/SL fire whole and may fill at most **50% of a window**
     (`PROTECTION_SALE_SHARE_BPS`), so liquidations of unhealthy loans always keep at least
     half of every window: no other sale path can starve them.
   - With no drift since open, the limit equals the whole capped book, so HARD on a genuine
     crash clears in one window (two if borrowers' stop-losses took their half first).
   - This closes the gaps the review listed for an open-only check: a price rise ×g after open
     (V/R grows ×√g), LP withdrawals (R shrinks), and price falls before the attack.
   - Tests: `sale_time_cap_covers_price_drift_after_open`, `sale_time_cap_covers_lp_withdrawal`,
     `h2_sale_time_cap_clamps_liquidations_per_window`, `f1_*` (test_liquidation.rs).
3. **Dislocation budget for TWAP-confirmed sales** (SOFT-2, ADL, SL). Per 10 min window,
   Σ P·(TWAP30/p_mid − 1) ≤ κ · 2·f_a·Qe·(√(TWAP30/p_mid) − 1), with κ = 0.5. Every pool sale
   books its gain; only the TWAP-confirmed paths are refused, and only when they book a gain:
   a sale at or above the anchor (gain 0) passes even after HARD/SOFT-1 used the window, so
   protective sales are not held back for 10 min after a liquidation.
4. **Confirmations.**
   - HARD/SOFT-1 need two confirmation samples from distinct earlier slots, ≥ 2 s apart (H-1).
   - SOFT-2/ADL/TP/SL need the unclamped TWAP_2m with ≥ 80% coverage. Each sample weighs
     ≤ 15 s, so a one-slot dump moves it by ≤ 1/8 of the dump.
   - Auctions also need the slow anchor (C-1), except while pump's sell is disabled (F-2: then
     nobody can sell into the pool, so the spot cannot be dumped); the auction start price
     floors at 50% of the value at TWAP30 with a fresh TWAP_2m, 90% without one (N-4).
5. **add_collateral bound** (F-1). While the market's collateral exceeds
   k_sale·f_a·R_ref/LTV0 at the anchor price, collateral can only be added to a loan whose
   post-add spot LTV stays ≥ the tier LTV0 (a rescue). A tiny loan can no longer be topped up
   with a window's worth of tokens.

### 4.2 Voluntary sales cannot carry the attack (F-1)

The attack's gain G comes from **someone else's** collateral being sold into a pool the
attacker has pushed away from fair value, and from no other source. So the k-cap only has to
bound sales the attacker can *cause*. Voluntary sales are not in that set:

- **`repay_with_collateral`** needs the borrower's signature. An attacker cannot make another
  borrower sell.
  - If the attacker *is* the borrower, the sale is their own tokens going into their own dump,
    which is part of the dump Δx the model already charges 2·f_a on. Proceeds repay their own
    debt. M-2 (min_out/tokens ≥ D/C) means the sale cannot leave lenders with bad debt.
  - A sandwich of an honest borrower's self-repay is that borrower's own trade. The borrower
    bounds it with `min_proceeds` (absolute lamports, quoted off-chain), which the
    in-instruction `max_slippage_bps` cannot do. `min_proceeds` is optional (0 = off): a
    borrower who passes 0 is bounded only by `max_slippage_bps`, measured against the
    sandwiched pool (a borrower-side residual, §7). Lenders are unaffected either way (M-2).
- **Take-profit** fires only when p_mid, the fresh TWAP_2m and every sample over the persistence
  window are ≥ the borrower's trigger, and it sells with ≤ 3% slippage from that state. An
  attacker can only fire it by *pumping* (buying), after which the TP sells into the pool at
  ≥ the borrower's own limit price and the attacker unwinds into a pool that now holds the
  TP's extra tokens, i.e. below the price they bought at, and pays 2·f_a on top: G ≤ 0. The
  loan's LTV falls, so lenders gain safety.
- Both are bounded by the debt: they sell at most `size_sale(debt/(1 − 25 bps))` (the rest of
  the collateral goes back), so even their price impact is capped by the borrower's own debt,
  which the open-time cap already bounds.

Removing them from the window therefore leaves the per-window bound on G unchanged:
Σ(force-sold anchor value) ≤ k·f_a·R_ref/LTV0, the quantity §3 searches. What changes is
that voluntary sales can no longer consume that budget, which was the freeze (the round-2
exploit: a minimum loan, `add_collateral` worth a window, one self-repay of the window's room,
and every HARD/SOFT liquidation in that window failed with `SaleCap`).

Stop-loss and ADL stay charged: a dump can trigger them, so their sales *are* G. They are held
to half of each window so they cannot starve liquidations either.

## 5. Default k and the margin

- **Default k = 0.35** (`DEFAULT_MANIP_K_BPS = 3500`, changed from 0.30 on 2026-12-01). k* ≈ 0.39
  on the fixture fees (`break_even_k_and_margin` prints 0.391), so the margin is about 10%.
  research/11 (TL;DR, §7) finds the break-even k is 0.35 at the p5/p10/p25 of buy-back in every
  tier and every confirmation window (deep dumps of 60%+ are not bought back), so every tier
  lists at 0.35. The margin to 0.9·k* (≈ 0.352) is thin: a `mainnet_fees()` refresh that
  lowers the attacker's unrecoverable fee can flip `break_even_k_and_margin`, and k must follow.
  The model itself already favours the attacker: no arbitrage at all, bought tokens marked at
  p0 with no resale impact, and the dislocation budget ignored.
- Tests:
  - `default_k_is_unprofitable_at_every_reserve_and_fee_tier`: R ∈ {150, 300, 1k, 5k, 20k} SOL
    × all 25 mainnet tiers × every δ and LTV gives PnL < 0.
  - `k_above_break_even_is_profitable`: at k = 0.45 the same search finds a profit at every R.
    This proves the test can fail.
  - `break_even_k_and_margin`: the default stays ≤ 0.9 × k*.
- What it costs: on the 5k-SOL fixture pool the Flex token debt cap is ≈ 4.2 SOL and the
  per-loan cap is ≈ 1.05 SOL. On a 150-SOL pool it's ≈ 0.13 SOL, barely above the 0.1 SOL
  minimum loan. This is why SPEC D4 adds Diamond (§8 below): the k·f_a·R cap applies to Flex
  debt and Flex collateral only.

## 6. Raising k

`set_manip_k`:
- Admin only (48 h Squads timelock), any value up to the hard ceiling `MAX_MANIP_K_BPS` = 2.0.
- The guardian and the attestor may only lower k.
- Every change emits `ManipKSet`.

Raising k above k* is safe only if **arbitrage inside the confirmation window** is reliable
for that coin. The attacker's real cost is then C + H, where H is what arbitrageurs take from
the hold. Justify a raise with measured data:
- the buy-back fraction b(t) of dips at t ≈ 1–3 slots (HARD/SOFT-1) and t ≈ 120 s
  (TWAP-confirmed paths), from ArbSpeedStudy;
- Then k ≤ k*·(1 + H/C) at the measured b(t), with a margin.
- Decide per market, never globally. Re-check after volume decays (§3.7).
- **Keeper-sale sandwich (R6b-L1).** A raise also changes the two-bundle sandwich of a keeper
  sale (§7): its gain is about x·k·f_a·R/LTV0 for three round trips costing about 3·f·R·x, so it
  breaks even near k ≈ 0.9 (f = f_a = 25 bps, LTV0 30%). **Any raise above ~0.8 needs a program
  re-review first**, whatever the buy-back data say.

## 7. Residual risk

- **Indefinite hold.** With literally zero arbitrage, an attacker who holds the dump across
  many 120 s windows sells a drifted book one window at a time. Meanwhile the anchor (clamped
  TWAP30) slowly follows the dump and loosens the dislocation budget. Under that assumption no
  price-only rule can tell such an attacker apart from a genuine crash, because the two price
  paths are identical. The caps bound the gain per window; the total gain is bounded by the
  book.
- **Two bundles.** Three dump bundles ≥ 2 s apart still produce a HARD/SOFT-1 confirmation
  (H-1). The economics are bounded by the caps above.
- **Keeper-sale sandwich, two bundles (R6b-L1).** Keeper sales are floored at the oracle
  anchor, the median of the three newest earlier-slot confirmation samples (newest ≤ 15 s, all
  ≤ 30 s old), so a same-slot front-run or one dumped sample cannot drag min_out down
  (OR4-1, R6-M1). An attacker who wins slot order and lands two dump-crank bundles among those
  three samples inside the 30 s (the ring's 2 s spacing can also drop a keeper crank landing
  just after one) makes the median dumped; with `min_px_q64 = 0` the sale is then bounded only
  by the live quote less 6%. Gain ≈ x·k·f_a·R/LTV0 ≈ 0.0029·x·R at the default k against
  ≥ 3·f·R·x ≈ 0.0075·x·R for the round trips: unprofitable, but within 3× of break-even, so
  raising k is gated (§6). The keeper's `min_px_q64` (always sent since app b9fdd69) refuses
  it (`r6b_l1_two_bundle_residual_is_stopped_by_the_keeper_price`).
- **Outstanding LP.** Third-party LP holders recapture lp × outstanding share. The cap
  already uses only the locked share; ~0.4% of pools have outstanding LP. The premise that
  burned LP stays "locked" is verified (F-5): PumpSwap `withdraw` pays lp_in / pool.lp_supply,
  where pool.lp_supply still counts the burned LP. Checked on the mainnet binary in LiteSVM
  (`test_lp_withdraw.rs`), on a Surfpool fork of the live ANSEM pool
  (`scripts/surfpool-lp-withdraw.sh`), and against a real mainnet withdraw on that pool
  (tx `2Lq1zLT5…`: base_out = ⌊pool_base·lp_in/pool.lp_supply⌋ exactly).
- **LP deposits dilute the locked share** (N-1 residual). Anyone can deposit LP and so raise
  the outstanding share, which drives f_a towards protocol-only (≈ 0.2× the window). That
  throttles forced sales (and refuses new borrows above 1% outstanding) but cannot zero them:
  the window keeps k_sale ≥ the default k and f_a ≥ the protocol fee.
- **FeeConfig changes.** If pump lowers lp or protocol fees, existing books can exceed the
  new cap. The sale-time cap uses the live f_a, so sales throttle immediately and new borrows
  stop.
- **add_collateral** is never paused (§6.2). Since F-1 it respects the manipulation bound
  unless the loan needs the collateral (post-add spot LTV ≥ LTV0). A borrower can still pass
  that test inside a same-tx dump (spot LTV is dumpable), at the cost of the dump round trip;
  the extra collateral is then only reachable by debt-bounded sales and by their own stop-loss,
  which is held to half a window.
- **Sell-disabled auction** (F-2). While pump's sell is disabled the slow-anchor check is
  skipped. A dump made *before* pump disabled sells and held across it would then set the
  auction's spot; that needs pump's admin to act at the attacker's moment. The start price
  still floors at 50% of the TWAP30 value, and auction fills count against the forced window.
- **Self-repay without `min_proceeds`** (borrower-side). `min_proceeds = 0` leaves a
  `repay_with_collateral` bounded only by `max_slippage_bps` against the pool it sees, so a
  sandwich can take up to the debt-bounded sale's value from that borrower. Clients should
  always quote and pass it; lenders are protected by M-2 regardless.
- **Keeper contract** (H-1, R6-M1). HARD/SOFT-1 need two confirmation samples ≥ 2 s apart and
  the newer ≤ 15 s old. Every keeper sale (`liquidate`, `execute_protection`,
  `sell_diamond_slice`) also needs a sale anchor: three samples from distinct earlier slots,
  ≥ 2 s apart, the newest ≤ 15 s and all three ≤ 30 s old, else `StaleOracle`. Cadence: crank,
  wait ≥ 2 s, crank, wait ≥ 2 s, flag or crank, then sell in the next slot, within 2 s. Check
  the ring after the cranks (a crank landing < 2 s after another sample is not recorded) and
  always pass `min_px_q64` from the pre-send quote. Keepers cranking every ≤ 10 s meet the
  window without extra cranks. The sale transaction needs an address lookup table, which
  keepers must build ahead of time (the Surfpool e2e builds it before the crank).
- **Fast cascade** (R6-L2, R6b-I3). The oracle floor allows 6% below the anchor and the anchor
  lags a real move by two samples (2–4 s). In a continuous fall faster than 6% per lag window,
  keeper sales fail with `Slippage` until the move slows or the auction opens (60 s into the
  breach with no fill). This is the chosen trade-off: a sandwich could otherwise take the
  ladder's 25% late in a breach.

## 8. Diamond is outside this attack (SPEC §3.6.3)

The attack above needs a **forced sale the attacker can trigger** by moving the price. A Diamond
loan has none: no instruction reads a price for it before `term_end + 24 h`, and only the
borrower's choice not to repay puts it into default (`no_liquidation_before_maturity_even_at_minus_99pct`).
So:
- `open_loan` checks `Market.total_debt + p ≤ §3.7 cap` (both products) **and**
  `Flex debt + p ≤ k·f_a·R_locked`, where Flex debt = `Market.total_debt − DiamondMarket.debt`.
  The collateral bound and the `add_collateral` F-1 bound use Flex collateral only. Without a
  DiamondMarket account every check is the same as before.
- Diamond default sales are forced sales once they happen, so they share this file's bounds:
  each slice and each Diamond auction fill counts against the 120 s sale window, and each slice
  books its dislocation gain against the gated 600 s budget. Diamond may use at most 25% of
  each (`ForcedSale::Diamond`, `fit_dislocation_share`), so Flex liquidations keep ≥ 75%
  (`diamond_slice_leaves_flex_soft2_its_budget_in_the_same_window`).
- On top of that, a **dislocation brake** (research/11 §7 point 3): no slice while spot is
  ≥ 10% under max(TWAP30, TWAP_2m), plus one slice per market per 600 s and keeper-only slices.
- **The floor** (internal review 4, D4-H1): the defaulter *can* create a forced sale by not
  repaying, and research/11's held dumps would otherwise let the brake release at the dumped
  level (−90%: 355 min). So no forced Diamond sale (slice, auction fill in any round, recovery)
  goes below the payoff price, debt × (1 + π) / remaining collateral: 26.25% of P_orig at max
  LTV, computed from the loan's own pre-default terms. Lenders lose nothing to a held dump, and
  buying the lot back costs at least the debt plus the penalty the defaulter skipped. A lot
  still unsold at the termination bound is surrendered to the tranches and insurance and sold
  later only at ≥ that floor. Residual: a held dump above the floor takes the borrower's
  surplus. Worked numbers: SPEC §3.6.5; details: `audit/diamond-design-notes.md` T-3/T-4.
