# VOUCH (LUG) program — internal review 5 (OR1-H1 delta)

| | |
|---|---|
| Range | `af538b8..fc59576`. The code change is f5c8729 (TP/SL out-of-the-money bounds). fc59576 is the `security.json` metadata change to lug.fun (O-15), per Main |
| Inputs | `ops/security/offchain-review-1.md` H-1, `program/SECURITY-FINDINGS.md` row OR1-H1, `ops/mainnet/audit/VERIFIED-BUILD.md`, the source at HEAD |
| Method | Manual read-only review; no tests or builds run. I couldn't run `git diff`, so I found the change through the OR1-H1 row, the new constant, and every place that writes `Loan.protection` |

## Verdict: **PASS** — no Critical, High or Medium

| Critical | High | Medium | Low | Info |
|---|---|---|---|---|
| 0 | 0 | 0 | 1 | 3 |

## What changed (verified)

- **The rule.** `validate_protection` (`instructions/loans.rs:46-91`) checks every armed take-profit or stop-loss that is new or changed:
  - the TP trigger must be at least 2% above the highest current price: TP ≥ ⌈hi·1.02⌉;
  - the SL trigger must be at least 2% below the lowest: SL ≤ ⌊lo·0.98⌋;
  - `[lo, hi]` is the min and max of the non-zero prices given to `trigger_band`, and `PROTECTION_TRIGGER_MARGIN_BPS` = 200.
- **`open_loan`** (`loans.rs:458-462`): the price band is the live spot, the prior-slot raw price (`origination_check` already requires it to be ≤ 90 s old), and the stable price.
- **`set_protection`** (`loans.rs:797-813`):
  - The band is the prior-slot raw price (required ≤ 90 s old) and the stable price. Same-slot spot is left out on purpose, since a bundle could set it.
  - The Oracle is a new read-only account checked by seeds. An unmigrated Oracle fails with `OracleNotMigrated`.
- **What isn't re-checked:**
  - A rule identical to the one already stored on the loan, compared on every field (armed, trigger, `sell_bps`, `persist_s`).
  - Disarming and ADL-only edits, which never read the band.

## Can the bounds be bypassed?

| Vector | Result |
|---|---|
| Another instruction writing protection | Only two places write `Loan.protection`: `open_loan` (`loans.rs:461`) and `set_protection` (`:813`), and both check it. `execute_protection` only clears a rule after it fires (`liquidation.rs:850-851`). `extend_loan` and the other instructions don't touch it. Diamond has no TP/SL |
| Call order (open with no protection, then set it) | `set_protection` compares against the stored rule, so a new or changed rule is checked |
| Passing an in-the-money rule off as "unchanged" | The comparison covers every field, and a rule can only be stored after passing a check. Nothing is deployed, so there are no pre-fix rules to inherit |
| Crafted oracle state, SL side | An SL above the price needs `lo` high, and `lo` = min(last price, stable price). Pumping the last price in an earlier slot doesn't raise `lo`, because the stable price is in the min. The stable price rises at most 6%/h, so lifting it about 20% means holding a pump for about 3 h against arbitrage. The payoff is only forcing the victim out at market: `min_out` is 97% of the quote and the proceeds go to the borrower. Bounded, and the same as the documented residual |
| Crafted oracle state, TP side | A TP below the price needs `hi` low, and `hi` = max(last, stable, plus spot at open). The stable price follows a drop only through the 2-minute TWAP (M-4), so the attacker has to hold a dump for 2+ minutes. TP sales are voluntary, capped at what repays the debt (F-1), and execute at ≥ 97% of the market quote. The worst case is a forced partial repay at market, not theft |
| Same-slot spot price | Excluded from `set_protection`. At `open_loan` it is one more input to the min/max, which can only narrow the band |
| Stale price | `set_protection` refuses to arm a new rule when the prior-slot price is more than 90 s old (`StaleOracle`). `open_loan` already had this gate |
| Zero or missing prices | `trigger_band` drops zeros, and the stable price is always > 0, so the band is never empty. Absurd q64 values make the math return an error, so it fails closed |
| Units | Triggers and the band are both q64.64 lamports per base unit, the same unit as the `p_mid` that `execute_protection` compares against |

## Liveness

- **No new liquidation DoS.** `liquidate`, `flag_liquidatable`, the auction and `execute_protection` never call `validate_protection` and are unchanged. A failed `set_protection` only affects its own transaction.
- **No bricking of existing loans.** Stored rules are never re-validated. Disarming always works, even with a stale oracle (the regression test covers this). `repay`, `close_loan` and `repay_with_collateral` don't touch the check.

## Findings

### R5-L1 Low — in a strong rally the lagging stable price pushes the closest allowed stop-loss far below spot

- **Location:** `loans.rs` `trigger_band` and its two callers. `lo` = min(last, stable), and the stable price rises at most 6%/h.
- **Scenario:** the price rises 50% within an hour while the stable price has only risen about 6%. The closest SL allowed is then about 0.98 × the stable price, roughly 30% below spot. A borrower can't set a protective SL near the current price until the stable price catches up, which takes hours.
- **Not affected:** take-profits, and stop-losses after a crash (`lo` is then the fresh last price).
- **Impact:** legitimate SL setups are restricted during rallies. It's a product cost, not a security issue.
- **Options:**
  - accept it and show the minimum allowed SL in the UI;
  - or use `lo` = min(last, max(stable, TWAP30)). TWAP30 moves at most ±10% per 60 s, so a pump-crafted SL would still need a hold of 30+ minutes.
- **Test:** rally +50% over 30 min with cranks, then call `set_protection` with an SL at 0.9 × spot. Today it fails with `ProtectionTriggerTooClose`; document that or relax the bound.

### R5-I1 — arming needs a fresh prior-slot observation

On a quiet market with no crank in the last 90 s, arming a new TP or SL fails with `StaleOracle`. Cranking in the same transaction doesn't help, because `last_prior` ignores the current slot. Clients should send `crank_prices`, then submit `set_protection` in a later slot, or rely on keepers cranking markets that have debt. Document this for client builders.

### R5-I2 — residual 2% rule

A crafted rule exactly 2% out of the money still fires after a held 2% move (for an SL, after `persist_s` with 2-minute TWAP confirmation). Accepted. The off-chain fix to offchain-review-1 H-1 (binding sign intents to the wallet) closes the way such a rule gets delivered. SL sales also stay inside the 50% protection share of the sale window and the dislocation budget.

### R5-I3 — verified build and metadata

- `VERIFIED-BUILD.md` records hash `4cda5d4d…` for **f5c8729**. I didn't rebuild, so I haven't checked it.
- The recorded hash still applies to fc59576 only if fc59576 changes nothing under `programs/vouch/src` or the Cargo files. Per you it only touches `security.json`, which the doc says isn't part of the executable hash. Confirm with `git diff --stat f5c8729 fc59576 -- programs Cargo.toml Cargo.lock`.
- `security.json` is still a placeholder (`source_code` has `<OWNER>`, `source_revision` is empty, `auditors` is `[]`), as its `notification` field says. Fill these in at release.

## Regression test

`protection_triggers_must_be_out_of_the_money` (`tests/test_liquidation.rs:438`) covers:
- an SL above, at, and 0.5% below the price, all refused;
- a TP at 1, at the price, and 1% above it, all refused;
- 5% out of the money on both sides, accepted;
- after a 4% move, resubmitting the stored rule unchanged passes, and changing it gets re-checked;
- a stale oracle refuses arming but allows disarming;
- the same bound at `open_loan`: a hidden SL at 2× the price is refused, one 10% below is accepted.

That reproduces the OR1-H1 payload (an SL far above the price, selling 100%). I didn't run it; that it fails with the bound removed is the author's claim.

## Coverage

- `instructions/loans.rs`: `validate_protection`, `trigger_band`, the protection branch of `open_loan`, `SetProtection` and `handle_set_protection`.
- `liquidation.rs`: `execute_protection`'s writes to protection (clear only).
- `state/oracle.rs`: how `last_prior` and `p_stable` behave.
- `constants.rs`: `PROTECTION_TRIGGER_MARGIN_BPS`.
- The regression test above.
- `security.json`, `VERIFIED-BUILD.md`.