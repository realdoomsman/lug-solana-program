# VOUCH (LUG) program — internal review 6b (R6-M1/L1/L2 fixes)

| | |
|---|---|
| Range | `181c96a..5849627`; code in 8e419d3 and 85b7e08 (per Main) |
| Method | Manual read-only review; no tests run; no shell, so no diffstat. Changed code located: `state/oracle.rs:378-401` (`sale_anchor`), `math.rs:112-115` (`median3`), `io.rs:229-274` (`Prices::p_sale_anchor`), `instructions/liquidation.rs:128-152` (`sale_min_out`), `constants.rs:161` and `:220-221`, unit test `oracle.rs:453-480` |

## Verdict: **PASS**

| Critical | High | Medium | Low | Info |
|---|---|---|---|---|
| 0 | 0 | 0 | 1 | 3 |

R6-M1, R6-L1 and R6-L2 are closed. What remains is a two-bundle residual, which the H-2 manipulation cap keeps unprofitable at the default k (R6b-L1), plus documentation notes.

## Verification

### How the anchor works now

`sale_anchor(clock.slot, now)` takes the three newest confirmation-ring samples from earlier slots. Their newest must be ≤ 15 s old and their oldest ≤ 30 s old; the anchor is their median. If any is too old it returns `None`, and `sale_min_out` fails with `StaleOracle`. If fewer than three earlier-slot samples exist, it falls back to `confirm_pair`, the higher of the two newest.

- `median3(a,b,c) = max(min(a,b), min(max(a,b), c))`: correct for every ordering.
- The ring records only the first observation of a slot, and only ≥ 2 s after the previous sample (`record_conf`, `oracle.rs:204`). So the three samples come from distinct slots.

### R6-M1: closed

A single dumped sample can no longer lower a median of three; the unit test checks that one sample, high or low, doesn't move it. Lowering the anchor now takes two dumped samples among the three newest, recorded in distinct slots ≥ 2 s apart within the 30 s before the sale.

### R6-L1: closed

The same reasoning covers a single pumped sample.

### R6-L2: closed

The oracle term uses `slip.min(600 bps)`. The 25% ladder now applies only to the in-transaction quote term.

### Can an attacker force the < 3-sample fallback?

No. `conf_count` only grows (capped at 64) and is never reset after init or migration. At most one ring sample can come from the current slot. So any market with ≥ 4 recorded samples always has ≥ 3 earlier-slot samples.

The fallback is reachable only on a market with ≤ 3 samples ever, i.e. right after listing. A new market can't take loans for 72 h of seasoning, by which time it has hundreds of samples. Even in the fallback, `confirm_pair` returns the higher of the two, so a dumped sample can't lower it.

### Can the median be gamed more cheaply than "two bundles"?

No, it still takes two `[dump, crank, rebuy]` round trips in distinct slots, ≥ 2 s apart, within 30 s, and both must be among the three newest samples. But one claim in the doc comment is overstated: *"a keeper that writes two samples of its own just before the sale bounds the median."*

Because of the spacing rule, an attacker who lands the first observation of a slot ≥ 2 s after the previous sample *suppresses* any keeper crank in the next 2 s. An attacker who wins slot ordering (bundles or tips) can interleave samples so that two of the three newest are theirs.

The keeper's real defence is timing: send the sale within 2 s of its own last sample, so no attacker sample can be recorded between them. See R6b-L1.

### Liveness in a crash

- **Median lag:** the median follows a real move once two of the three newest samples show it, about 2–4 s at the 2 s spacing. HARD needs `confirm_pair` (fresh) anyway.
- **Fast cascades:** while the price keeps falling more than 6% within that lag, the oracle term fails sales with `Slippage`. Each retry, after a fresh sample, re-anchors lower, and sales go through once the fall slows.
- **Fallback:** the Flex `start_auction` (≥ 60 s with no fill) and the Diamond auction (12 h + stall, or sell disabled) don't use `sale_min_out`, so neither is affected.
- **Expiry, protection and Diamond slices** go through the same path. The Diamond payoff floor (D4-H1) still applies on top.
- Before this fix, a late breach could rely on the 25% slip; now the oracle term is capped at 6%. That is the intended trade-off.

### New DoS via `StaleOracle`

A griefer can't make samples stale: samples can't be deleted, and the attacker's own samples are fresh. The new requirement is operational. Every keeper sale (liquidate, protection, Diamond slice) needs three samples ≥ 2 s apart, the newest ≤ 15 s old and the oldest ≤ 30 s old, from earlier slots. That means about three transactions and ≥ 4 s of setup per sale on a quiet market (R6b-I1).

## Findings

### R6b-L1 Low — two-bundle residual, and the keeper-defence claim is overstated

**Location:** `oracle.rs:378-401` (`sale_anchor`) and `:204` (`record_conf` spacing).

**Exploit:** within the 30 s before a keeper sale, the attacker lands two atomic `[dump x, crank, rebuy]` bundles that become two of the three newest samples, winning slot order against the keeper's cranks. In the sale's slot, it front-runs. The anchor sits at the dumped level (≤ `p_mid`), so the oracle floor falls back to "live quote less slip", the pre-6 behaviour, unless the keeper sets `min_px_q64`.

**Economics** (analytic, no-arbitrage model of docs/oracle-attack.md):

| | Formula | At k = 0.35, f_a ≈ 25 bps, LTV0 30% |
|---|---|---|
| Gain | ≤ x × the sale window, about x·k·f_a·R/LTV0 | ≈ 0.0029·x·R |
| Cost | three round trips at depth x, about 3·f·R·x | ≥ 0.0075·x·R with f ≥ f_a |

So the attack is unprofitable at the default k. Before this fix, with one extra round trip, it was about break-even. An admin raise of k toward the 2.0 ceiling makes it profitable again (k·f_a/LTV0 > 3f once k ≳ 0.9).

**Fix:**
- Correct the doc comment.
- Make `min_px_q64` mandatory in the keeper, and send the sale within 2 s of the keeper's last sample.
- Optionally, require the median's samples to span ≥ 4 s (forcing three distinct spaced writers), or anchor on min(median, TWAP_2m) when TWAP_2m is covered.

**Test:** in 30 s, `[keeper crank t, attacker dump-crank t+2, keeper crank t+3 (not recorded), attacker dump-crank t+4]`, then `[front-run, liquidate(min_px = 0), back-run]`. Today it sells; record that the result relies on the cap, or refuse it with the span rule.

### R6b-I1 — keeper cadence requirement

Each sale needs three samples ≥ 2 s apart, in earlier slots, with the newest ≤ 15 s and the oldest ≤ 30 s old, else `StaleOracle`. Document this for keeper operators (crank, wait ≥ 2 s, crank, wait ≥ 2 s, flag or crank, then sell in the next slot, within 2 s).

### R6b-I2 — doc comment mismatch

The `sale_min_out` comment (`liquidation.rs:131-140`) says the three samples are "all ≤ 15 s old" and that two dumped samples "must both land in the 15 s before the sale". The code enforces newest ≤ 15 s and **all ≤ 30 s** (`SALE_ANCHOR_MAX_AGE_S`). Align the comment (and SECURITY-FINDINGS, if it repeats this).

### R6b-I3 — fast-cascade behaviour

With the oracle term capped at 6% and a 2–4 s median lag, keeper sales during a continuous fall faster than 6% per lag window fail until the move slows or the auction opens (60 s). This is the intended trade-off; note it in the liveness section of `docs/oracle-attack.md`.

## Coverage

- `state/oracle.rs`: `sale_anchor`, `confirm_pair`, the `record_conf` spacing, unit test `sale_anchor_is_a_median_one_sample_cannot_move`.
- `math.rs`: `median3`.
- `io.rs`: the `p_sale_anchor` wiring with `clock.slot`.
- `liquidation.rs`: `sale_min_out` (cap and anchor). Its callers (`liquidate`, `execute_protection`, `sell_diamond_slice`) were checked in round 6.
- `constants.rs`: the two new constants.

**Not done:** the diffstat (no shell), running tests, and the docs and tests commits beyond the unit test above.