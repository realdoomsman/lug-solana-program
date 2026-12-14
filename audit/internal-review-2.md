# VOUCH program — internal review 2 (fix-only re-review)

| | |
|---|---|
| Range | `b9eb59d..be34982`. That covers ProgramHardening's fixes, the CU commit c7d8250 (exact `size_sale`, u64 fast paths), the 4420d50 docs commit and the N-1/N-2 fix be34982, which landed after 4420d50 and is the HEAD at review time |
| Inputs | `SECURITY-FINDINGS.md`, `HANDOFF-hardening.md`, `docs/oracle-attack.md`, and the source and tests at HEAD |
| Method | Manual read-only review. No tests were run, so the claim that each regression test "failed before the fix" is ProgramHardening's and was not re-run here. I read each test to check that it exercises the reported exploit path. I could not run `git diff`, so I compared the current source against the round-1 code |
| Reviewer | InternalReview, 2026-11-29 |

## Verdict

| ID | Round-1 sev | Status | Notes |
|---|---|---|---|
| C-1 | Critical | **Closed** for healthy loans | Residual N-4 (Low): an expired loan's auction start can be forced to 0.5·TWAP30 |
| H-1 | High | **Closed** | The two-sample `confirm_pair` defeats the two-bundle sequence. Three or more bundles are bounded only economically, by the sale-time cap (accepted residual) |
| H-2 | High | **Closed, conditional** | The sale-time cap covers every sale path (verified below). Weakened by F-1 (Medium), and it rests on the unverified LP premise F-5 |
| H-3 | High | **Closed** | `create_pda` takes over pre-funded PDAs the way Anchor `init` does |
| M-1 | Medium | **Closed** | Inline write-off in `liquidate`, `bid_auction` and `sell_and_settle` |
| M-2 | Medium | **Closed** for bad debt | Self-repay is still unbounded by debt (feeds F-1) |
| M-3 | Medium | **Closed** | |
| M-4 | Medium | **Partly closed** | Stable price fixed. R gate residual F-4 (Low) |
| M-5 | Medium | **Closed** (LT/tier) | Keeper-set residual accepted |
| L-1 | Low | Open | |
| L-2 | Low | Open (partly fixed) | `rent_payer` is still the relayer |
| L-3 | Low | Open | |
| L-4 | Low | Accepted | Note: since N-2, the tighten no longer affects the sale window |
| L-5 | Low | **Open** | The "mitigated" claim is inaccurate: `twap_conf` coverage is measured back from its newest sample, with no `now − end_ts` bound |
| L-6 | Low | Open | `start_auction`/`bid_auction` still ignore `PAUSE_LIQUIDATE` |
| L-7 | Low | Accepted | Each SOFT-1 now needs `confirm_pair` and counts against the window |
| L-8 | Low | Open | |
| I-1 | Info | Accepted | |
| I-2 | Info | Open | |
| I-3 | Info | **Closed** | Wind-down implemented; reviewed below |
| I-4 | Info | Accepted | |
| I-5 | Info | Accepted | |
| I-6 | Info | Open | |
| I-7 | Info | No issue | |
| A-1 | Low (their own) | Closed | Not re-verified in depth |

**New in round 2:** N-1 (High) and N-2 (Medium) were reported during this review, fixed in be34982 and verified. New open items: F-1 (Medium), F-2 (Low), F-3 (Info), F-4 (Low), F-5 (Low, High if false), N-3 (Medium), N-4 (Low), N-5 (Info).

**Severity count of open items:**

| Severity | Count | Items |
|---|---|---|
| Critical | 0 | |
| High | 0 | |
| Medium | 2 | F-1, N-3 |
| Low | 10 | F-2, F-4, F-5, N-4, L-1, L-2, L-3, L-5, L-6, L-8 |
| Info | 4 | F-3, N-5, I-2, I-6 |

---

## Sale-path coverage of the manipulation cap (H-2)

`sale_cap` callers at HEAD (`instructions/liquidation.rs`). Every one of them uses `k_sale = max(k, DEFAULT_MANIP_K_BPS)` and the tier LTV0 (be34982).

| Path | Line | Mode | Dislocation-gated |
|---|---|---|---|
| `liquidate`: HARD, SOFT-1, SOFT-2, Expiry (one call after sizing) | ~345 | clamp | SOFT-2 only |
| `bid_auction` (auction fills) | ~570 | clamp | no |
| `execute_protection`: ADL, TP, SL | ~749 | strict | ADL and SL |
| `repay_with_collateral` | ~901 | strict | no |

All seven requested paths are covered. No other instruction sells collateral (I searched for `execute_sale` and `token_transfer` out of the loan vault).

---

## Verification of the fixes

### C-1 (`start_auction`, `bid_auction`, `auction_price`)

**What changed:**
- `start_auction` requires `breach_slot < now_slot`.
- Non-expired loans must be unhealthy on all three of: spot, `twap_conf` (≥ 80% coverage), and the clamped TWAP30.
- Price = `max(spot value, value at twap_conf, 0.5 × value at TWAP30)`.
- `last_liq_slot = now` blocks a bid in the start slot. The cusp reset uses the same anchored price.

**Exploit closed?** Yes for healthy loans. A one-slot dump cannot satisfy TWAP30, and a held dump moves TWAP30 only through the ±10%-per-60 s clamp, so dragging it to LT takes about 30+ attacker-written appends (cost ≫ capped gain).

**Tests:** `c1_dumped_flag…` and `c1_held_dump…` reproduce steps 1 and 2. `c1_cusp_reset…` covers the cusp variant. `c1_auction_price_is_anchored…` only asserts ≥ 45% of fair, which does not catch N-4.

### H-1 (`Oracle::confirm_pair`)

- The confirmation is the two newest conf samples from earlier slots. Each slot contributes only its first observation, samples are ≥ 2 s apart, and the newer one must be ≤ 15 s old. The price used is the max of the two.
- `h1_two_bundle…` reproduces the reported sequence and now fails with `NotConfirmed`.
- A malicious keeper needs three bundles. The economics are then bounded by H-2: each extra bundle is another round trip of cost the cap model does not count, so the margin grows. Accepted.

### H-2 (manipulation cap, f_a, LP outstanding, dislocation budget)

**Open-time checks** (`loans.rs` ~295-300):
- debt ≤ k·f_a·R_locked;
- collateral spot value ≤ that cap / tier LTV0;
- LP outstanding ≤ 1%.

**Sale-time check:** limit = k_sale·f_a·R_ref/LTV0_tier, with `R_ref = R·√(p_ref/p_mid)` and anchor value at `p_ref = max(p_mid, TWAP30)`. A dump therefore cannot shrink the limit or the value charged.

**f_a** (`pump.rs:235`):
- min over tiers of (protocol + lp × locked share);
- the creator fee is excluded;
- an LP mint that isn't supplied counts as 0% locked, so it fails closed.

**Dislocation budget:**
- gain = P·(anchor/p_mid − 1);
- limit = 0.5 × 2·f_a·Qe_locked·(√ratio − 1);
- gated for SOFT-2/ADL/SL, booked for every sale.

**Math:**
- `isqrt` is correct: Newton from a proven over-estimate, with no overflow.
- `sale_room`/`charge_sale` window logic is correct.
- `anchor_value` and `dislocation_gain` saturate to `u64::MAX`, which fails closed.

**Tests:**
- `h2_sale_time_cap_clamps…` exercises clamping and the next window, using LP outstanding to simulate drift.
- `n1_lowered_k_cannot_freeze_sales` covers N-1.
- I did not re-derive `test_oracle_attack.rs` line by line. Its stated break-even k* ≈ 0.39 matches my round-1 derivation.

**Product note (Info, N-5):** at R = 150 SOL, f_a ≈ 24.9 bps and k = 0.30, the token debt cap is ≈ 0.11 SOL, about one minimum loan. The fixture's 5k-SOL pool caps at ≈ 3.6 SOL.

### H-3 (`create_pda`, `util.rs`)

- The target must be system-owned and empty.
- If lamports = 0, the account is created with `create_account`.
- Otherwise the payer tops it up to rent, then `allocate` and `assign` are signed with the PDA seeds.
- This is equivalent to Anchor `init`. A target that is already program-owned is refused (`BadOwner`), so live accounts cannot be overwritten.
- `h3_…` pre-funds two future seqs and then queues two requests.

### M-1

- `needs_write_off` runs after each sale and auction fill and calls `write_off_bad_debt`: backing → insurance → junior → senior, CPIs before direct debits.
- `settle_bad_debt` remains as a fallback.
- Because the write-off now happens in the same instruction, no LP can exit between the shortfall and its booking.

### M-2

- `min_out·collateral ≥ tokens·debt` prevents bad debt and is covered by `m2_…`.
- Note: nothing bounds a self-repay sale by the debt. A large self-repay on a tiny loan is allowed (surplus is returned). This feeds F-1.

### M-3

- The vault is created idempotently, then `check_token_account(owner = loan PDA, mint)` runs. Pre-existing tokens count as collateral (a gift to the borrower, so invariant 1 holds).
- A delegate or close authority on the ATA cannot be set without the loan PDA's signature. The ATA address can only be created by the ATA program.
- BlockedWallet is checked by owner and data.

### M-4

- The stable price now follows down only via `twap_conf` or TWAP30.
- The R gate resets only after ≥ 60 s of low readings with no healthy observation in between. Residual: F-4.

### M-5

- With open loans, `raise_market` requires the same tier and LT/LT_full ≥ current values.
- The test exercises the guard. The pre-fix "fails" evidence rests on the code path, as noted in `SECURITY-FINDINGS.md`.

### Wind-down (b7c7eef) — new code, no issues found

- `require_distributing` needs `wind_down && total_principal == 0`.
- `wind_down_distribute` (insurance) and `wind_down_sweep_backing` (only `balance − creator_net`) book pro rata: junior gets the floor, senior the rest. Lamports are conserved.
- `wind_down_claim`:
  - pays only from free liquidity, so the queue stays reserved;
  - folds a live-epoch `JuniorUnstake` in and closes it;
  - void-epoch shares are refused;
  - `position.shares` is zeroed, so it cannot pay twice;
  - CPIs run before the direct close.
- `collect_treasury` in wind-down waits for zero principal and empty insurance.
- **Info:** `wind_down_claim` honours `PAUSE_LP_WITHDRAW`, and admin can renew that pause every 24 h. That is consistent with §6.2 but contradicts "withdraw-only, permissionless" (§10.3) if abused.

### CU commit c7d8250 (rounding, overflow, `size_sale`)

**`math.rs` u64 fast paths:** `(p as u64)/(d as u64)` and `div_ceil` are taken only when p, d ≤ u64::MAX, so they are bit-identical to the u128 path. Rounding is unchanged.

**`size_sale` (`risk.rs:106`):**
- Correctness:
  - It derives g from need/(1−f), adjusts ±8 steps, sets q = ⌈g·B/(Qe−g)⌉ (the exact smallest q with gross(q) ≥ g), then checks `value(q) ≥ need` and `value(q−1) < need` with direct quotes.
  - Fallback: a doubling bracket plus bisection. It terminates because `value(cap) ≥ need` is checked first.
  - `unwrap_or(cap)`/`clamp(1, cap)` only produce candidates that are then verified.
- **Under-repay:** impossible when need is reachable. The returned q satisfies `value(q) ≥ need`, and the sale executes at exactly that quote in the same instruction. The deliberate exception is the sale-cap clamp.
- **Over-sell:** bounded to ≤ ~1–2 base units. Because of the per-fee ceil steps and the R_real clamp, `value` is not monotone, so minimality is only local. Rounding goes up (it repays rather than under-repays).
- **Edge case (Info):** past the R_real cap `value` decreases. If `value(cap) < need` while a smaller q reaches need, `cap` is returned and the strict `quote_sell` fails with `NotSellable`. The old bisection had the same behaviour, and the caps keep the book far from R_real.

**`oracle.rs`:** `observe_with` reuses the prior-slot TWAPs that `observe` used to compute, and the conf ring is read before `record_conf`. Equivalent.

**`pump.rs`:** see F-3.

---

## Findings from ProgramHardening's own list (HANDOFF-hardening.md)

### F-1 Medium — self-sales can fill the shared sale window and freeze crash liquidations (weakens H-2)

**Location:**
- `liquidation.rs` ~880-901: `repay_with_collateral` uses strict `sale_cap` with no debt bound.
- ~749: TP/SL.
- `loans.rs` `add_collateral`: only the 10%-of-T collateral bound applies, not the manipulation bound.
- ~85: clamp mode refuses when room < 1% of the limit.

**Exploit:**
1. Before a crash, open K minimum loans from sybil wallets.
2. During the crash, at the start of each 120 s window, `add_collateral` worth the window, then `repay_with_collateral(tokens = remaining room)`. The loan goes Repaid and the collateral and surplus come back.
3. Honest HARD/SOFT liquidations in that window fail with `SaleCap`.
4. K loans freeze K windows. TP/SL with `sell_bps` up to 100% can do the same if keepers execute them.

**Impact:** liquidations are delayed in a crash, so lenders take bad debt. The attacker holds a free option on their own large loan. The cost is fees and impact on about one window of tokens per loan, and they win the race only if they land first in the window.

**Fix:**
- Keep separate counters: liquidations and auction fills get the full limit; self-repay, TP and SL get a separate sub-limit.
- Cap a self-repay at `size_sale(debt)`.
- Apply the manipulation collateral bound in `add_collateral`, or charge excess collateral to the borrower's sub-limit.

**Test:** min loan + `add_collateral` ≥ window + full-room self-repay, then a HARD liquidation of another loan in the same window. It must still sell.

### F-2 Low — C-1 blocks the venue-down auction fallback

**Location:** `start_auction` requires `ltv_conf` and TWAP30 even when `venue_down`.

**Impact:** while pump trading is halted, a freshly crashed loan has no sale path until TWAP30 catches up (about 1–3 h).

**Fix:** relax the check **only when sell is disabled (bit 4)**. `venue_down = disable_flags != 0` also covers bits 0–2, when trading is still live, so relaxing on that would reopen C-1 (see N-3).

**Test:** set bit 4 and start the auction without a TWAP30 breach (it must succeed). Set bit 0 only and repeat the C-1 dump (it must still fail).

### F-3 Info — `with_vaults` overstates `r_real` by this sale's parked fees

**Location:** `pump.rs:316`.

**Impact:** only the R_real sellability clamp in the post-sale cure check uses it, and the capped book never reaches that clamp. `qe` is correct.

**Fix:** re-read `AmmPool`, or pin the behaviour with a test.

### F-4 Low — seasoning reset on quiet markets

**Location:** `io.rs` `observe`, the `r_low_since` logic.

**Exploit:** two `[dump → crank → rebuy]` bundles 60 s apart with no honest observation between them. The result is a 72 h borrow DoS for two round trips of fees.

**Fix:** the proposed R_ref = R·√(max(p_mid, TWAP30)/p_mid) gate works.

**Test:** two dumped cranks 60 s apart with no honest crank. `in_gate_since` must be unchanged.

### F-5 Low (High if false) — f_a's LP-lock premise is unverified

**Location:** `pump.rs:216` `lp_locked_bps`.

**Issue:** f_a assumes PumpSwap `withdraw` pays out pro rata to `pool.lp_supply`, which includes burned LP. If it pays against LP-mint supply instead, outstanding LP recaptures the whole lp fee. f_a would then be ≈ 5× too high (24.9 vs 5 bps), giving an effective k ≈ 1.5 against k* ≈ 0.39, and H-2 reopens.

Circumstantial support: ANSEM has 0.6% of its LP outstanding and has not been drained, which would be trivial under mint-supply payout [INFERENCE].

**Fix and test:** simulate a withdraw on the Surfpool fork. Assert that payout = reserves × lp_in / pool.lp_supply.

---

## New findings in round 2

### N-1 High — guardian or attestor could freeze every sale path with `set_manip_k(0)` — **fixed in be34982, closed**

**Location (e00befc):** `markets.rs:507-520`, `liquidation.rs` `sale_cap`.

**Issue:** a limit of 0 made every liquidation, auction fill, protection sale and self-repay revert. That broke §6.2 (LIQUIDATE pauses ≤ 6 h; self-repay never pausable).

**Fix (verified):** `k_sale = max(k, DEFAULT_MANIP_K_BPS)`. Test: `n1_lowered_k_cannot_freeze_sales`.

**Residual (Low):** if admin raised k for a market and loans were written under that higher k, an attestor lowering k shrinks the sale window back to the default. Liquidations are throttled but not frozen.

### N-2 Medium — the sale window divided by the attestor-tightenable `market.ltv0_bps` — **fixed in be34982, closed**

**Issue:** `tighten_market(ltv0 → 0)` multiplied the sale limit by up to 3000×, which reopened H-2 for a drifted book.

**Fix (verified):** the sale window and the open-time collateral bound use `tier_params(tier).ltv0_bps`, and the tier is frozen while loans are open (M-5).

### N-3 Medium — `validate_venue` blocks every sale when pump sets any `disable_flags` bit

**Location:** `io.rs` `SaleAccounts::validate_venue` requires `disable_flags == 0`. Per the PumpSwap IDL (`research/pump-idl/pump_amm.json` ~8231), bit 0 = create pool, bit 1 = deposit, bit 2 = withdraw, bit 3 = buy, bit 4 = sell.

**Scenario:** pump disables create_pool, deposit or withdraw for maintenance. Selling still works on pump, but every VOUCH `liquidate`, `execute_protection` and `repay_with_collateral` reverts with `VenueDisabled`. This existed in b9eb59d and I missed it in round 1.

**Impact:**
- liquidations are blocked for as long as pump keeps the unrelated flag set;
- the never-pausable self-repay is blocked;
- `start_auction` treats these bits as `venue_down`, interacting with F-2.

**Fix:**
- `validate_venue`: require `disable_flags & (1 << 4) == 0` (sell).
- `venue_down`: sell disabled only.

**Test:** set bit 0 in the GlobalConfig fixture, then liquidate. It must sell.

### N-4 Low — an expired loan's auction can start at 0.5·TWAP30 (C-1 residual)

**Location:** `liquidation.rs` `auction_price` (`AUCTION_ANCHOR_FLOOR_BPS = 5000`), `start_auction` (no price condition for expired loans).

**Scenario:** with normal 60 s keeper cranks the conf ring covers about 25% of the window, so `twap_conf = None`. An atomic dump in the `start_auction` tx then sets the price to `max(dumped spot, 0.5·TWAP30)`. From the next slot, bids get roughly half price and the decay goes on to ~25%.

**Impact:**
- The borrower loses ≈ 1.05·D extra.
- The attacker's profit is negative under the token cap (gain ≤ 0.315·f·R against cost ≈ 0.586·f·R), so this is griefing or competitive-bidder capture.
- The `c1_auction_price…` test passes at ≥ 45%, so it doesn't pin this.

**Fix:** use a start-price floor of ≈ 0.9·TWAP30 (the decay supplies the discount), or require `twap_conf` coverage for the start.

**Test:** sparse cranks (60 s), expired loan, `[dump 50%, start_auction, rebuy]`. Assert start ≥ 0.9 × the TWAP30 value.

### N-5 Info

- The L-5 "mitigated" claim is inaccurate: `twap_conf` has no freshness bound relative to `now`. Add `now − end_ts ≤ CONF_MAX_HOLD_S`.
- The manipulation cap is very tight at low R (≈ 0.11 SOL of token debt at R = 150 SOL). Product impact, not security.
- The `size_sale` past-R_real edge (above).
- `wind_down_claim` honours `PAUSE_LP_WITHDRAW`.

---

## Coverage

**Re-read at HEAD:**
- `instructions/liquidation.rs`: every handler, `sale_cap`, `charge_dislocation`, `auction_price`, write-off.
- `instructions/loans.rs`: `open_loan`.
- `instructions/markets.rs`: `raise_market`, `set_manip_k`, `migrate_oracle`.
- `instructions/wind_down.rs`: all.
- `admin.rs`: `collect_treasury` gate.
- `util.rs` (`create_pda`), `io.rs` (`read_px`, `observe`, `validate_venue`), `state/oracle.rs` (conf ring, `twap_conf`, `confirm_pair`, `held`, sale and dislocation windows, stable).
- `risk.rs`: `size_sale`, cap math. `math.rs`: fast paths, `isqrt`. `pump.rs`: `lp_locked_bps`, `attack_fee_bps`, `with_vaults`, `net_of_gross`.
- `SECURITY-FINDINGS.md`, `HANDOFF-hardening.md`.
- Tests: `c1_*`, `h1_*`, `h2_*`, `n1_*`, `m2_*`.

**Not re-read in full:**
- `test_oracle_attack.rs` (model arithmetic);
- `test_malicious_cpi.rs`;
- `test_upgrade.rs`;
- the m3/m4/m5/h3 test bodies (names and assertions checked through `SECURITY-FINDINGS.md`);
- backing.rs and lender.rs diffs other than the H-3 path.

**Instructions unchanged since round 1** keep their round-1 coverage.
