# VOUCH (LUG) program — internal review 6 (OR4-1 / offchain-review-4 R4-1 delta)

| | |
|---|---|
| Range | `fc59576..181c96a`; per Main only 97a9118 changes code |
| Inputs | `ops/security/offchain-review-4.md` R4-1, `program/SECURITY-FINDINGS.md` row OR4-1, source at HEAD |
| Method | Manual read-only review; no tests run. I could not run `git diff --stat fc59576 181c96a -- programs Cargo.toml Cargo.lock`. Changed code was located through `min_px_q64`, `sale_min_out`, `oracle_min_out` and `snapshot_at_anchor`: `lib.rs:137-215`, `instructions/liquidation.rs:134-148, 368-420, 784-842`, `instructions/diamonds.rs:838-869`, `risk.rs:276-300` (plus unit test `:344`), and tests `test_liquidation.rs:985-1050`. **Run the diffstat to confirm nothing else changed.** |

## Verdict: **PASS with one Medium**

| Critical | High | Medium | Low | Info |
|---|---|---|---|---|
| 0 | 0 | 1 | 2 | 3 |

The fix closes the reported same-slot sandwich. The oracle anchor, though, rests on one sample from an earlier slot. A single cheap, atomic crank in an earlier slot can push the anchor down, which bypasses the floor (R6-M1), or push it up, which delays liquidations (R6-L1).

## What changed (verified)

`sale_min_out` (`liquidation.rs:142-148`) sets `min_out` to the highest of three floors:
1. **Snapshot quote:** the quote at the in-transaction snapshot, less the slip.
2. **Oracle floor:** `oracle_min_out(snap, p_mid, p_ref, tokens, slip)`. It quotes `tokens` on the pool moved back along its constant product to `p_ref`, net of pump fees and the sale's own impact, then subtracts the slip.
   - `p_ref = min(last_prior, twap_conf)` when TWAP_2m exists, else `last_prior`.
   - `last_prior` must be ≤ 90 s old, else `StaleOracle`.
   - `snapshot_at_anchor` (`risk.rs:281-291`): Qe is rounded down, B up, and R by `reserve_at_anchor`. When `p_ref ≤ p_mid` the snapshot is left unchanged.
3. **Keeper floor:** ⌈tokens·`min_px_q64`/2⁶⁴⌉.

Callers:

| Instruction | Slip used |
|---|---|
| `liquidate` (`:411`) | slip ladder 3/6/12/25% |
| `execute_protection` (`:842`) | `PROTECTION_SLIP_BPS` 3% |
| `sell_diamond_slice` (`diamonds.rs:869`) | 3%, then `.max(at_floor)`, the D4-H1 payoff floor |

## Requested checks

| Check | Result |
|---|---|
| Can a permissionless caller pass 0 and sandwich? | **No.** `liquidate`, `execute_protection` and `sell_diamond_slice` are keeper-only (`is_keeper`). The oracle floor applies whatever `min_px_q64` is. `repay_with_collateral` is borrower-only and already has `min_proceeds` (F-1). Auction bids sell no tokens into the pool, so there is nothing to sandwich; their prices are anchored as before (C-1, N-4, D4-H1). **But see R6-M1:** the oracle floor can be bypassed across slots |
| Same-slot front-run, as reported | **Closed.** `p_ref` comes from earlier slots. A same-slot dump moves `p_mid` below `p_ref`, and the anchored quote then refuses fills worse than the slip. HARD and Expiry sizes grow with the moved pool (`size_sale` on the live snapshot), and the anchored quote of the larger lot rises with them, so that case is refused too. Test `r4_1_sandwiched_liquidation_fails_on_the_oracle_anchor` (−19% front-run) |
| Liveness in a genuine crash (HARD, Expiry, Diamond) | **OK.** In a crash the prior-slot `last` has already fallen. `min(last, twap_conf)` takes the lower (crashed) value, so the floor sits at the crashed price. A further fall within the slot beyond the slip fails that attempt with `Slippage`. The next attempt, after a fresh observation, sells, and the ladder widens to 25% after 60 s. HARD already needed fresh confirmation samples (≤ 15 s). Diamond slices already needed TWAP30 and the brake; the payoff floor (D4-H1) still applies |
| Auction fallback | **Unchanged.** `start_auction` and `bid_auction` (Flex and Diamond) don't call `sale_min_out`. If keeper sales are blocked, the stale-breach auction (≥ 60 s with no fill) remains |
| Units and rounding | `min_px_q64` is q64.64 lamports per base unit, the same unit as `p_mid`. The keeper floor uses ceil (against the sale). The anchored quote never exceeds the exact quote (Qe floor, B ceil), so it leans toward liveness. Fees use the live snapshot's tier and creator bps, a minor difference in the conservative direction. A huge `min_px_q64` overflows `to_u64` with `MathOverflow`, which only fails the keeper's own transaction |
| Impact computation vs the CPI | The anchored quote runs `quote_with` (exact `sell_v2` math, own impact included) on the anchored reserves. With no front-run, `p_ref ≥ p_mid`: either the snapshot is unchanged or it is lifted to an earlier higher price, and the live CPI proceeds equal `quote_sell` exactly. So the floor is ≤ proceeds/(1 − slip). It passes unless the price fell within the slot by more than the slip |
| New DoS | Sales now need a prior-slot observation ≤ 90 s old (R6-I1). The pumped-sample delay is R6-L1 |
| Dislocation budget | `charge_dislocation` still uses `expected`, the live in-transaction quote. A front-run raises the gain it books against TWAP30, so gated sales (SOFT-2, ADL, SL, Diamond) are refused sooner. That is the conservative direction, and `min_out` doesn't change it |

## Findings

### R6-M1 Medium — one dumped sample in an earlier slot defeats the oracle floor

**Location:** `liquidation.rs:144-146`, where `p_ref = twap_conf.map_or(last, |t| t.min(last))`, together with `risk.rs:286` (`p_ref ≤ p_mid` returns the snapshot unchanged).

**Exploit:**
1. **Slot N** (any slot after the keeper's last observation and before its sale lands), one atomic bundle: `[dump → crank_prices(market) → rebuy]`. Cost: round-trip fees. This writes `Oracle.last` at the dumped price.
2. **Slot N+1:** the searcher sees the keeper's `liquidate` (via Sender or RPC, the R4-1 premise) and runs `[front-run dump → keeper liquidate → back-run]`.
3. The keeper's `observe` reads `last_prior` = the slot-N dumped value. `p_ref = min(twap_conf, dumped last)` = dumped, so `p_ref ≤ p_mid`.
4. `snapshot_at_anchor` returns the live (front-run) snapshot, and the oracle floor collapses to "live quote less slip", which is the pre-fix behaviour.

The `min` with TWAP_2m doesn't help, because it only protects the upward direction. TWAP_2m is usually absent anyway: with 60 s cranks and the H-1 keeper flow, the confirmation ring covers less than 80% of the window.

**Impact:** for keepers that pass `min_px_q64 = 0`, sandwich protection falls back to pre-fix levels. HARD and Expiry sell more tokens into the moved pool, at the borrower's expense (or the lenders' when proceeds are near the debt). Gated sales are still partly limited by the dislocation budget; HARD, SOFT-1 and Expiry are not. The extra cost to the attacker is one atomic round trip per attack. The new regression tests sandwich in the same slot only, so they don't exercise this.

**Fix:**
- Anchor on a prior-slot statistic that a single sample can't move either way. For example, the median of the three newest confirmation-ring samples from earlier slots: distinct slots, ≥ 2 s apart (`CONF_SPACING_S`), newest ≤ 15 s old.
- Minimal alternative: `p_ref = min(p_confirm, twap_conf)`, where `p_confirm` (already computed for H-1) is the max of the two newest samples. A single dumped sample can't lower it, and moving it needs two bundles ≥ 2 s apart.
- In the keeper, make `min_px_q64` mandatory (set from the pre-send quote), so the program floor is the second line of defence.

**Test:** slot N `[dump 20%, crank, rebuy]`; slot N+1 `[front-run 19%, liquidate(min_px = 0), back-run]`. It must fail with `Slippage`; today it sells. Also a variant with a fresh honest crank two slots earlier.

### R6-L1 Low — a pumped prior-slot sample can delay keeper sales

**Location:** the same line. When `twap_conf` is `None` (the common case), `p_ref = last`.

**Scenario:** a griefer lands an atomic `[pump > slip, crank, dump]` in any slot after the keeper's crank and before its sale. The anchored floor then exceeds the live quote, and the sale fails with `Slippage`. It must be repeated before every keeper attempt.

**Impact:** liquidations are delayed while the borrower or an ally pays. Analytically that is about 2·f·R·(√(1+x) − 1) per blocked slot: roughly 0.05 SOL at x = 3% and about 0.35 SOL at x = 25% for R = 150 SOL and f = 1%, so several SOL to tens of SOL per minute. It is also bounded by the slip ladder (25% after 60 s) and the auction fallback after 60 s without a fill. Lenders take market risk during the delay.

**Fix:** the same median or `p_confirm` anchor as R6-M1 (a median resists both directions).

**Test:** sparse cranks, a pump-crank-dump in slot N, `liquidate` in N+1. It must sell.

### R6-L2 Low — late in a breach the oracle floor allows a front-run of up to 25%

**Location:** `liquidate` passes the ladder slip (`slip_bps(t)`, up to 25% from 60 s into the breach) to `sale_min_out`, so the oracle floor is anchored quote × 0.75.

**Impact:** with `min_px_q64 = 0`, a sandwich can take up to about 25% of a late liquidation's proceeds. The ladder exists for falling markets, but the anchor already follows the fall through the prior-slot sample.

**Fix:** use a fixed, tighter slip for the oracle-floor term (for example ≤ 6%) and keep the ladder only for the live-quote term. Or rely on a mandatory keeper `min_px_q64`, and document that.

### R6-I1 — sales now need a fresh prior-slot observation

Every keeper sale fails with `StaleOracle` unless an observation from an earlier slot is ≤ 90 s old. This is new for Expiry and for Diamond slices on quiet markets. Keepers must crank, then sell in a later slot. Auctions don't need this, so the fallback is unaffected.

### R6-I2 — rounding and fee tier

The anchored quote errs low (Qe floor, B ceil) and uses the live fee tier. Both favour liveness; that's fine.

### R6-I3 — regression tests are same-slot only

`r4_1_sandwiched_liquidation_fails_on_the_oracle_anchor` and `r4_1_keeper_price_floor_refuses_a_front_run_inside_the_slip` cover the reported vector and the keeper floor. Add the cross-slot tests above (R6-M1, R6-L1).

## Coverage

- `lib.rs`: the new `min_px_q64` arguments.
- `liquidation.rs`: `sale_min_out`, `handle_liquidate` (sizing, `sale_cap`, `expected`, `min_out`, dislocation order), `handle_execute_protection` (`min_out` call).
- `diamonds.rs`: `handle_sell_diamond_slice` (brake, `fit_dislocation_share`, `sale_cap`, payoff floor, `min_out`).
- `risk.rs`: `snapshot_at_anchor`, `oracle_min_out`, `reserve_at_anchor` use, unit test `oracle_floor_undoes_a_front_run`.
- Tests at `test_liquidation.rs:985-1050`.
- Auction handlers checked: they don't use `sale_min_out` and are unchanged.

**Not done:** the `git diff --stat` (run it to confirm the changed-file list), running tests, the keeper TS changes.