# Security findings: dispositions

Sources: `audit/internal-review-1.md` (InternalReview-1, commit b9eb59d),
`audit/internal-review-2.md` (the fix-only re-review of b9eb59d..be34982; it also reported
N-1..N-5 and verified the F-1..F-5 follow-ups), `audit/internal-review-3.md` (InternalReview-3,
re-review of be34982..0c3494e plus the follow-ups: every round-2 item closed, three Info items R3-1..R3-3)
and `audit/internal-review-4.md` (InternalReview-4, the Diamond product, 219b7e3..b822395; D4-*). Each fix lands in its
own commit (or, where two fixes share code, one commit naming both) with a regression test.
Each test was run against the pre-fix binary and failed on the exploit path, with these
exceptions:
- unit tests of pure functions, which show the old behaviour in the test itself: F-3
  (`after_trade_uses_the_post_sale_parked_fees`), L-5 (`twap_conf_needs_a_fresh_newest_sample`),
  the reserve-at-anchor fix (`reserve_at_anchor_undoes_a_dump_with_virtual_reserves`);
- `f1_stop_loss_cannot_fill_the_liquidation_share`, `f1_add_collateral_respects_the_manipulation_bound`
  and `f1_self_repay_min_proceeds_blocks_a_sandwich` were not run pre-fix (new paths and changed
  instruction layouts); the F-1 tests that did run pre-fix are `f1_self_repay_cannot_starve_liquidations`
  (pre-fix SaleCap) and `f1_take_profit_sells_only_the_debt` (pre-fix: sold all);
- I-2's `remove_keeper` is a new instruction (its last-keeper guard failed pre-fix: removed);
- the Diamond tests (DIA-1, DIA-2, DIA-4) were written with the new instruction layouts (the
  Flex instructions gained the DiamondMarket PDA), so they were shown to fail by mutation in
  the WSL mirror instead of on a pre-fix binary (2026-12-01): with `flex_collateral` returning
  `market.total_collateral`, `diamond_collateral_does_not_move_flex_health` fails (Flex LTV
  4416 → 4443 bps after the Diamond open); with `fit_dislocation_share` returning `tokens`,
  `diamond_slice_leaves_flex_soft2_its_budget_in_the_same_window` fails (the unclipped slice
  overruns the gated budget, `DislocationBudget`);
- the round-4 Diamond tests were likewise shown to fail by mutation in the WSL mirror
  (2026-12-01): floor forced to 0 → `held_dump_never_sells_below_the_payoff_and_the_lot_goes_to_insurance`
  fails (the slice sells into the held dump); stall rule removed →
  `auction_waits_until_the_slice_sale_stalls` fails; market-wide auction start value →
  `auction_starts_from_the_lots_own_exit` fails (start price 4,176,691,580,213,480,518 vs
  4,201,681,907,367,904,297); recovery proceeds all to insurance →
  `surrender_with_short_insurance_restores_the_tranches_first` fails (junior still owed 3 SOL).
  D4-L1, D4-L2, D4-L4, the grace fee and the insurance tie are new behaviour whose tests assert
  the new values directly;
- L-2's clamped-reimbursement branch is unreachable with current rents (below
  `RELAYER_REIMB_MAX`) and has no test.
Every finding has a final disposition below.

| ID | Sev | Disposition | Commit | Regression test |
|---|---|---|---|---|
| C-1 | Critical | Fixed; closed in round 2 (residual N-4 fixed) | 033e71e, f0ff351 | `test_liquidation.rs`: `c1_*` (4) |
| H-1 | High | Fixed; closed in round 2 (≥ 3 bundles bounded by H-2, accepted) | 2101171 | `h1_two_bundle_dump_cannot_confirm_a_healthy_loan` |
| H-2 | High | Fixed; round-2 conditions met: F-1 fixed, F-5 verified true | 02b5145, 598fb90, 0cc03a8, be34982, 89aa302 | `test_oracle_attack.rs` (5), `h2_*`, `n1_*`, `f1_*` |
| H-3 | High | Fixed; closed in round 2 | 0899feb | `test_pool.rs`: `h3_prefunded_withdraw_request_pda_does_not_block_the_queue` |
| M-1 | Medium | Fixed; closed | bc3b195 | `bad_debt_waterfall_insurance_then_junior`, `backing_is_first_loss_in_bad_debt` |
| M-2 | Medium | Fixed; closed (self-repay also debt-bounded since F-1) | 64a9f46 | `m2_self_repay_cannot_create_bad_debt` |
| M-3 | Medium | Fixed; closed | 1b2de05 | `m3_precreated_vault_and_prefunded_block_pda_do_not_block_a_borrower` |
| M-4 | Medium | Fixed (stable price; R gate completed by F-4) | 1faf142, 6e00c7c | `m4_one_slot_dump_cannot_reset_seasoning_or_crash_stable_price`, `f4_two_dump_bundles_cannot_reset_seasoning` |
| M-5 | Medium | Fixed (LT/tier); keeper-set residual accepted | 95b54e5, 67527f4 | `m5_admin_cannot_make_a_healthy_loan_liquidatable` (fails on the exploit pre-fix), `m5_raise_market_cannot_lower_live_liquidation_terms` |
| L-1 … L-8, I-1 … I-7 | Low/Info | see "Low and Info" below | | |
| A-1 | Low (own tests) | Fixed | e00befc | `test_upgrade.rs` |
| N-1 | High (round 2) | Fixed; verified in round 2 | be34982 | `n1_lowered_k_cannot_freeze_sales` |
| N-2 | Medium (round 2) | Fixed; verified in round 2 | be34982 | `h2_sale_time_cap_clamps_liquidations_per_window` (k-independent drift) |
| N-3 | Medium (round 2) | Fixed | f0ff351 | `n3_only_the_sell_flag_stops_sales` |
| N-4 | Low (round 2) | Fixed | f0ff351 | `c1_auction_price_is_anchored_and_no_same_slot_bid`, `c1_cusp_reset_is_anchored` (≥ 85% floor) |
| N-5 | Info (round 2) | See "Round 2" below | 3d218e6 | `twap_conf_needs_a_fresh_newest_sample` |
| F-1 | Medium (round 2) | Fixed | 89aa302 | `f1_*` (5) |
| F-2 | Low (round 2) | Fixed | f0ff351 | `f2_sell_disabled_auction_skips_only_the_slow_anchor` |
| F-3 | Info (round 2) | Fixed | e0a4f09 | `after_trade_uses_the_post_sale_parked_fees` |
| F-4 | Low (round 2) | Fixed; R_ref on Qe since fcf76fe | 6e00c7c, fcf76fe | `f4_two_dump_bundles_cannot_reset_seasoning`, `reserve_at_anchor_undoes_a_dump_with_virtual_reserves` |
| F-5 | Low (High if false) | **Verified true**; no code change needed | b5842bd | `test_lp_withdraw.rs`, `scripts/surfpool-lp-withdraw.sh` |
| R3-1 | Info (round 3) | Fixed | 7a28f7c | `r3_1_live_loan_terms_hold_with_an_undercounted_open_loans` |
| R3-2 | Info (round 3) | Fixed | 07dcdbb | `l8_reclaim_waits_for_unclosed_loans_and_anyone_can_close_them` (non-ATA destination refused) |
| R3-3 | Info (round 3) | No issue (50% protection share confirmed) | | |
| E2E-1 | Low (BackendE2E fork) | Fixed | 46f40b9 | `dislocation_budget_rolls_and_limits` (unit; pre-fix it asserted the refusal) |
| K-1 | Info (research/11) | Changed: listing default k 0.30 → 0.35, every tier | bd3bb41 | `break_even_k_and_margin` (≥ 10% margin), `listing_defaults_match_spec_3_7` |
| DIA-1 | Low (found while building Diamond) | Fixed before landing: Diamond slices and Diamond auction fills take ≤ 25% of the forced-sale window and of the gated dislocation budget, so a Diamond default being sold cannot starve Flex SOFT-2/ADL/SL (the E-1 class) | c18129c | `diamond_slice_leaves_flex_soft2_its_budget_in_the_same_window` |
| DIA-2 | Info (found while building Diamond) | Fixed before landing: the Flex manipulation cap and collateral bounds count Flex debt and collateral only; the §3.7 cap counts both products | c18129c | `flex_and_diamond_share_the_market_caps` |
| DIA-3 | Superseded by D4-H1 | The held-dump residual is closed for lenders by the payoff-price floor on every forced sale (D4-H1); a held dump above the floor can still take the borrower's surplus (documented residual, SPEC §3.6.3) | bf3e25e | `held_dump_never_sells_below_the_payoff_and_the_lot_goes_to_insurance` |
| DIA-4 | Medium (found in review of the Diamond branch) | Fixed: Flex health, the auction price, P_orig and the jump bound priced each Flex loan against the market's *total* collateral, so a large Diamond loan could push healthy Flex loans over LT (or block withdrawals/extensions) with no price move. Every Flex valuation now uses the Flex collateral only; the 10%·T cap still counts both | a6ed659 | `diamond_collateral_does_not_move_flex_health` |
| DIA-5 | Low (review of the Diamond branch) | Fixed: one shared hourly growth counter let a Diamond borrow (up to 25% of the §3.7 cap) lock every Flex open (≈ k·f_a·R) out of the market for the hour. Diamond now has its own `DiamondMarket.window_*`; `Market.window_*` counts Flex only; the shared §3.7 total-debt cap still bounds both | 2b13e6c | `flex_and_diamond_share_the_market_caps` |
| DIA-6 | Low (review of the Diamond branch) | Fixed: a guardian/attestor `tighten_market` lowering LTV0 did not bind Diamond (only `tighten_diamond` did). Diamond LTV is now min(`DiamondMarket.ltv_bps`, `Market.ltv0_bps`) | 2b13e6c | `fee_minimum_pro_rating_and_max_fee_guard` |
| D4-H1 | High (InternalReview-4) | Fixed: every slice, auction fill (start, cusp reset, final round) and recovery sale takes ≥ ⌈tokens × payoff price⌉, the price at which the remaining lot pays debt × (1 + π) (26.25% of P_orig at max LTV, from the loan's own pre-default terms). A held dump sells nothing; the lot is surrendered, insurance carries the write-off, and recovery sales at the frozen payoff price restore the junior loss first, then insurance (D4-N3). Worked numbers: SPEC §3.6.5 | bf3e25e | `held_dump_never_sells_below_the_payoff_and_the_lot_goes_to_insurance`, `genuine_crash_that_stays_down_surrenders_and_recovers_only_above_the_floor`, `surrender_with_short_insurance_restores_the_tranches_first`; lib `floor_never_rises_after_a_sale_at_the_floor`; fuzzer floor assertion |
| D4-M1 | Medium (InternalReview-4) | Fixed: the final round decays to the cusp, never below the floor; past `defaulted_at + 7 d + 600 s` no fill or slice lands and `settle_diamond` surrenders the lot (never to the borrower) | bf3e25e | `crash_and_surrender` steps in the three D4-H1 tests (final-round bid refused at the floor, `AuctionOver` at the bound, surrender); lib `auction_never_goes_below_the_floor` |
| D4-L1 | Low (InternalReview-4) | Fixed: the fee lender share is earned linearly over the term (`DiamondBook.unearned`, `accrue_diamond_fee`), fully at full repay or default | dc86225 | `upfront_fee_is_earned_over_the_term` |
| D4-L2 | Low (InternalReview-4) | Fixed: `penalty_bps` is stored on the loan at open, Flex and Diamond | 4a03b5c | `penalty_is_fixed_at_open_for_both_products` |
| D4-L3 | Low (InternalReview-4) | Fixed: `start_diamond_auction` also needs no slice of the loan for `DIAMOND_STALL_S` (2 h), unless pump's sell is disabled | bf3e25e | `auction_waits_until_the_slice_sale_stalls` |
| D4-L4 | Low (InternalReview-4) | Fixed: `reclaim_market` closes the DiamondMarket (refused while it holds Diamond debt, collateral or loans) | dc8918f | `reclaim_closes_the_diamond_market` |
| D4-I1 | Info (InternalReview-4) | Fixed: the auction start and cusp reset value the lot on its own exit | bf3e25e | `auction_starts_from_the_lots_own_exit` |
| D4-I2 | Info (InternalReview-4) | Accepted for launch: ~18 h clear time at the max caps; a 120 s spacing is safe under both 25% shares and would cut it to ~3.6 h, at 5× the sustained sell pressure (SPEC §3.6.5). Decide from beta-0 keeper data | — | — |
| D4-I3 | Info (InternalReview-4) | Accepted (the DIA-4 trade-off): Flex valuations ignore Diamond collateral, which exits through the same pool only in a default, braked and ≤ 25% of each window; documented in SPEC §3.7 | — | — |
| D4-I4 | Info (InternalReview-4) | Fixed: grace usage costs 1.5 × the daily fee rate, paid first at repay | f012878 | `grace_fee_accrues_pro_rata_and_is_paid_first` |
| D4-I5 | Info (InternalReview-4) | Fixed: per-slot substitution sweeps for `sell_diamond_slice` and `bid_diamond_auction`; every substitution refused except another listed buyback recipient on the slice (as for `liquidate`) | e09c1ae | `sweep_sell_diamond_slice_every_slot`, `sweep_bid_diamond_auction_every_slot` |
| D4-X1 | Medium (owner sizing rule, 2026-12-01) | Fixed: a floor-hit default recovers nothing from sales, so the Diamond book is also ≤ 2 × spendable insurance (S3 stress in SPEC §3.6.5) | 6762bd9 | `diamond_book_cap_is_a_share_of_pool_capital` |
| D4-N1 | Low (InternalReview-4b) | Accepted by the owner (2026-12-01, SPEC §13 Q12): the floor protects lenders only; a dump held just above it can take a defaulter's whole equity (up to ≈ 2.95·D per loan). Disclosed verbatim in the borrower risk text (SPEC §3.6.5); 600 s slices kept (the exposure grows with the sale rate). A pre-default high-water anchor for slices is a v1.1 candidate | — | — |
| D4-N2 | Info (InternalReview-4b) | Accepted, documented (SPEC §3.6.5): a lot worth more than the payoff at surrender is forfeited to junior and insurance | — | — |
| D4-N3 | Info (InternalReview-4b) | Fixed for senior: recovery restores only the surrender's junior loss (same epoch; 13-day exit cooldown), and senior's share refills insurance, so a deposit just before a recovery slice cannot step in and out. Residual: junior holders of the same epoch at the time of the sale share the restore. Residual R7-L1 (before the surrender): the write-off waits for the surrender (D4-H1 by design), so during the default week share prices do not show a lot trading below the floor and seniors can still exit instantly at par; the seniors who stay carry any senior part of the shortfall, which needs a loss beyond insurance and junior (book ≤ 2 × insurance, correlated defaults) | 0701c7f | the fuzzer replays every recovery split exactly; `surrender_with_short_insurance_restores_the_tranches_first` |
| D4-N4 | Info (InternalReview-4b) | Accepted, documented (SPEC §3.6.2 step 8, §3.6.5): a lot that never reaches its frozen floor stays in the market totals and blocks `reclaim_market` | — | — |
| R4c-1, R4c-3 | Info (InternalReview-4c) | Accepted, documented (SPEC §3.6.5): a senior loss at surrender comes back only through the insurance it refills; a junior deposit just before a recovery sale shares the junior restore, bounded by the 13-day lock | — | — |
| R4c-2 | Info (InternalReview-4c) | `DiamondLoan.recover_senior` kept as reporting-only (documented on the field); no instruction reads it | — | — |
| OR1-H1 | High (offchain-review-1 H-1, program part) | Fixed, round 5 PASS (`audit/internal-review-5.md`): a take-profit or stop-loss that is new or changed must be out of the money by `PROTECTION_TRIGGER_MARGIN_BPS` (2%): TP ≥ ⌈hi·1.02⌉, SL ≤ ⌊lo·0.98⌋, [lo, hi] = the prior-slot raw price (≤ 90 s old) and the stable price, plus the live spot at `open_loan`. Before, a crafted signed transaction could arm an SL above the price (or a TP at 1) that sold 100% of the collateral one `persist_s` later. `set_protection` now reads the Oracle. An unchanged rule is not re-checked; disarming needs no price. Residual (R5-I2): a crafted rule 2% out of the money still fires after a held 2% move (SL sales stay inside the window share and dislocation budget); the off-chain intent binding of H-1 closes the delivery path | f5c8729 | `protection_triggers_must_be_out_of_the_money` (fails with the bound removed) |
| R5-L1 | Low (InternalReview-5) | Accepted: in a fast rally the stable price lags (≤ 6%/h), so the closest allowed SL can sit far below spot until it catches up. A product cost, not a security issue. The API returns `protectionBounds` (the highest allowed SL ⌊lo·0.98⌋ and the lowest allowed TP ⌈hi·1.02⌉, from the same band; app d816bd3), and the web `ProtectionEditor` shows both limits (as the highest stop-loss and lowest take-profit), explains the rally lag and blocks signing outside them (app ad05907, LugApp). Relaxing `lo` to min(last, max(stable, TWAP30)) is the option if it bites | — | — |
| R5-I1 | Info (InternalReview-5) | Documented for clients: arming a new TP/SL needs a prior-slot observation ≤ 90 s old; a crank in the same transaction does not count. Send `crank_prices`, then `set_protection` in a later slot (BackendSync's builder does this) | — | — |
| R5-I2 | Info (InternalReview-5) | Accepted: the residual 2% rule above | — | — |
| R5-I3 | Info (InternalReview-5) | Confirmed: `git diff --stat f5c8729 fc59576` touches only README.md and SECURITY-FINDINGS.md (fc59576 is a docs commit; the review header's "security.json metadata change" describes O-15, 1c8f44c/3077dd1, before the range), so the f5c8729 hash `4cda5d4d…` is fc59576's. `security.json` placeholders are filled at release | — | — |
| OR4-1 | Medium (offchain-review-4 R4-1, program part) | Fixed; rounds 6 and 6b PASS (`audit/internal-review-6.md`, `-6b.md`): keeper sales (`liquidate`, `execute_protection`, `sell_diamond_slice`) took min_out from the in-transaction pool, so a same-slot front-run (sales now also go out through Sender/RPC, not bundle-only) dragged min_out down with the fill. min_out is now the highest of (a) the snapshot quote less the sale's slip, (b) the **oracle floor**: `tokens` quoted on the pool moved back along its constant product to the sale anchor (`Prices::p_sale_anchor`, R6-M1), less min(slip, 6%) (R6-L2) (`risk::oracle_min_out`; no anchor: `StaleOracle`), and (c) ⌈tokens·`min_px_q64`/2⁶⁴⌉, the keeper's lowest acceptable average fill (new trailing argument, 0 = none). A per-token price, not lamports: after a front-run HARD/expiry sales size to the same lamports with more tokens. Residuals: a front-run inside the capped slip still worsens the fill (bounded by it, and by `min_px_q64` when the keeper sets it, which the keeper does since app b9fdd69); a genuine fall faster than the capped slip within the anchor's lag fails that attempt with `Slippage`; the two-bundle case R6b-L1 below. `repay_with_collateral` already had `min_proceeds` (F-1) | 97a9118 | `r4_1_sandwiched_liquidation_fails_on_the_oracle_anchor`, `r4_1_keeper_price_floor_refuses_a_front_run_inside_the_slip`; lib `oracle_floor_undoes_a_front_run` |
| R6-M1, R6-L1 | Medium, Low (InternalReview-6) | Fixed; round 6b PASS: the R4-1 anchor was min(prior-slot raw sample, TWAP_2m). One dumped sample written by an atomic [dump, crank, rebuy] in an earlier slot lowered it and reopened the sandwich (M1); one pumped sample raised it and blocked sales (L1). The anchor is now the **median of the three newest earlier-slot confirmation samples** (distinct slots ≥ 2 s apart; the newest ≤ 15 s old and **all three ≤ 30 s old**, `SALE_ANCHOR_MAX_AGE_S`; `Oracle::sale_anchor`). A young ring (fewer than three earlier-slot samples) uses the confirmation pair (the higher of two); otherwise no anchor means `StaleOracle`. Moving the median takes two samples in distinct slots, and the age bound puts both in the 30 s before the sale (two dumps placed between 60 s cranks no longer count; the first version had only the newest-age check). The keeper cannot guarantee that two of the three newest are its own (R6b-L1). Lag: a real move shows once two samples carry it; a fall faster than 6% within that lag fails the sale until the next sample, with the auction fallback 60 s into the breach | 8e419d3, 85b7e08 | `r6_m1_dumped_earlier_sample_does_not_open_a_sandwich`, `r6_m1_dumped_earlier_sample_after_an_honest_crank`, `r6_m1_two_old_dumped_samples_do_not_make_the_anchor` (fails with the newest-only age check), `r6_l1_pumped_earlier_sample_does_not_block_a_sale`; lib `sale_anchor_is_a_median_one_sample_cannot_move` |
| R6-L2 | Low (InternalReview-6) | Fixed; round 6b PASS: the oracle-floor term used the sale's ladder slip (up to 25% late in a breach). It now uses min(slip, `ORACLE_FLOOR_SLIP_MAX_BPS` = 6%); the live-quote term keeps the ladder | 8e419d3 | via the R6-M1 tests (19% front-run refused) |
| R6-I1..I3 | Info (InternalReview-6) | I1 documented (`docs/oracle-attack.md` §7, SPEC §6.5): every keeper sale needs three confirmation samples from earlier slots, ≥ 2 s apart, the newest ≤ 15 s and all ≤ 30 s old (keepers cranking every ≤ 10 s meet it; slower ones crank twice before selling); the auction needs none. Tests and the fuzzer follow that cadence (`Env::keeper_samples`, `confirm_and_flag`); 15% of fuzz sales skip it and are refused with `StaleOracle`. I2 accepted (rounding errs low, live fee tier). I3 fixed by the four cross-slot tests above | — | — |
| R6b-L1 | Low (InternalReview-6b) | Accepted residual, documented (SPEC §3.7, §6.5; `docs/oracle-attack.md` §6–7; RUNBOOK k raises): inside the 30 s window an attacker who wins slot order lands two dump-crank bundles among the three newest samples (the ring's 2 s spacing can also drop a keeper crank right after one), so the median is dumped and a sandwiched `liquidate(min_px_q64 = 0)` falls back to the live quote less 6%. Unprofitable at the default k = 0.35 (≈ 0.0029·x·R gain vs ≥ 0.0075·x·R for three round trips); break-even near k ≈ 0.9 (k·f_a/LTV0 = 3f at f = f_a = 25 bps, LTV0 30%), so any admin raise of k above ~0.8 needs a re-review first. The keeper's `min_px_q64` refuses it, and the keeper always passes one (app b9fdd69). Not added: a ≥ 4 s span rule (three consecutive samples already span ≥ 4 s by the ring's spacing, so it refuses nothing) and min(median, TWAP_2m) (it can only lower the anchor) | — | `r6b_l1_two_bundle_residual_is_stopped_by_the_keeper_price` (the keeper price refuses it; with 0 it sells, recording the residual) |
| R6b-I1..I3 | Info (InternalReview-6b) | I1 keeper cadence and I3 fast-cascade trade-off documented in `docs/oracle-attack.md` §7 and SPEC §6.5; I2 doc comments (`sale_min_out`, `Oracle::sale_anchor`) and this table aligned with the code (newest ≤ 15 s, all ≤ 30 s), and the "keeper bounds the median" claim corrected | — | — |
| R7-H1 | High (InternalReview-7) | Fixed: a Flex auction could strand collateral it could never sell (a top-up during the auction grew `collateral` but not `lot_remaining`; a dust lot re-priced to 0 at a cusp reset), so the loan stayed in `Auction`, the shortfall never ran the §6.10 waterfall and interest kept accruing on dead principal. `add_collateral` is refused in `Auction` (repay is the cure; a top-up cannot take a loan out of the auction); every bid round offers the whole remaining collateral (`lot_remaining` kept equal to it); the bid price never drops below ⌈2⁶⁴/lot⌉, at which the whole lot costs 1–2 lamports, so the lot always sells and the inline write-off runs (`flex_auction_price`) | ef0ef5f | `r7_h1_top_up_during_auction_cannot_strand_the_loan`, `r7_h1_dust_left_at_a_cusp_reset_still_sells`; lib `every_lot_has_a_bid_price` |
| R7-M1 | Medium (InternalReview-7) | Fixed: `flag_liquidatable` cleared a breach on a same-transaction spot, so `[buy → flag → sell]` reset `breach_since`/`liq_rounds` and held the auction off. A clear now also needs the loan healthy at the lower of the two newest earlier-slot confirmation samples (`Oracle::cure_pair`, newer ≤ 15 s) and on TWAP_2m when present; otherwise the breach stays. `Flagged.kind` reports the breach kept. Not added: the optional 120 s re-breach memory (a clear now needs a recovery that two keeper samples and TWAP_2m confirm) | ef0ef5f | `r7_m1_same_tx_pump_cannot_clear_a_breach` (six bundles over 5 min, then `start_auction`), `r7_m1_a_held_recovery_still_clears_the_breach` |
| R7-M2 | Medium (InternalReview-7) | Fixed: one base unit sent to the deterministic seller base ATA blocked `list_market` (and `reclaim_market`) with `SellerDirty` forever. Listing accepts it (sales measure by delta, invariant 8); `reclaim_market` burns it with the seller's signature before closing the ATA (`ReclaimMarket` gains a writable `mint`) | ef0ef5f | `r7_m2_seller_dust_blocks_neither_listing_nor_reclaim` |
| R7-L1 | Low (InternalReview-7) | **Accepted as a documented Low** (owner decision via Main, 2026-12-12, after internal review 8; also noted in the D4-N3 row): during a defaulted Diamond loan's week before surrender, seniors can exit at par while the lot trades below the floor. Senior loss needs a shortfall beyond backing, insurance and junior. **Launch condition (O-20):** the Diamond book cap stays ≤ 1 × spendable insurance until a provision or a senior-exit gate lands; choosing between them is for the external audit | — | — |
| R7-L2 | Low (InternalReview-7) | Fixed: after a junior wipe, the last junior's exit left income with no shares that the next depositor (minted 1:1) took. A junior burn that leaves no shares now moves the residual to senior (`Pool::burn_shares`) | ef0ef5f | lib `junior_residual_after_last_exit_goes_to_senior` |
| R8-I1 | Info (InternalReview-8) | Fixed: a non-final Diamond round reset in the 600 s before 7 d left as little as 1 s to open the final round before surrender. The round that straddles 7 d is now the final one (`DiamondLoan::round_is_final`, in `start_diamond_auction` and the bid reset) | d7d03ab | `the_round_straddling_seven_days_is_the_final_round`; lib `the_round_straddling_seven_days_is_final` |
| R8-I2 | Info (InternalReview-8) | Accepted (owner decision via Main, 2026-12-12), in the external audit's oracle scope with R6b-L1: pumped `[pump, crank, dump]` samples can keep TWAP_2m healthy and hold off `start_auction` (and, with two pumped earlier-slot samples, HARD/SOFT-1 sales) at ≈ 15× the R7-M1 cost (≈ 65–80 SOL/h at Qe = 300 SOL). Keepers should alert on a breached loan whose TWAP_2m keeps reading healthy | — | `r7_m1_same_tx_pump_cannot_clear_a_breach` (records the hold-off) |
| R7-I1..I6 | Info (InternalReview-7) | I1 fixed: a final Diamond round that starts late runs its full 600 s (`default_ends_at`), and no Diamond auction starts past the bound (lib `late_final_round_runs_a_full_round`). I2 fixed: the grace fee is accrued at default and settling slices/bids are sized for payoff + grace and pay it from the borrower's surplus, never ahead of debt and π (`default_sale_returns_surplus_sol_and_rest_to_borrower`, fuzzer). I3 accepted (bounded by the fee; needs capital comparable to the pool). I4 confirmed intended (withdraw/extend are oracle-priced increases of exposure, under `PAUSE_BORROW` with opens; repay, top-up and close never pause); stated in the user-facing pause copy. I5 fixed: every inline write-off updates `borrower_stats.bad_debt_lamports`. I6: `scripts/check-release-id.sh` fails while `declare_id!` is the devnet key; RUNBOOK §2 step 1 runs it after P-7 | ef0ef5f | as listed |

**Diamond (SPEC §3.6, 2026-12-01).** Internally reviewed three times: round 4 (`audit/internal-review-4.md`),
the delta round 4b over b822395..3f2be2b and 4c over 3f2be2b..e94d8bc (`audit/internal-review-4b.md`;
all round-4 items and D4-N3 closed, nothing new above Low). Threat model, invariants
D-1..D-12 and review asks: `audit/diamond-design-notes.md`. Layouts freeze at the first deploy;
`test_upgrade.rs` upgrades from the frozen pre-deploy layout (e09c1ae).

## C-1: auction steal of a healthy loan (Critical)

**Exploit.**
1. `[dump → flag_liquidatable → rebuy]` sets `breach_since` from a same-tx spot.
2. 60 s later, `[dump → start_auction → rebuy → bid_auction]` starts an auction on the dumped
   spot, at a dumped start price, and buys the collateral at that price in the same transaction.
3. Variant: on an auction older than 600 s, `[dump → bid]` resets the cusp to the dumped spot.

**Fix.**
- `start_auction` requires the breach to come from an earlier slot. Unless the loan is expired,
  it must be unhealthy on all three of: the spot, the unclamped TWAP_2m (prior slots,
  ≥ 80% coverage), and the slow clamped TWAP30. A flag written on fast prices can no longer
  start an auction, even after an uncontested hold of 2 minutes or more.
- Start and cusp prices are `max(spot exit value, value at TWAP_2m, 50% × value at TWAP30)`
  per token (`auction_price`).
- No bid is accepted in the slot that started the auction (`loan.last_liq_slot`).

**Cost.** A genuine crash that keepers fail to sell into now waits for the clamped TWAP30
before the auction fallback starts (about 1–3 h for a −55% to −70% move). Keeper sales
(SOFT-1/HARD) are not affected.

**Tests.**
- `c1_dumped_flag_cannot_auction_a_healthy_loan`: the exploit as reported.
- `c1_held_dump_cannot_auction_a_healthy_loan`: an uncontested hold of 120 s or more.
- `c1_auction_price_is_anchored_and_no_same_slot_bid`: an expired loan started on a dumped
  spot. The start price stays ≥ 45% of the pre-dump value instead of 30%, and a same-slot bid
  is refused.
- `c1_cusp_reset_is_anchored`.

All four failed against the 02b5145 binary.

## H-1: single raw prior-slot sample as the HARD/SOFT-1 confirmation (High)

**Exploit.** Slot N `[dump → flag → rebuy]` writes `Oracle.last` at the dumped price. Slot N+1
`[dump → liquidate → rebuy]` then confirms HARD on that single sample.

**Fix.**
- `Oracle.last` is no longer a liquidation confirmation; it is kept only for the origination
  staleness check.
- HARD and SOFT-1 confirm on `Oracle::confirm_pair`: the two newest confirmation-ring samples
  from earlier slots. The ring takes only the first observation of a slot, and samples are
  ≥ 2 s apart, so the two come from distinct slots. The newer sample must be ≤ 15 s old, and
  the confirmation price is the higher of the two, so both must show the breach.
- The reported two-bundle sequence now fails with `NotConfirmed`.

**Residual.** An attacker who lands three dump bundles ≥ 2 s apart still produces a
confirmation. Reaching beyond that would need a longer confirmation, which conflicts with the
60 s loss budget (§3.2). What bounds the attack is its economics: the sale-time manipulation
cap (H-2) applies on every path, so it is unprofitable whoever liquidates.

**Keeper flow.** Observe (crank or flag), wait ≥ 2 s, observe again, then liquidate in a later
slot: about 2–3 s more than before.

## H-2: sustained-dump attack, sales anchored to the dumped spot (High)

The full model, break-even, default k, and the conditions for raising k are in
`docs/oracle-attack.md`.

**Fix.**
1. **Manipulation cap at open (02b5145).** Token debt ≤ k·f_a·R_real, and the market's
   collateral spot value ≤ k·f_a·R/LTV0.
   - f_a = min over fee tiers of (protocol + lp × burned LP share), read from the LP mint.
   - k is per market (`set_manip_k`: admin raises up to 2.0, guardian/attestor lower only,
     `ManipKSet` event). The default k = 0.30 sits against a no-arb break-even k* ≈ 0.39.
2. **Sale-time cap on every sale path.** Paths: HARD, SOFT-1, SOFT-2, Expiry, ADL/TP/SL,
   `repay_with_collateral`, and auction fills.
   - Each 120 s window may sell at most k·f_a·R_ref/LTV0 of anchor value, valued at
     p_ref = max(p_mid, clamped TWAP30).
   - Liquidations and bids are clamped to the room left; protection and self-repay need room
     for the whole sale.
   - New borrows are refused while the market's live book exceeds the cap.
3. **Dislocation budget (02b5145)** for TWAP-confirmed sales.

**Tests.**
- `test_oracle_attack.rs`, the no-arb attack model:
  - unprofitable at k = 0.30 for every R ∈ {150 … 20k} SOL and all 25 mainnet tiers;
  - profitable at k = 0.45, which proves the model can fail;
  - break-even k* ∈ (0.35, 0.45) with ≥ 15% margin;
  - covers price drift after open (×1.25 … ×10) and LP withdrawals (to 30% of R) under the
    sale-time cap. The drift case is shown to be profitable without that cap.
- `h2_sale_time_cap_clamps_liquidations_per_window`. Against the pre-fix binary, HARD sold all
  4 SOL of anchor value in one shot; now it sells ≤ 1.2 SOL, the next round in the same
  window fails with `SaleCap`, and selling resumes in the next window. Over-cap markets refuse
  new borrows.
- `h2_manip_k_roles_and_ceiling`.

**Residual.** With an attacker who holds the dump indefinitely and faces no arbitrage at all,
a drifted book is sold one window at a time (see the doc, §7).

## H-3: FIFO queue DoS by pre-funding the next WithdrawRequest PDA (High)

**Exploit.** Send rent to `["wreq", pool, tail_seq]`. `create_pda` required `lamports == 0`,
so every queued `withdraw_senior` failed with `BadAddress` forever.

**Fix.** `create_pda` does what Anchor `init` does: the target must be system-owned and empty.
A pre-funded address is topped up to rent by the payer, then allocated and assigned using
the PDA seeds. `create_pda` has no other callers.

**Test.** `h3_prefunded_withdraw_request_pda_does_not_block_the_queue`: two future request
PDAs are pre-funded, then two queued withdrawals succeed. It failed with `BadAddress` against
0cc03a8.

## M-1: bad debt not written off atomically (Medium)

**Issue.** A sale could leave `collateral == 0, debt > 0` with the loan still open until
someone called `settle_bad_debt`. In between, LPs could exit at the pre-loss share price.

**Fix.** The §6.10 waterfall (`write_off_bad_debt`) runs inside the instruction that emptied
the collateral: `liquidate`, `bid_auction`, and `execute_protection`/`repay_with_collateral`
through `sell_and_settle`. `settle_bad_debt` remains as a permissionless fallback for loans
left in that state before the fix.

**Test.** `bad_debt_waterfall_insurance_then_junior` asserts `BadDebt` status, insurance
drained and junior absorbing, all straight after `liquidate`. It failed against 0899feb.

## M-2: self-sandwiched `repay_with_collateral` creates bad debt (Medium)

**Issue.** `[dump → repay_with_collateral(all) → rebuy]` sold the collateral for less than the
debt, and the shortfall was charged to backing, insurance and the tranches.

**Fix.** The instruction stays oracle-free (§6.2). A self-repay must not raise the loan's
LTV: the guaranteed proceeds per token (`min_out / tokens`) must be ≥ debt / collateral
(`SelfRepayRaisesLtv`). A full self-repay therefore always covers the debt. The H-2 sale
window also applies.

**Test.** `m2_self_repay_cannot_create_bad_debt`: against bc3b195, a dump to 10% plus a full
self-repay succeeded. Now it is refused, and the same repay at a fair price works.

## M-3: deterministic-address griefing of borrowers (Medium)

**Issue.** Two ways to block a borrower:
- Pre-create the borrower's next loan-vault ATA. The non-idempotent create then fails.
- Send lamports to `["blocked", market, borrower]`. The check counted any lamports as a block.

**Fix.**
- The loan vault is created idempotently, then checked to be a token account of (loan PDA,
  mint). Tokens already in it count as that loan's collateral, so invariant 1 holds. The
  relayer is reimbursed for vault rent only when it actually paid it.
- A borrower is blocked only by a program-owned BlockedWallet account with data.

**Test.** `m3_precreated_vault_and_prefunded_block_pda_do_not_block_a_borrower`: open succeeds
with a pre-created, dusted vault and a pre-funded block PDA, and a real attestor block still
blocks. Against 4ac124a it failed with `WalletBlocked`.

## M-4: same-tx spot resets seasoning and crashes the stable price (Medium)

**Issue.** `[dump → crank → rebuy]`:
- a single observation with R < 150 SOL reset `in_gate_since` (a 72 h borrow DoS);
- `P_stable` took the raw `p_mid` straight down.

**Fix.**
- **Stable price.** `P_stable` still rises ≤ 6%/h toward `p_mid`, but follows down only
  through the confirmation-ring TWAP_2m (the clamped TWAP30 when the ring is sparse), never
  through a single sample. This deviates from SPEC §4.3 ("follows down immediately").
  Origination still prices at `min(p_exit, κ·TWAP30, κ·P_stable)` with `p_exit` from the
  live pool, so a lagging stable price never raises a borrow limit above spot.
- **R gate.** Seasoning resets only when R < 150 SOL has held for ≥ 60 s with no healthy
  observation in between (`Oracle.r_low_since`).

**Tests.**
- `m4_one_slot_dump_cannot_reset_seasoning_or_crash_stable_price`: R pushed to ~100 SOL for
  one slot. Against 1b2de05 it reset seasoning.
- `crank_validates_market_accounts`: one low observation no longer resets the gate; one that
  persists past 60 s does.
- The unit test `stable_follows_a_sustained_drop_not_one_sample`.

Golden vectors regenerated, because the oracle sequence's `p_stable` values changed.

## M-5: admin can re-parameterise live loans (Medium)

**Issue.** `raise_market` could lower LT/LT_full or change the tier while loans were open,
making them instantly liquidatable. Admin also controls the keeper set.

**Fix.** While `market.open_loans > 0`, `raise_market` requires the same tier and
LT/LT_full ≥ the current values (`LiveLoanTerms`).

**Residual (accepted, documented).**
- Admin still sets the keepers (§6.2). Admin is a 3-of-5 Squads with a 48 h timelock, so
  borrowers can repay inside that window.
- With the sale-time manipulation cap (H-2) and two-sample confirmations (H-1), a malicious
  keeper set can no longer liquidate healthy loans profitably.
- Attestor/guardian `tighten_market` can still lower LTV0, which changes the soft-band
  target (L-4).

**Tests.**
- `m5_admin_cannot_make_a_healthy_loan_liquidatable` (67527f4) runs the exploit: a loan healthy
  under its own terms (LTV ≈ 33% after a −25% move, LT 50%), an admin `raise_market` to LT 31% /
  LT_full 32%, then the keeper's two-observation HARD flow. Against 1faf142 (pre-fix) it failed
  on the exploit itself: "a loan healthy under its own terms was liquidated after admin lowered
  LT". Now the raise is refused and the liquidation fails `Healthy`.
- `m5_raise_market_cannot_lower_live_liquidation_terms` covers lowering LT, lowering LT_full,
  and an unchanged raise that still passes (its first pre-fix run had failed on its own
  parameter validation; it now fails pre-fix with the raise accepted).

## A-1: `execute_protection` on a v1 oracle reported the wrong error (Low, found by the adversarial tests)

Before `migrate_oracle`, an armed TP/SL rule made `execute_protection` read the oracle ring
through `AccountLoader::load` before the layout check ran, so it failed with Anchor's 3003
instead of `OracleNotMigrated`. Nothing moved. It now checks the length first. The upgrade
test asserts `OracleNotMigrated`.

The adversarial suite (`test_malicious_cpi.rs`) also confirms:
- every account slot of `liquidate` (33), `execute_protection` and `bid_auction` rejects a
  random key, a same-owner lookalike, and a fake-program-owned copy. The one exception,
  another listed pump buyback recipient's WSOL account, is equally valid;
- fake AMM and token programs are refused by address;
- a compromised pump (installed at the real address) cannot pay nothing, drain, or re-enter;
- the runtime rejects A→B→A reentrancy (`ReentrancyNotAllowed`).

## Low and Info: dispositions

| ID | Disposition |
|---|---|
| L-1 `init_backing` squatting | **Fixed** (073d4e9, d4d7f91). Only the coin's creator (`pool.coin_creator`, or the recorded admin of the mint's pump-fees SharingConfig when creator fees go through it) or the protocol admin can open a Backing, and the creator owns it even when the admin opens it. Tests: `backing_lifecycle_routing_and_boost` (squatter refused), `l1_sharing_config_admin_opens_backing`, `l1_admin_opens_backing_owned_by_the_creator`. Pre-fix: the squatter's init succeeded (f4b4017, old layout); the admin became the owner (0c3494e). |
| L-2 Relayer double-paid rent | **Fixed** (446fe4c, 2261998; vault part in 1b2de05). A relayed loan's `rent_payer` is the borrower when the principal reimbursed the relayer's whole rent outlay; if the reimbursement was clamped at `RELAYER_REIMB_MAX` the refund stays with the relayer. Test: `relayer_pays_and_is_reimbursed_from_principal` (close refunds the borrower). Pre-fix: rent_payer was the relayer. |
| L-3 Lowering `lender_share_bps` after a raise | **Fixed** (0ec0042). `set_params` refuses a lower lender share while `acc_a > 0`; raising stays allowed (it only under-credits lenders). Test: `l3_lender_share_cannot_be_lowered_while_loans_accrue`. Pre-fix: the lowering went through. |
| L-4 Attestor tighten changes the liquidation target | **Accepted.** Tighten-only by design (§6.2); documented under M-5. Since N-2 a tighten no longer affects the sale window. |
| L-5 `twap` has no staleness bound | **Fixed** (3d218e6). `twap_conf` returns None unless its newest prior-slot sample is ≤ 15 s old (the round-2 review showed the earlier "mitigated" claim was inaccurate). The clamped TWAP30 used for borrowing stays gated by the 90 s `last_prior` check. Test: `twap_conf_needs_a_fresh_newest_sample`. |
| L-6 `PAUSE_LIQUIDATE` does not cover the auction | **Fixed** (f0ff351). `start_auction` (now takes `config`) and `bid_auction` honour the bounded liquidation pause. Test: `l6_liquidation_pause_covers_the_auction`. Pre-fix: start_auction succeeded while paused. |
| L-7 SOFT-1 cure resets `liq_rounds` | **Accepted.** Each SOFT-1 needs two confirmation samples (H-1) and counts against the forced sale window (H-2). |
| L-8 `reclaim_market` strands Repaid loans | **Fixed** (0979464, 07dcdbb). `market.open_loans` counts unclosed loans (drops at close), so reclaim waits; `close_loan` is permissionless so an abandoned settled loan cannot block it, and a third-party close pays the borrower's canonical ATA (R3-2). Test: `l8_reclaim_waits_for_unclosed_loans_and_anyone_can_close_them`. Pre-fix: the reclaim went through. |
| I-1 Penalty netting | **Accepted** (README gap 13). |
| I-2 Guardian cannot remove a keeper | **Fixed** (c3ad1f4, 8a94a64). `remove_keeper` (guardian or admin; removal only), refused for the last keeper so the guardian cannot freeze liquidations beyond the 6 h `PAUSE_LIQUIDATE`. Test: `i2_guardian_removes_a_keeper`. Pre-fix (0c3494e): the last keeper was removed. |
| I-3 Wind-down flag-only | **Fixed** by the wind-down implementation (b7c7eef), which gates on the flag rather than the pause. |
| I-4 Wiped senior refuses deposits | **Accepted.** Intended: no dilution of old holders. |
| I-5 Insurance donations raise the book cap | **Accepted.** Donations are real first-loss capital. |
| I-6 Loose admin rate bounds | **Fixed** (ad0504a). Base APR ≤ 72%, slope1 ≤ 20%, slope2 ≤ 160%, U_opt ∈ [40%, 90%] (2× SPEC §5.2). Test: `i6_rate_curve_bounds`. |
| I-7 Reentrancy and lookup tables | **No issue.** Confirmed by `test_malicious_cpi.rs`. |

## N-1 / N-2 (InternalReview-2)

**N-1 (High).** A guardian or attestor could set `set_manip_k(0)`. That zeroed the sale window
and froze every sale path (liquidations, auctions, protection, self-repay) until the admin
raised k again, which goes through the 48 h timelock.

- **Fix.** The sale-time window uses `max(k, DEFAULT_MANIP_K_BPS)`. Lowering k now only
  tightens new borrowing.
- **Test.** `n1_lowered_k_cannot_freeze_sales`: the attestor sets k = 0, then a HARD
  liquidation still sells. Against e00befc it failed with `SaleCap`.

**N-2 (Medium).** The sale window and the open-time collateral bound divided by the market's
LTV0. The attestor can lower that value (`tighten_market`), which widened both bounds.

- **Fix.** Both use the tier's LTV0 instead. The tier cannot change while loans are open
  (M-5).
- **Test.** The H-2 window test now creates the drift through LP outstanding, not through
  lowering k.

## Round 2 (InternalReview-2): N-3, N-4, N-5 and the follow-ups F-1..F-5

Pre-fix evidence was taken against be34982 (the round-2 HEAD); for tests that call
`start_auction` the run used that commit's account layout (no `config`).

**F-1 (Medium) sale-window freeze.** A borrower with a minimum loan could add collateral and
self-repay (or take-profit) a whole 120 s sale window, so every HARD/SOFT liquidation in the
window failed with `SaleCap`.
- Fix (89aa302): forced sales (keeper liquidations, auction fills, ADL, SL) are charged to the
  window, ADL/SL to at most 50% of it. Voluntary sales (`repay_with_collateral`, take-profit)
  are not charged and sell at most `size_sale(debt/(1 − 25 bps))`; `repay_with_collateral`
  takes an absolute `min_proceeds`. `add_collateral` applies the manipulation bound at the
  anchor price unless the loan needs the collateral (post-add spot LTV ≥ LTV0). Why voluntary
  sales cannot carry the attack: docs/oracle-attack.md §4.2.
- Tests: `f1_self_repay_cannot_starve_liquidations` (pre-fix: the HARD failed with `SaleCap`),
  `f1_take_profit_sells_only_the_debt` (pre-fix: a 100% TP sold everything),
  `f1_stop_loss_cannot_fill_the_liquidation_share`, `f1_add_collateral_respects_the_manipulation_bound`,
  `f1_self_repay_min_proceeds_blocks_a_sandwich`.
- Residual (documented): a same-tx dump can make a top-up look needed (spot LTV), at the
  dump's cost; the extra collateral is then reachable only by debt-bounded sales and by the
  borrower's own stop-loss, held to half a window. An LP deposit dilutes the locked share and
  drives f_a towards protocol-only (≈ 0.2× the window): sales throttle but never stop.

**F-2 (Low) / N-3 (Medium) venue flags.** `validate_venue` refused every sale when pump set any
`disable_flags` bit, and `start_auction` treated any bit as "venue down" while still requiring
the slow TWAP30.
- Fix (f0ff351): only bit 4 (sell; pump_amm IDL: 0 create pool, 1 deposit, 2 withdraw, 3 buy,
  4 sell) blocks sales and means venue down; then `start_auction` skips the TWAP30 check (no one
  can sell into the pool), still requiring spot + fresh TWAP_2m. Other bits keep C-1 intact.
- Tests: `n3_only_the_sell_flag_stops_sales` (the real pump binary sells under bits 0–3;
  pre-fix `VenueDisabled`), `f2_sell_disabled_auction_skips_only_the_slow_anchor` (pre-fix
  `NotConfirmed`; bit 0 still refuses the held dump).
- Residual: a dump made before pump disabled sells and held across it sets the auction spot;
  needs pump's admin to act at the attacker's moment (docs/oracle-attack.md §7).

**N-4 (Low).** With a sparse ring an expired loan's auction could start at 0.5·TWAP30.
Fix (f0ff351): the TWAP30 floor is 90% without a TWAP_2m, 50% with one. The C-1 price tests
now assert ≥ 85% of the pre-dump spot (pre-fix 49.8%).

**N-5 (Info).** L-5 fixed (above). The tight cap at low R (≈ 0.11 SOL of token debt at
R = 150 SOL) is a product consequence of the default k, accepted. The `size_sale` past-R_real
edge (returns the cap; the strict quote then fails `NotSellable`) is unreachable under the caps,
accepted. `wind_down_claim` honouring `PAUSE_LP_WITHDRAW` is the §6.2 bounded pause (24 h,
admin-renewable via timelock), accepted.

**F-3 (Info).** The post-sale cure check overstated R_real by the sale's parked fees. Fixed
(e0a4f09): the snapshot re-reads the pool account. Test: `after_trade_uses_the_post_sale_parked_fees`.

**F-4 (Low).** Two `[dump → crank → rebuy]` bundles 60 s apart reset seasoning on a quiet
market. Fixed (6e00c7c): the gate reads R at the anchor price p_ref = max(p_mid, TWAP30). Test:
`f4_two_dump_bundles_cannot_reset_seasoning` (pre-fix: seasoning reset). fcf76fe makes R_ref
exact on pools with virtual reserves: the curve is on Qe, so R_ref = R_real + Qe·(√(p_ref/p_mid) − 1)
(R·√(p_ref/p_mid) under-corrected by vqr·(√(p_ref/p_mid) − 1)); the sale window and the
add_collateral bound use the same R_ref.

**Round 3 (InternalReview-3).** R3-1: a market upgraded from b9eb59d can under-count
`open_loans` (it used to drop at Repaid; it now drops at close), which would reopen the M-5 raise
path; the M-5 guard now also holds while `total_debt` or `total_collateral` is non-zero
(7a28f7c). R3-2: a permissionless close could route the collateral to any borrower-owned token
account; a third-party close must pay `ata(borrower, mint)` (07dcdbb). R3-3: the 50% protection
share is confirmed.

**E2E-1 (Low, found by BackendE2E on the fork).** After HARD/SOFT-1 used the 600 s dislocation
window, a SOFT-2/ADL/SL sale with zero gain (TWAP30 ≤ p_mid) was still refused, holding
protective sales back for up to 10 min. Fixed (46f40b9): gated sales are refused only when they
book a gain past the limit.

**F-5 (Low, High if false).** f_a counts burned LP as locked. **Verified true** (b5842bd):
PumpSwap `withdraw` pays lp_in / pool.lp_supply, where pool.lp_supply still counts the burned LP:
- LiteSVM with the mainnet binary and accounts: a holder of all 0.6073% outstanding LP gets
  exactly 0.6073% of each reserve (`test_lp_withdraw.rs`);
- Surfpool fork of the live pool: 0.607285% of base and quote (`scripts/surfpool-lp-withdraw.sh`);
- a real mainnet withdraw on the pool (tx `2Lq1zLT5…`): base_out = ⌊pool_base·lp_in/pool.lp_supply⌋
  exactly, with pool.lp_supply = 4.2e12 against a mint supply of 2.6e10.
