# VOUCH program — internal security review 1

| | |
|---|---|
| Target | `C:\tech\lend-lab\program` (`programs/vouch`), commit **b9eb59d** (HEAD at review time; no later commits had landed) |
| Spec | `SPEC.md` §3–§6, §10 |
| Method | Manual read-only review (Sec3/OtterSec style). No code was executed, no payloads were run, no network calls were made. Exploit numbers are analytic (constant-product model with pump fee tiers from `pump.rs` tests) and are marked as such |
| Reviewer | InternalReview (subagent) |
| Date | 2026-11-29 |

## Severity count

| Critical | High | Medium | Low | Info | Total |
|---|---|---|---|---|---|
| 1 | 3 | 5 | 8 | 7 | 24 |

Critical and High findings were sent to `agent://ProgramHardening` as each was confirmed (C-1, H-1, H-2, H-3), along with design notes on the C-1 fix plan and the H-2 k-cap.

## Fix tracking (as reported by ProgramHardening and Main; nothing re-verified, no fix commits seen yet)

| ID | Planned fix | Reviewer note |
|---|---|---|
| C-1 | `start_auction` needs a prior-slot TWAP_2m confirmation. Start and cusp price = max(spot exit, value at TWAP_2m), with TWAP30 as fallback. No bid in the start slot | After an uncontested ≥ 120 s hold, TWAP_2m is depressed too. Include (1−δ)·κ·TWAP30 (clamped) or P_stable in the max. Also subject the auction to the k-cap (H-2) |
| H-1 | Covered by the k-cap economics plus TWAP confirmations | The keeper's two-bundle path (`last` written in slot N, used in N+1) must not count as a confirmation on its own. HARD and SOFT-1 should not rely on a single raw sample |
| H-2 | **Approved:** k-cap enforced at sale time over each 120 s window (k = 0.35). f_a counts the LP fee only when the LP is provably burned or locked. A dislocation budget applies to TWAP-confirmed sales | Matches the recommendation; see "Review of the approved H-2 design" |
| H-3 | `create_pda` handles pre-funded PDAs | Matches |
| M-3 | BlockedWallet check by owner/discriminator; idempotent loan-vault ATA create | Matches. After the idempotent create, also check the vault's owner, mint and amount = 0 |

## Summary of findings

| ID | Sev | Title |
|---|---|---|
| C-1 | Critical | Permissionless atomic theft of collateral via a manipulated Dutch-auction start/reset price |
| H-1 | High | The prior-slot confirmation is one raw sample that anyone can write atomically, so a keeper can liquidate healthy loans with two bundles (Magpie H-02 class) |
| H-2 | High | Sale price and size are anchored to same-instruction spot. A sustained dump is profitable at max caps, and a 2-min TWAP alone does not fix it |
| H-3 | High | Permanent DoS of the senior FIFO withdrawal queue by pre-funding the next `WithdrawRequest` PDA |
| M-1 | Medium | Bad debt is not written off when collateral hits 0, so LPs can exit at the pre-loss share price |
| M-2 | Medium | `repay_with_collateral` self-sandwich turns lender capital into borrower profit (bad debt) |
| M-3 | Medium | Deterministic-address griefing blocks individual borrowers (loan-vault ATA pre-creation, BlockedWallet pre-funding) |
| M-4 | Medium | Same-transaction spot permanently resets seasoning and crashes `P_stable` (borrow DoS per market) |
| M-5 | Medium | Admin `raise_market` retroactively lowers LT/LT_full/tier on live loans, and admin controls the keeper set |
| L-1 | Low | `init_backing` is first-come: anyone can squat a coin's Backing and divert the treasury interest share |
| L-2 | Low | Relayer is reimbursed for rent and also receives the rent refund at close |
| L-3 | Low | Lowering `lender_share_bps` after a raise breaks the accrued-vs-paid split (assets > cash) |
| L-4 | Low | Attestor `tighten_market` changes the liquidation target of existing loans; indefinite holds force expiry liquidations |
| L-5 | Low | `Oracle::twap` has no staleness bound, so confirmations can use an old ring sample |
| L-6 | Low | `PAUSE_LIQUIDATE` does not cover `start_auction`/`bid_auction` |
| L-7 | Low | A SOFT-1 cure resets `liq_rounds`, so repeated one-slot-confirmed slices bypass the TWAP-gated SOFT-2 |
| L-8 | Low | `reclaim_market` strands Repaid loans: `close_loan` needs the closed Market |
| I-1 | Info | §6.10 step 1 (penalty netting) is reported but not applied (README gap 13) |
| I-2 | Info | Guardian cannot remove a keeper (§6.2); only admin `set_roles` can |
| I-3 | Info | Wind-down is flag-only (gap 14); the guardian can clear the `PAUSE_BORROW` it sets |
| I-4 | Info | A fully wiped senior tranche permanently refuses deposits |
| I-5 | Info | Donations to insurance raise the book cap 10× |
| I-6 | Info | Very loose admin rate bounds (base APR up to 500%, slope2 up to 1000%) |
| I-7 | Info | Reentrancy and lookup tables: no issue found |

---

## Critical

### C-1 Permissionless atomic theft of collateral via a manipulated Dutch-auction price

**Location:**
- `instructions/liquidation.rs:129-152`: `flag_liquidatable` sets `breach_since` from the same-tx spot only.
- `:395-412`: `start_auction` checks `ltv_spot ≥ LT` on the same-tx spot, and `price = h.value/collateral` (L410).
- `:466-475`: `bid_auction` resets the price at the cusp from the same-tx spot (L470). A bid needs no oracle and no slot gap.

**Exploit scenario:**
1. Tx1 `[PumpSwap sell X → flag_liquidatable(loan) → PumpSwap buy X]` sets `breach_since` on a *healthy* loan. Cost: round-trip fees.
2. Wait 60 s. Nobody is required to clear a stale breach, and keepers only flag on breaches their own feed sees.
3. Tx2, a single atomic transaction: `[sell Y → start_auction(loan) → buy Y → bid_auction(loan, max)]`. `start_auction` passes because the spot is dumped, and it stores `start_price` = dumped exit value / c. The bid at `elapsed = 0` pays the dumped price for `1.05·D / price` tokens.
4. Variant without Tx1: on any auction older than 600 s, `[sell → bid_auction (cusp reset at dumped spot) → buy]`.

The start price also uses `EV(C_tot)` for a single lot, so it sits below that lot's own exit price even without manipulation.

**Impact** (analytic, R = 150 SOL, L1 cap 2%·R = 3 SOL debt, collateral exit value ≈ 10 SOL at LTV0 30%):

| Dump to exit-value factor φ | Tokens bought | Gross gain | Round-trip fees (f = 0.3%–1.2%) |
|---|---|---|---|
| φ = 0.6 (LTV 50%) | 0.525·c, worth 5.25 SOL, for 3.15 SOL | ≈ +2.1 SOL | 0.2–0.85 SOL |
| φ = 0.315 | all collateral for 1.05·D | ≈ +6.85 SOL | 0.4–1.65 SOL |

- The maximum gross gain is ≈ 2.28·D per loan. Borrowers lose it; lenders are repaid.
- There is no market risk (atomic). The attacker needs token inventory for the dump, which they get back in the same tx.
- The gain scales with R, because caps are R-scaled.

**Recommended fix:**
- `start_auction` requires a confirmation from an earlier slot, the same as or stronger than `liquidate`.
- Anchor the start and cusp prices to the slow oracle: `max(spot exit, κ·TWAP_2m, (1−δ)·κ·TWAP30 or P_stable)`, never a `min`.
- Forbid bids in the slot that started or reset the auction.
- Only count a flag as a breach once a prior-slot observation agrees.
- Subject auction fills to the H-2 per-window k-cap.

**Suggested test:** LiteSVM with the real pump AMM.
1. Open a healthy loan at LTV0.
2. Send `[amm sell, flag, amm buy]`.
3. Warp 61 s.
4. Send one tx `[amm sell, start_auction, amm buy, bid_auction]`.

Assert it is rejected, or that the bid price is ≥ (1−δ)·κ·TWAP30. Also test the 600 s cusp variant and a 3-sample (≥ 120 s) hold before `start_auction`.

---

## High

### H-1 The prior-slot "confirmation" is a single raw sample that anyone can write atomically

**Location:**
- `state/oracle.rs:95`: every `observe` call writes `last` = raw `p_mid`, with no spacing and no clamp.
- `:171`: `last_prior`.
- `io.rs:203`.
- `instructions/liquidation.rs:283` (HARD) and `:288` (SOFT-1): the only confirmation is `ltv_last ≥ LT`.

**Exploit scenario** (keeper or compromised keeper key, one of 8):
1. Slot N bundle `[sell → flag_liquidatable → buy]` writes `last` at the dumped price and sets the breach.
2. Slot N+1 bundle `[sell → liquidate → buy]`. `last_prior` is now the dumped value from slot N, and the spot is dumped again, so HARD passes.
3. `size_sale(1.05·D)` oversells at the dumped spot, `min_out` is 97% of the dumped quote, and the keeper buys back.

Both bundles are atomic, so the only cost is fees. §4.5 says "a keeper cannot dump, liquidate and rebuy inside one slot"; two slots are enough.

**Impact:** healthy loans can be liquidated. Borrower loss is ≈ 1.05·D·(1/φ − 1) plus the 5% penalty (about 1.05·D for a 30%-LTV loan). This breaks the §6.2 promise that keepers can do nothing that isn't health-gated, and it is the Magpie H-02 class (a privileged engine key extracting collateral value).

**Recommended fix:**
- A confirmation must come from data the same actor cannot produce in one bundle. Options:
  - require ≥ 2 ring samples from distinct slots ≥ 60 s apart;
  - or require `last_prior` to sit inside a band around TWAP30, routing to the auction otherwise.
- Execution is also bounded by the H-2 k-cap.

**Suggested test:** slot N `[amm sell 50%, flag, amm buy]`, then slot N+1 keeper `[amm sell, liquidate, amm buy]` against a loan at LTV0. Expect rejection.

### H-2 Sale execution anchored to same-instruction spot: sustained-dump attack

**Location:**
- `instructions/liquidation.rs:284`, `:286`: sizing on spot `h.value`.
- `:299-301`: `min_out` = spot quote × (1 − slip).
- `:619`, `:641-642`: ADL/TP/SL use the same spot sizing and `min_out`.
- `risk.rs` `size_sale`, `p_needed`.

**Scenario:**
1. An external attacker dumps the pool and holds it down.
2. Honest keepers liquidate into the depressed pool. `min_out` and the size come from the depressed quote, so they protect nothing.
3. The attacker buys back the dumped tokens plus the liquidated tokens.

**Model:** constant product, attacker sells until the exit price is φ × fair, and keepers fill.
- Gain: `G ≈ min(1.05·D/φ, V_c)·(1 − φ)`, where V_c is the fair value of the market's collateral. The attacker restores the price by buying back x + s tokens at a total cost of (dump receipts + liquidation proceeds).
- Cost: `C ≈ 2·f·R·(1 − √φ) + H`, where f is the per-side fee the attacker cannot recapture and H is what the attacker loses to anyone trading against the hold.
- While the gain is debt-bound: `G/C = 1.05·(D/(fR))·(1+√φ)/(2φ)`.

**Numbers:**
- A HARD liquidation of 30%-LTV loans needs φ ≈ 0.5, so G = 1.05·D.
- With the L1 max cap D = 2%·R: G = 0.021·R against C = 0.0073·R + H at f = 1.25%, or 0.0018·R + H at f = 0.3%. That is 2.9×–12× before H.
- At R = 150: G ≈ 3.15 SOL against 0.26–1.06 SOL in fees.

**Assessment of a TWAP-only defence:** `program/docs/oracle-attack.md` did not exist at b9eb59d.
1. A TWAP changes only H (exposure time), not fees. On minimum-gate coins, counter-trading during 2 minutes is not assured [INFERENCE].
2. HARD and SOFT-1 still confirm on one prior-slot `last`.
3. A SOFT-1 cure resets `liq_rounds` (L-7).

Verdict: the TWAP switch alone does **not** make the attack unprofitable at max caps.

**Recommended fix:**
- Per-market bound on liquidated volume relative to current depth, enforced at sale time.
- An execution floor against the slow oracle, with an auction fallback.
- Sizing at the confirmation price.
- The same multi-sample confirmation for HARD, SOFT-1 and ADL.
- Never use the unclamped TWAP_2m for origination.

**Suggested test:** Surfpool or LiteSVM at R ≈ 150 SOL with the cap at 2%·R and loans at LTV0.
1. The attacker dumps into the HARD band.
2. The keeper liquidates in the next slot.
3. The attacker buys back.

Assert attacker PnL ≤ 0 from pump `SellEvent`/`BuyEvent` deltas. Repeat with a 120 s hold.

#### Review of the approved H-2 design (k-cap, k = 0.35)

The design caps token debt at ≤ k·f_a·R_real and collateral spot value at ≤ k·f_a·R/LTV0.
- I reproduced ProgramHardening's break-even of k* ≈ 0.385 (analytic, no-arb, LTV0 30%). The worst case is at φ ≈ 0.315, where the gain switches from debt-bound to collateral-bound: `(k/LTV0)·(1+√φ)/2 = 1`.
- k = 0.35 is therefore a margin of only ~9%.

Gaps if the cap is checked only at open (all now addressed by the approved **sale-time, per-120 s window** enforcement):
- After a ×s price rise, V_c/R rises ×√s, because Q ∝ √p. A 1.25× pump already pushes the ratio past 1.
- A price fall before the attack raises D/R by ×1/√φ_pre.
- LP withdrawals cut R without moving the price.

On f_a: an attacker holding LP shares recaptures part of the lp fee, and a creator-attacker recaptures the creator fee. The approved rule (count the LP fee only for provably burned or locked LP) covers the first. f_a must also exclude the creator fee; it does, since it is lp + protocol only.

**Remaining requirements:**
- Apply the window cap to every sale path: HARD, SOFT-1, SOFT-2, Expiry, ADL/SL/TP, `repay_with_collateral`, and auction fills (C-1).
- Use the current `R_real` read in the same instruction, and accumulate within the 120 s window across all loans in the market.
- Excess goes to the oracle-anchored auction.

**Tests:**
- open at the cap, pump 1.3×, attack;
- withdraw 30% of LP, attack;
- several loans in one 120 s window;
- the attacker as creator, with a creator fee;

Assert attacker PnL ≤ 0 in each.

### H-3 Permanent DoS of the senior withdrawal queue

**Location:** `util.rs:46` (`create_pda` requires `target.lamports() == 0`) and `instructions/lender.rs:153` (`WithdrawRequest` at `["wreq", pool, tail_seq]`).

**Exploit:** send 890,880 lamports to the PDA for the current (and future) `tail_seq`. Every queued `withdraw_senior` then fails with `BadAddress`. `tail_seq` never advances, and no instruction can drain a vouch-signed system PDA, so the block lasts until an upgrade.

**Impact:**
- Seniors cannot queue when free liquidity is short.
- The queue stays empty, so new borrows no longer yield to LPs (§5.4) and the FIFO fairness guarantee is lost.
- The cost to the attacker is ≈ 0.00089 SOL.

**Fix:** handle pre-funded addresses the way Anchor `init` does (transfer the shortfall, `allocate`, `assign`), or use `init` with seeds. `create_pda` has no other callers.

**Test:** pre-fund the next `wreq` PDA, then call `withdraw_senior` with insufficient free liquidity. It must queue.

---

## Medium

### M-1 Bad debt is not written off atomically, so LPs can exit at the pre-loss price

**Location:** `instructions/liquidation.rs:260-385` (a HARD sale can leave `collateral = 0, debt > 0` with the loan still open), `:823-827` (`settle_bad_debt` is a separate, permissionless step), `lender.rs:128` (instant senior path), `:316` (junior completion), and `pool.rs:90` (interest keeps accruing on the dead loan).

**Scenario:** a HARD liquidation leaves a shortfall, visible on chain. Before anyone calls `settle_bad_debt`:
- seniors withdraw instantly at the inflated share price;
- juniors with matured cooldowns complete at min(value at request, now), and both values still exclude the loss.

The loss falls on the LPs who remain. Phantom interest keeps accruing in the meantime.

**Impact:** loss shifting between LPs, contrary to §6.10 ("written off immediately").

**Fix:**
- Call the write-off and waterfall inside `liquidate`, `bid_auction` and `repay_with_collateral` whenever collateral reaches 0 with debt > 0.
- Alternatively, block LP exits while any loan has `collateral == 0 && debt > 0`.

**Test:** HARD liquidation with a shortfall, then a senior `withdraw_senior` in the same slot. Expect the post-loss price.

### M-2 `repay_with_collateral` self-sandwich creates bad debt

**Location:** `instructions/liquidation.rs:768-779`.
- `min_out` is the same-tx spot quote minus up to 10%.
- The instruction allows selling all collateral with proceeds below the debt.

**Scenario:**
1. The borrower (several wallets, at the per-wallet cap) dumps the pool.
2. `repay_with_collateral(all)` sells at the dumped price, so proceeds are below D.
3. The borrower buys back.
4. `settle_bad_debt` pays the shortfall from Backing, insurance and the tranches.

The borrower gains `D − proceeds − fees`. Analytic figures at R = 150 with 3 SOL of debt and a dump to φ = 0.1: gain ≈ 2 SOL against ≈ 0.6 SOL (f = 0.3%) or ≈ 2.5 SOL (f = 1.2%) in fees. This is profitable at low fee tiers.

**Fix:** keep it oracle-free (§6.2), but require that the sale never increases LTV: `proceeds·collateral ≥ tokens·debt`. Alternatively, forbid leaving `collateral == 0` with debt > 0. The H-2 window cap also applies.

**Test:** dump, then `repay_with_collateral(all)`. Expect rejection.

### M-3 Deterministic-address griefing of borrowers

**Location:**
- `instructions/loans.rs:254` plus `cpi.rs:105`: the loan vault is created with non-idempotent `associated_token::create` at `ATA(loan(borrower, mint, loans_opened))`, and `loan_id` must equal `loans_opened`.
- `loans.rs:227`: a borrower counts as blocked if the BlockedWallet PDA has any lamports.

**Scenario:**
- The attacker pre-creates the victim's next loan-vault ATA (≈ 0.002 SOL). The victim can't borrow on that mint until they open a loan on another mint.
- The attacker transfers rent to `["blocked", market, victim]`. The victim is blocked. Recovery needs attestor `block_wallet` followed by admin `unblock_wallet` (48 h timelock).

**Fix:** use `create_idempotent` and then verify the ATA's owner, mint and amount (= 0). Check BlockedWallet by `owner == crate::ID` plus the discriminator, not by lamports.

**Test:** pre-create the vault ATA and then open; pre-fund the BlockedWallet PDA and then open. Both must succeed.

### M-4 Same-tx spot resets seasoning and crashes the stable price

**Location:** `io.rs:203-204`, `state/market.rs:128` (`in_gate_since = 0` on a single observation with R < 150), `state/oracle.rs:102` (`P_stable` takes the raw `p_mid` immediately).

**Scenario:** `[sell → crank_prices → buy]`. On a market with R close to 150, a small dump pushes R below 150 and resets seasoning, which blocks borrows for 72 h. Any 50% dump halves `P_stable`, which then needs ≈ 12 h at 6%/h to recover. Borrow limits are cut for all users.

**Impact:** cheap, repeatable borrow DoS per market. The cost is round-trip fees every 72 h.

**Fix:** update the R gate and `P_stable` only from prior-slot values. Require R < 150 on ≥ 2 observations ≥ 60 s apart before resetting.

**Test:** atomic dump + crank + buy, then a crank in the next slot. `in_gate_since` should be unchanged.

### M-5 Admin can retroactively re-parameterise live loans

**Location:** `instructions/markets.rs:281-297` (`raise_market` sets `lt_bps`, `lt_full_bps` and `tier` freely within the tier bounds, only requiring `lt > ltv0`) and `admin.rs:116` (`set_roles` sets keepers).

**Scenario:** admin sets LT = LTV0 + 1 bp, which makes every loan instantly HARD-liquidatable. With keepers set to admin-controlled keys, the H-1/H-2 sandwiches extract borrower value.

**Impact:** an admin path to borrower collateral value. It is mitigated only by the 48 h Squads timelock, and borrowers can repay in that window.

**Fix:** snapshot LT/LT_full/tier per loan at open (or only allow LT to go up for existing loans). Bound how fast LT can fall.

**Test:** `raise_market` that lowers LT, then a flag on an existing loan. Expect the loan's own thresholds to apply.

---

## Low

### L-1 `init_backing` squatting
**Location:** `instructions/backing.rs:32-44`.
**Exploit:** a random wallet calls `init_backing(mint)` first and becomes `Backing.owner`. The real creator's deposits are then non-withdrawable donations. `has_backing = true` also diverts the 5% treasury interest share into Backing for a coin that isn't creator-backed.
**Fix:** require the signer to be `pool.coin_creator`, the sharing-config admin, or admin; or set `has_backing` only when `fee_routed`.
**Test:** a random wallet calls `init_backing`. Expect rejection.

### L-2 Relayer double-collects rent
**Location:** `instructions/loans.rs:314-330`, `:366`.
**Exploit:** none needed. The reimbursement deducted from principal covers the rent, but `rent_payer` is set to the relayer, so the close refund also goes to the relayer. The borrower pays ≈ 0.004 SOL and never gets it back.
**Fix:** set `rent_payer = borrower` when the relayer is reimbursed.
**Test:** relayed open then close. The borrower receives the rent.

### L-3 Share change between accrual and payment
**Location:** `state/pool.rs:90` (accrual books `ls_old`) and `ledger.rs:34` (payment splits with `ls_new`).
**Scenario:** admin raises the share to 90%, interest accrues, admin lowers it to 85%, then the interest is paid. Lenders were credited 90%, but only 85% reaches idle, so assets exceed cash.
**Fix:** realise the protocol cut at accrual time (book it to a pending bucket), or forbid lowering below the share in force while `acc_a > 0`.
**Test:** set_params to 9000, accrue, set_params to 8500, repay. Check `idle ≥ assets − principal`.

### L-4 Attestor and guardian tightening affects existing loans
**Location:** `instructions/markets.rs:216`, `:230`, `liquidation.rs:286`.
**Scenario:**
- Lowering `ltv0` changes the partial-liquidation target of existing loans, so more is sold and more penalty is charged.
- `borrow_hold_until` can be set to `i64::MAX`, which blocks `extend_loan` and pushes loans into expiry liquidation.
**Fix:** use the loan's origination LTV0 (or the tier constant) as the target. Cap holds at now + 15 min per call.
**Test:** tighten ltv0 to 1000, then liquidate. The sale size should match the original target. Setting a hold beyond now + 15 min should be rejected.

### L-5 TWAP staleness
**Location:** `state/oracle.rs:152`, `:164`.
**Scenario:** with no cranks for a while, `twap()` returns `end.p()` of an old sample, which then confirms SOFT-2, ADL or TP/SL.
**Fix:** return `None` if `now − end.ts` exceeds the window plus the spacing.
**Test:** a ring whose newest sample is 10 min old should give `twap2m = None`.

### L-6 Pause scope gap
**Location:** `instructions/liquidation.rs:395` and `:457`.
**Scenario:** during an oracle-fault `PAUSE_LIQUIDATE`, auctions can still start and fill (and C-1 applies).
**Fix:** check `PAUSE_LIQUIDATE` in `start_auction` and `bid_auction`, or document the exemption.
**Test:** set the pause, then call `start_auction`. Expect `Paused`.

### L-7 SOFT-1 cure resets the round counter
**Location:** `state/loan.rs:146`, `instructions/liquidation.rs:341-361`.
**Scenario:** each SOFT-1 that cures resets `liq_rounds = 0`, so the next breach is SOFT-1 again (one prior-slot sample, ≤ 20%). The TWAP gate on later rounds can be bypassed. Feeds H-2.
**Fix:** decay `liq_rounds` over time (e.g. reset only after N minutes healthy).
**Test:** SOFT-1 cure, re-breach in the next slots. The next round should require a TWAP confirmation.

### L-8 Reclaim strands loan accounts
**Location:** `instructions/markets.rs:457`, `loans.rs:540`.
**Scenario:** loans that reached Repaid through liquidation have collateral 0 but are not closed. After `reclaim_market`, `close_loan` fails because the Market is gone, and the loan, lock and vault rent are stuck until the market is relisted.
**Fix:** require no unclosed loans (keep a counter), or let `close_loan` work without the Market.
**Test:** liquidate to Repaid, wait 30 days, reclaim, then `close_loan`. It should succeed, or the reclaim should be refused.

---

## Info

- **I-1:** §6.10 step 1 (penalty netting) is only reported (`from_penalty`, `liquidation.rs:830+`). Known gap 13.
- **I-2:** §6.2 says the guardian can "Remove a keeper". Only admin `set_roles` (`admin.rs:116`) can.
- **I-3:** Wind-down is flag-only (gap 14). The guardian can clear the `PAUSE_BORROW` that wind-down sets (`admin.rs` `set_pause`). Open and extend still check `wind_down`, but `withdraw_collateral` would be re-enabled, which is harmless.
- **I-4:** Senior assets = 0 with shares > 0 makes `shares_for_deposit` refuse forever (`pool.rs:136`). This is intended, but there is no recovery path.
- **I-5:** Anyone can donate to insurance, which raises `book_cap` by 10× the donation (`loans.rs:294`). It is real first-loss money; confirm this is intended.
- **I-6:** `set_params` allows base APR up to 50,000 bps and slope2 up to 100,000 bps. This applies only to new loans, but the bounds are loose compared with §5.2.
- **I-7:** Reentrancy: the only external CPIs are pinned (pump AMM, Token/Token-2022, ATA, System), and the runtime blocks A→B→A. Lookup tables: every account is address-, seed- or owner-checked in program code, so the ALT content is not trusted. No issue.

---

## Magpie Sec3 classes (research/01 §6, research/magpie-src/sec3) — recurrence check

| Sec3 | Status in VOUCH |
|---|---|
| H-01 Token-2022 extensions / requested amount | Not recurring. TLV allowlist at listing plus a fingerprint recheck on each read (`mint_check.rs`). Collateral is measured as a vault delta |
| H-02 Privileged engine extracts collateral | **Partially recurs.** No key can move collateral directly and proceeds go only to PDAs and the borrower, but a keeper can liquidate healthy loans and sandwich them (H-1/H-2), and anyone can via the auction (C-1). Admin plus `raise_market` (M-5) |
| M-01 Extension without health check | Not recurring. `extend_loan` re-underwrites |
| M-02 Repaid loan liquidatable | Not recurring. `require_open` everywhere; `owed()` = 0 for Repaid/Closed/BadDebt |
| M-03 Decimals / units | Not recurring. One `quote_with`, typed base units/lamports |
| M-04 Operator trust | Not recurring for pricing (AMM reserves). Roles are split; see I-2 and M-5 |
| L-01 Same-timestamp TWAP samples | Fixed for the ring (60 s spacing, Uniswap-style cumulative). **The raw `last` sample is the new weak point (H-1)** |
| L-02 Recoveries to LPs | Not recurring. Atomic sale, proceeds to the vault |
| L-03 Upfront fee to LP equity | Not recurring. Origination goes to treasury/insurance |
| L-04 Auto-sell on spot | Mitigated for TP/SL (spot + TWAP_2m + persistence). **Spot-only execution remains for liquidation (H-2)** |
| L-05 Pool binding | Not recurring. Market → pool, vaults and mint are pinned; crank re-derives |
| L-06 / I-04 / I-06 Dust | Not recurring. Fees round up, 0.1 SOL minimum, interest uses ceil |
| L-07 Old shares | Not recurring. Dead shares, junior epoch wipe, wiped-senior refusal |
| L-08 Route semantics | Not recurring. Direct `sell_v2` only, base/quote delta checks |
| I-01 WSOL mint | Not recurring. Address constraint |
| I-02 Admin withdraw | Not recurring. `collect_treasury` touches only the treasury PDA |
| I-03 Event units | Not recurring. Per-asset fields |
| I-05 Unsynced WSOL | Not recurring. Token-amount delta, close into the vault |
| Q-03 Client valuation | Not recurring |
| Q-04 Cumulative arming | Not recurring. Each rule is cleared after it fires |
| ($FATHER oracle manipulation, research §7) | **Recurs in a new form:** C-1, H-1, H-2, M-4 |

## SPEC §6.2 admin and guardian powers: can any key take user funds?

- **Admin:**
  - No direct path to the pool, insurance, backing or collateral. `collect_treasury` touches only the treasury PDA.
  - Indirect paths: `raise_market` retroactive LT (M-5), `set_roles` keepers combined with H-1, and `set_params` penalty ≤ 8% applied to existing loans (within bounds).
- **Guardian:**
  - Can pause BORROW, LP_DEPOSIT and PROTECTION indefinitely; LP_WITHDRAW once for 24 h; LIQUIDATE once for 6 h. The admin re-arms.
  - Cannot pause `repay`, `add_collateral`, `close_loan`, `repay_with_collateral`, `process_withdrawals` or `complete_junior_withdraw`: these have no pause check (verified).
  - `tighten_market` status can only move up.
- **Attestor:** tighten-only. See L-4.
- **Relayer:** fee payer only. See L-2.
- **Keepers:** see H-1.

## Coverage (all 40 instructions reviewed)

| Group | Instruction | File | Result |
|---|---|---|---|
| Admin | initialize | admin.rs | OK: upgrade-authority gated, dead shares |
| | set_roles | admin.rs | M-5, I-2 |
| | set_params | admin.rs | L-3, I-6 |
| | set_pause | admin.rs | OK (repay paths have no flag) |
| | collect_treasury | admin.rs | OK: treasury PDA only |
| | enter_wind_down | admin.rs | I-3 |
| Lenders | deposit_senior / deposit_junior | lender.rs | OK: internal accounting, no donation inflation; I-4 |
| | withdraw_senior | lender.rs | H-3, M-1 |
| | process_withdrawals | lender.rs | OK: seq-ordered PDA check, closes after CPIs |
| | request_junior_withdraw / complete_junior_withdraw / cancel_junior_withdraw | lender.rs | OK (epoch checks); M-1 |
| Markets | list_market | markets.rs | OK: canonical derivation, owner/discriminator/creator, seller ATAs and UVA, TLV |
| | tighten_market | markets.rs | L-4 |
| | raise_market | markets.rs | M-5 |
| | block_wallet / unblock_wallet | markets.rs | M-3 |
| | crank_prices | markets.rs | M-4 (oracle address re-derived, writable checks OK) |
| | reclaim_market | markets.rs | L-8 |
| Loans | open_loan | loans.rs | M-3, L-2 (caps, utilization, junior, queue, vault delta OK) |
| | add_collateral | loans.rs | OK |
| | repay | loans.rs | OK: never paused, no oracle |
| | close_loan | loans.rs | OK; L-8 |
| | withdraw_collateral | loans.rs | OK |
| | extend_loan | loans.rs | OK (re-underwritten); L-4 |
| | set_protection | loans.rs | OK (bounds) |
| Health | flag_liquidatable | liquidation.rs | C-1, H-1 |
| | liquidate | liquidation.rs | H-1, H-2, L-7, M-1 |
| | start_auction | liquidation.rs | C-1, L-6 |
| | bid_auction | liquidation.rs | C-1, L-6 |
| | execute_protection | liquidation.rs | H-2 (ADL/SL spot execution), L-5 |
| | repay_with_collateral | liquidation.rs | M-2 |
| | settle_bad_debt | liquidation.rs | M-1, I-1 (waterfall order backing → insurance → junior → senior verified) |
| Backing | init_backing | backing.rs | L-1 |
| | deposit_backing | backing.rs | OK |
| | request_backing_withdraw / complete_backing_withdraw | backing.rs | OK (required-backing gate, CPI-before-debit order) |
| | refresh_fee_route | backing.rs | OK (owner, discriminator, PDA, creator equality) |
| | sweep_fee_sink | backing.rs | OK |

**Cross-cutting checks reviewed:**
- Modules: `math.rs` (256-bit mul_div), `pump.rs` (owner, discriminator, address, zero padding, fee tiers, quote), `mint_check.rs`, `io.rs` (account groups, buyback recipient membership, event authority), `cpi.rs`, `ledger.rs` (interest-first, capitalisation, distribution conservation), `state/pool.rs` (accrual carry, tranche split, absorb_loss, junior wipe), `state/oracle.rs`, `state/loan.rs`, `state/market.rs` (caps, growth window), `util.rs`.
- Topics:
  - rounding direction: interest ceil, shares floor, fees ceil (pump);
  - the fee-split floor (≥ 85%, enforced in `validate_shares`);
  - duplicate accounts;
  - rent and close flows;
  - Token-2022 extensions.

**Not done:** no tests, fuzzing or simulations were run. The numbers in C-1, H-1, H-2 and M-2 are analytic. The ProgramHardening fix commits were not reviewed; none had landed when this was written.
