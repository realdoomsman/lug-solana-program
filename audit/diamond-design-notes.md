# Diamond: design notes, threats and invariants (for the next review round)

Scope: the Diamond product (SPEC §3.6, D4 changed 2026-12-01) and the changes it made to Flex.
Diff: `219b7e3..HEAD` in `program/`. Round 4 (`audit/internal-review-4.md`) reviewed
`219b7e3..b822395`; round 4b (`audit/internal-review-4b.md`) reviewed `b822395..3f2be2b`. Commits:

| Commit | What |
|---|---|
| bd3bb41 | listing default k = 0.35 (research/11 §7), not Diamond-specific |
| ca9ca9e | Diamond state, bounds, errors, events; pure math with unit tests |
| c18129c | Diamond instructions (brake, 25% window and dislocation-budget shares included); Flex `open_loan`/`add_collateral` count Flex debt and collateral only against k·f_a·R; waterfall split out as `absorb_bad_debt` |
| 8f07a0d | `tests/test_diamond.rs` (one test per property) |
| 779a905 | the lifecycle fuzzer mixes Diamond and Flex |
| dae061a | IDL, TS client, golden vectors |
| a6ed659 | DIA-4: every Flex valuation prices the Flex collateral only |
| 06c66e5, a1028d2 | Surfpool e2e case 3 (`e2e/surfpool-diamond.mjs`, shared `e2e/fork.mjs`); docs |
| 2b13e6c, b822395 | DIA-5 per-product growth window, DIA-6 LTV ≤ LTV0; docs (round 4 reviewed up to here) |
| 4a03b5c | D4-L2: `penalty_bps` fixed at open on Flex and Diamond loans |
| f012878 | grace fee (owner decision 4, D4-I4) |
| dc86225 | D4-L1: the fee lender share earned over the term (`accrue_diamond_fee`) |
| dc8918f | D4-L4: `reclaim_market` closes the DiamondMarket |
| bf3e25e | D4-H1/M1: the payoff-price floor on every forced sale, surrender and recovery; D4-L3 stall rule; D4-I1 own-lot auction start |
| 6762bd9 | Diamond book ≤ 2 × spendable insurance (SPEC §3.6.5) |
| e09c1ae | D4-I5: substitution sweeps for `sell_diamond_slice` and `bid_diamond_auction` |
| 8b13014 | `test_upgrade.rs` re-baselined at the frozen pre-deploy layout (e09c1ae) |
| docs commits after 8b13014 | these notes, README, SECURITY-FINDINGS D4-*, `docs/oracle-attack.md` §8, SPEC §3.6.5 (round 4b reviewed up to 3f2be2b) |
| 0701c7f | D4-N3: recovery restores the junior loss only; senior's share refills insurance |
| e94d8bc | tests: the Flex penalty fixed at open in a real expiry sale; `migrate_oracle` on a v1 oracle (round 4c reviewed 3f2be2b..e94d8bc) |

## 1. What Diamond is

A fixed-term loan, 1–7 days, on L1 markets only. It opens at ≤ 25% LTV (and ≤ the market's
LTV0) on the Flex origination price (P_orig over prior-slot TWAP30 and the stable price). The
borrower pays an upfront fee and owes exactly the principal; using the 24 h grace costs 1.5× the
daily fee rate, pro rata. **No instruction reads a price for a Diamond loan before
`term_end + 24 h`.** After that, anyone may mark the loan defaulted. Keepers then sell it in
braked slices, with a keeperless Dutch auction behind them. **No forced sale ever goes below
the payoff price** (debt × (1 + π) / remaining collateral). A lot still unsold at the
termination bound is surrendered: the debt is written off, and the tokens are sold later, at
≥ the payoff price frozen at surrender, into the junior loss of the write-off and then insurance.

### Accounts

| Account | Seeds | Role |
|---|---|---|
| `DiamondBook` | `["diamond_book"]` | Σ outstanding Diamond principal, `book_cap_bps` (≤ 2000), `unearned` fee lender shares, counters |
| `DiamondMarket` | `["diamond", market]` | per-market `enabled` (off until `raise_diamond`), terms, Diamond part of the Market totals, `last_slice_ts`, Diamond growth window; closed by `reclaim_market` |
| `DiamondLoan` | `["dloan", borrower, mint, id]` | one loan; collateral in ATA(dloan, mint); fee, grace, penalty (fixed at open), floor and recovery fields |
| `LoanLock` (shared) | `["loan_lock", market, borrower]` | one open loan per wallet per market **across both products** |

Every Flex instruction deserializes `Account<Loan>`, so a `DiamondLoan` fails with
`AccountDiscriminatorMismatch` before any handler code runs
(`no_liquidation_before_maturity_even_at_minus_99pct` sends six Flex instructions at a Diamond
loan). Nothing is deployed yet, so layouts changed freely in this series (the Flex `Loan` gained
`penalty_bps`); they freeze at the first deploy, and `test_upgrade.rs` now upgrades from the
frozen pre-deploy layout (e09c1ae). The Diamond principal lives in `Pool.total_principal`
(rate 0, so `acc_a` is untouched) and in `Market.total_debt`, so utilization, junior ≥ 20%, the
book caps, the insurance target, wind-down and `reclaim_market` all see it.

### State machine

```
Active ──(repay to 0)─────────────────────────────────────────► Repaid ──close──► (closed)
  │  (term_end + 24 h, anyone: mark_diamond_default; books the rest of the fee)
  ▼
Defaulted ──slice (keeper, ≥ floor)──► Repaid (debt × 1.05 covered, rest returned in the same tx)
  │   └─(repay grace fee + debt × 1.05)─► Repaid
  │ (≥ 12 h after default and no slice for 2 h, or pump sell disabled: start_diamond_auction)
  ▼
Auction ──bid (≥ floor)──► Repaid    (from 7 d after default the round no longer resets)
  │
  │ (defaulted_at + 7 d + 600 s, lot unsold: settle_diamond, anyone)
  ▼
Surrendered ──recovery slice (keeper, ≥ frozen floor)──► … ──(lot sold out)──close──► (closed)
```

A loan whose collateral reaches 0 with debt left goes to `BadDebt` (only reachable by rounding,
since every sale is at ≥ the payoff price). `repay_diamond`, `close_diamond`,
`mark_diamond_default`, `accrue_diamond_fee` and `settle_diamond` are never paused.
`open_diamond` is under `BORROW`; slices, recovery and the auction are under the 6 h `LIQUIDATE`
scope.

## 2. Invariants (and where they are checked)

| # | Invariant | Enforcement / test |
|---|---|---|
| D-1 | After `open_diamond` (one P_orig read), no instruction changes a Diamond loan's status or collateral on price before `term_end + DIAMOND_GRACE_S` | Distinct discriminator (Flex cannot load it). Slices/auction require `Defaulted`/`Auction`, set only by `mark_diamond_default`, which checks time only (`DiamondLoan::defaultable`). Test: `no_liquidation_before_maturity_even_at_minus_99pct`; e2e case 3B on the fork (−70% whale dump) |
| D-2 | `Market.total_debt == Σ Flex principal + DiamondMarket.debt`; `Σ DiamondMarket.debt == DiamondBook.principal`; Diamond principal ⊂ `Pool.total_principal` | `reduce_debt` / `write_off_diamond` move all four together. `assert_mixed_invariants` after every Diamond test step and every fuzzer step |
| D-3 | `Σ (Flex + Diamond) collateral == Σ vaults == Market.total_collateral`; `Σ Diamond collateral == DiamondMarket.collateral` (a surrendered lot stays counted until sold) | same |
| D-4 | Market total ≤ §3.7 cap (both products); Flex part ≤ k·f_a·R_locked; Flex collateral part ≤ k·f_a·R_locked/LTV0; per-product hourly growth windows; Diamond LTV ≤ min(`DiamondMarket.ltv_bps`, `Market.ltv0_bps`) | `open_loan`, `open_diamond`. Tests: `flex_and_diamond_share_the_market_caps`, `fee_minimum_pro_rating_and_max_fee_guard` |
| D-5 | Diamond book ≤ min(`book_cap_bps` × pool capital, 2 × spendable insurance) at every open | `DiamondBook::fits`, `DIAMOND_BOOK_INSURANCE_MULT`. Test: `diamond_book_cap_is_a_share_of_pool_capital` |
| D-6 | Fee ≥ max(min fee, 0.5%/7 d pro-rated); ≥ 85% of it to lenders, earned linearly over the term, fully at full repay or default; vault = rent + idle + `DiamondBook.unearned` (+ donations) | `diamond_fee`, `Pool::split_interest`, `book_earned_fee`. Tests: `upfront_fee_is_earned_over_the_term`; the fuzzer replays every open, booking and repay and checks the vault gap |
| D-7 | Proceeds go only to the pool vault, insurance, the keeper (1/5 of the penalty, default slices only) and `loan.borrower` (SOL surplus and unsold tokens, never after a surrender) | `sell_diamond_slice`, `bid_diamond_auction` (`borrower` is `address = loan.borrower`; token returns check owner == borrower); recovery pays the tranches and insurance only |
| D-8 | A Diamond slice never takes more than 25% of the market's forced-sale window or of its gated dislocation budget | `ForcedSale::Diamond`, `fit_dislocation_share`. Test: `diamond_slice_leaves_flex_soft2_its_budget_in_the_same_window` |
| D-9 | Every default ends by `defaulted_at + 7 d + 600 s`: covered, or surrendered | 12 h + stall → auction; 7 d → last round; the bound → `AuctionOver`, `settle_diamond` surrenders. Tests: the three D4-H1 tests (`crash_and_surrender`) |
| D-10 | Repaying always returns every unsold token | `close_diamond` sends the whole vault balance; a slice that covers the debt returns the rest in the same tx. Tests: full repay, partial repay, post-default cure, slice surplus |
| D-11 | No forced sale (slice, fill, recovery) takes less than ⌈tokens × floor⌉; the floor never rises after a sale at the floor | `floor_proceeds` in min_out / bid cost; `floor_never_rises_after_a_sale_at_the_floor`; the fuzzer asserts it on every sale and fill |
| D-12 | Recovery proceeds restore the junior (same epoch) loss of the surrender, then go to insurance; senior losses are recorded, not restored (an instant-exit tranche restored in a step is JIT-capturable); the borrower gets none | `credit_recovery`. Tests: `surrender_with_short_insurance_restores_the_tranches_first`, `genuine_crash_that_stays_down_surrenders_and_recovers_only_above_the_floor`; the fuzzer replays every recovery |

## 3. Threats

**T-1. Pump-to-borrow at open.** The borrowing price is the Flex P_orig: min(spot exit, κ'·TWAP30,
κ'·P_stable) on prior-slot data, with |p_mid − TWAP30| ≤ 10%, the 90 s freshness rule, the 72 h
seasoning gate and the worst creator fee. A same-slot pump moves nothing the open reads.
A multi-slot pump moves TWAP30 by at most ±10% per 60 s sample and P_stable by at most 6%/h, and
the min() takes the lower. At 25% LTV a borrower who pumped P_orig by 10% is still at 27.5%
true LTV. Residual: as for Flex, a long, expensive pump raises the anchors. The 25% LTV is the
margin, and the floor is computed from that P_orig, so an inflated P_orig also inflates what a
lot must fetch.

**T-2. Forcing a default.** Only time defaults a Diamond loan. `mark_diamond_default` is
permissionless but checks `now ≥ term_end + 24 h` and `principal > 0`. Marking early is
impossible; marking late changes nothing except when the sale may start.

**T-3. Dump around the slice.** An attacker who knows a default is coming dumps the pool so a
keeper slice sells cheaply, then buys back. Bounds: the **floor** (no sale below the payoff
price, T-4); the **brake** (no slice while `p_mid < 90% × max(TWAP30, TWAP_2m)`); **size** (≤ 25%
of the window k·f_a·R_ref/LTV0 and of the gated dislocation budget, ≤ what repays debt × 1.05);
**rate** (one slice per market per 600 s, keeper-only, min_out = max(97% of the quote, floor));
**borrower cure** at any time before surrender.

**T-4. Held deep dump (D4-H1, fixed).** Round 4 showed the old residual was profitable for a
defaulter with a low unrecoverable fee: hold a −90% dump until TWAP30 converges, let the slices
and the auction sell the lot at ≈ 10% of P_orig, buy everything back (lenders −11.6 SOL,
attacker +8 SOL at R = 1,000 SOL). Now every forced sale is at ≥ the payoff price, 26.25% of
P_orig at max LTV, so lenders lose nothing and buying the lot back costs at least the debt plus
the penalty the defaulter skipped. A held dump below the floor sells nothing; the lot is
surrendered, insurance carries the write-off (lenders whole while insurance lasts, which the
2× tie sizes for), and recovery slices sell it only at ≥ the frozen floor. The floor is anchored
to the loan's own terms, not to a TWAP the dump drags down, and is not snapshotted at the mark
(a mark right after a 2-minute dump changes nothing). Residual: a held dump that stays above the
floor still takes the borrower's surplus (lenders whole). Worked numbers and the choice of the
floor: SPEC §3.6.5. Tests: `held_dump_never_sells_below_the_payoff_and_the_lot_goes_to_insurance`
(cap-size hold, then the dump unwinds), `genuine_crash_that_stays_down_surrenders_and_recovers_only_above_the_floor`
(a real −85% crash that stays down for weeks), `surrender_with_short_insurance_restores_the_tranches_first`.

**T-5. Diamond sales starving Flex liquidations (E-1 / F-1 class).** Diamond slices, recovery
sales and auction fills may fill only the first 25% of each 120 s forced-sale window and only
25% of the gated dislocation budget. Flex HARD/SOFT-1 always keep ≥ 75% of the window and
SOFT-2/ADL/SL ≥ 75% of the dislocation budget. Test:
`diamond_slice_leaves_flex_soft2_its_budget_in_the_same_window`.

**T-6. Diamond exposure blocking, loosening or griefing Flex (DIA-2, DIA-4, DIA-5).** Flex checks
`Market.total_debt + p ≤ §3.7 cap` and `(total_debt − DiamondMarket.debt) + p ≤ k·f_a·R_locked`;
the collateral bounds use `total_collateral − DiamondMarket.collateral`. Every Flex valuation
prices the exit of the Flex collateral only (`flex_collateral`, `origination_check`'s `c_val`).
Each product has its own hourly growth window. With no DiamondMarket account every check reduces
to the pre-Diamond one exactly. The account is read through a PDA-seeded unchecked slot (owner,
discriminator and `market` checked in `diamond_totals`); a missing account reads as (0, 0), the
stricter direction for Flex. Tests: `diamond_collateral_does_not_move_flex_health`,
`flex_and_diamond_share_the_market_caps`.

**T-7. Account substitution.** All Diamond accounts are PDA-constrained or address-constrained.
Per-slot sweeps (random key, same-owner lookalike, fake-owned copy) cover every slot of
`sell_diamond_slice` and `bid_diamond_auction` (`test_malicious_cpi.rs`): all refused except
another listed buyback recipient's WSOL account on the slice, which is equally valid for pump.

**T-8. Auction give-away (D4-L3, D4-M1, D4-I1, fixed).** The auction opens only once the slice
sale has stalled for 2 h after the 12 h bound, or while pump's sell flag is set, so it cannot
take over a progressing sale. Its start and reset value the lot on its own exit. Every round,
the last included, is floored at the payoff price; nothing goes for 0.

**T-9. Fee timing and LP capture (D4-L1, fixed).** The lender share is held as
`DiamondBook.unearned` and earned linearly; an open moves no share price.
`accrue_diamond_fee` books it as it accrues (keepers crank it). Residual: between cranks the
share price steps; a depositor who joins just before a crank captures at most the accrual since
the last crank.

**T-10. Admin and role powers (D4-L2, fixed).** `raise_diamond` (admin, Squads timelock) sets
terms inside hard bounds; a loan's term_end, fee rate, penalty and P_orig are fixed at open. The
guardian/attestor can only disable, raise the fee or lower LTV/term, and `tighten_market`
lowering LTV0 binds Diamond too. `reclaim_market` closes the DiamondMarket (D4-L4).

**T-11. Rounding.** Fee and grace fee round up against the borrower. Payoff ⌈D·(1+π)⌉. Floor
⌈payoff·2⁶⁴/c⌉ and floor proceeds ⌈t·floor/2⁶⁴⌉, both against the sale. Split: penalty
min(⌊P·π/(1+π)⌋, ⌊D·π⌋), keeper ⌊pen/5⌋, insurance ⌊2pen/5⌋, lenders the rest. Write-off loss
= remaining principal. The fuzzer replays every Diamond transaction field for field.

**T-12. Correlated crash.** All Diamond loans in a crash default together at maturity. With
zero recovery for floor-hit loans the S3 stress (half the book) is carried by insurance: the
book is ≤ 2 × spendable insurance on chain, and a surrender lowers the cap by itself (SPEC
§3.6.5).

## 4. Parameters

See SPEC §3.6.1. On chain (`constants.rs`): `DIAMOND_MAX_LTV_BPS` 2500, `DIAMOND_MAX_TERM_DAYS` 7,
`DIAMOND_FEE_FLOOR_BPS` 50 (`..._MAX_BPS` 500), `DIAMOND_FEE_MIN_LAMPORTS` 500,000
(`..._MIN_MAX_LAMPORTS` 10,000,000), `DIAMOND_BOOK_MAX_BPS` 2000, `DIAMOND_BOOK_INSURANCE_MULT` 2,
`DIAMOND_GRACE_S` 24 h (grace fee: `GRACE_RATE_MULT_BPS` 15,000), `DIAMOND_SLICE_SPACING_S` 600,
`DIAMOND_SALE_SHARE_BPS` 2500 (window and dislocation budget), `DIAMOND_BRAKE_BPS` 1000,
`DIAMOND_SLIP_BPS` 300, `DIAMOND_AUCTION_AFTER_S` 12 h, `DIAMOND_STALL_S` 2 h,
`DIAMOND_FINAL_AFTER_S` 7 d. The penalty is `Config.penalty_bps` (5%) at open, stored on the loan.

## 5. Review asks (delta b822395..HEAD)

1. D4-H1: check that every forced-sale path enforces the floor with the right rounding (slice
   min_out, bid cost after `sale_cap`, recovery with the frozen floor) and that no path can
   lower it (the floor depends only on the loan's principal, penalty and collateral).
2. Surrender accounting: `recover_senior`/`recover_junior` from `absorb_bad_debt`'s split, the
   junior-epoch guard, recovery restoring junior only (senior's share refills insurance), and
   the lot staying in `Market.total_collateral`/`DiamondMarket.collateral` (D-3) and
   `flex_part` (Flex unaffected).
3. Fee amortisation: `DiamondBook.unearned` outside idle (vault ≥ rent + idle still holds), and
   that every Active → non-Active transition books the rest.
4. Grace fee: paid first; partial repays during the grace accrue on the remaining principal.
5. The insurance tie: `spendable(insurance)` at open; is 2× the right multiple (SPEC §3.6.5 S3)?
6. D4-I2: keep 600 s slice spacing at launch, or move to 120 s (SPEC §3.6.5 tradeoff)?
