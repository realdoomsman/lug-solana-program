import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { PublicKey } from "@solana/web3.js";
import { pda, VOUCH_PROGRAM_ID } from "../index.js";

// programs/vouch/tests/fixtures/golden-vectors.json is written by the Rust test
// golden_vectors.rs from the program's own seed constants.
const golden = JSON.parse(
  readFileSync(fileURLToPath(new URL("../../../../programs/vouch/tests/fixtures/golden-vectors.json", import.meta.url)), "utf8"),
);

test("every VOUCH PDA matches the Rust seeds", () => {
  const g = golden.pdas;
  const mint = new PublicKey(g.mint);
  const who = new PublicKey(g.wallet);
  const market = pda.market(mint);
  const loanId = BigInt(g.loan_id);
  const want: Record<string, PublicKey> = {
    program_id: VOUCH_PROGRAM_ID,
    config: pda.config(),
    pool: pda.pool(),
    pool_vault: pda.poolVault(),
    insurance: pda.insurance(),
    treasury: pda.treasury(),
    lender_senior: pda.lender(0, who),
    lender_junior: pda.lender(1, who),
    withdraw_request: pda.withdrawRequest(BigInt(g.seq)),
    junior_unstake: pda.juniorUnstake(who),
    market,
    oracle: pda.oracle(market),
    seller: pda.seller(market),
    loan: pda.loan(who, mint, loanId),
    loan_lock: pda.loanLock(market, who),
    borrower: pda.borrower(who),
    blocked: pda.blocked(market, who),
    backing: pda.backing(mint),
    fee_sink: pda.feeSink(mint),
    backing_unstake: pda.backingUnstake(mint, who),
    diamond_book: pda.diamondBook(),
    diamond_market: pda.diamondMarket(market),
    diamond_loan: pda.diamondLoan(who, mint, loanId),
  };
  for (const [k, v] of Object.entries(want)) assert.equal(v.toBase58(), g[k], k);
});
