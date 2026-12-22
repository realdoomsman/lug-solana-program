import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import anchor, { AnchorProvider } from "@anchor-lang/core";
import { Connection, Keypair, PublicKey, SystemProgram } from "@solana/web3.js";
import { ATA_PROGRAM, ata, diamondAuctionPrice, diamondFee, diamondFloorQ64, diamondGraceFee, diamondPayoff, diamondRepayQuote, getProgram, pda, priceAccounts, pumpPda, saleAccounts } from "../index.js";

// BN is not a detectable named export of the CommonJS bundle
const { BN } = anchor;

const golden = JSON.parse(
  readFileSync(fileURLToPath(new URL("../../../../programs/vouch/tests/fixtures/golden-vectors.json", import.meta.url)), "utf8"),
);

test("Diamond fee, grace fee and payoff match the program (golden vectors)", () => {
  assert.ok(golden.diamond.length >= 40);
  for (const v of golden.diamond) {
    assert.equal(diamondFee(BigInt(v.principal), v.fee_bps_7d, BigInt(v.fee_min), v.days).toString(), v.fee);
    assert.equal(diamondPayoff(BigInt(v.debt), Number(v.pi_bps)).toString(), v.payoff);
    assert.equal(diamondGraceFee(BigInt(v.principal), v.fee_bps_7d, v.grace_dt).toString(), v.grace_fee);
    assert.equal(diamondFloorQ64(BigInt(v.payoff), BigInt(v.floor_collateral)).toString(), v.floor_q64);
    assert.equal(diamondAuctionPrice(BigInt(v.auction_start_q64), v.auction_elapsed, BigInt(v.auction_floor_q64)).toString(), v.auction_price_q64);
  }
  // the quote shows the grace fee (capped at 24 h of grace) on top of the debt
  const loan = { principal: 10n ** 10n, feeBps7d: 50, penaltyBps: 500, termEnd: 1_000, graceTs: 0, graceFeeDue: 0n, inDefault: false };
  assert.deepEqual(diamondRepayQuote(loan, 500), { graceFee: 0n, debt: 10n ** 10n, total: 10n ** 10n });
  const full = diamondGraceFee(10n ** 10n, 50, 86_400);
  assert.equal(diamondRepayQuote(loan, 1_000 + 10 * 86_400).graceFee, full);
  assert.equal(diamondRepayQuote({ ...loan, inDefault: true }, 1_000 + 10 * 86_400).total, full + 10_500_000_000n);
});

const kp = Keypair.generate();
const wallet = {
  publicKey: kp.publicKey,
  signTransaction: async <T>(t: T) => t,
  signAllTransactions: async <T>(t: T[]) => t,
};
const provider = new AnchorProvider(new Connection("http://127.0.0.1:8899"), wallet, {});
const mint = new PublicKey("9cRCn9rGT8V2imeM2BaKs13yhMEais3ruM3rPvTGpump");
const m = {
  mint,
  mintOwner: new PublicKey("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"),
  ammPool: pumpPda.canonicalPool(mint),
  baseVault: new PublicKey("BmCXK8QFCHgjiqGm7peAtBbZpFPJNsp5fYP5rSRazMS8"),
  quoteVault: new PublicKey("DaXhQ3pfN3J5dQnXxVU8YqW9bwA3RUVxXvq2iBjTDVt4"),
};

test("builds unsigned open_diamond and sell_diamond_slice", async () => {
  const program = getProgram(provider);
  const market = pda.market(mint);
  const loan = pda.diamondLoan(kp.publicKey, mint, 0);
  const open = await program.methods
    .openDiamond({ loanId: new BN(0), amountIn: new BN(1_000_000), principal: new BN(100_000_000), termDays: 7, maxFee: new BN(1_000_000) })
    .accountsStrict({
      borrower: kp.publicKey,
      config: pda.config(),
      pool: pda.pool(),
      poolVault: pda.poolVault(),
      insurance: pda.insurance(),
      treasury: pda.treasury(),
      px: priceAccounts(m),
      borrowerToken: ata(kp.publicKey, mint, m.mintOwner),
      book: pda.diamondBook(),
      diamond: pda.diamondMarket(market),
      loan,
      loanVault: ata(loan, mint, m.mintOwner),
      loanLock: pda.loanLock(market, kp.publicKey),
      borrowerStats: pda.borrower(kp.publicKey),
      blocked: pda.blocked(market, kp.publicKey),
      backing: pda.backing(mint),
      tokenProgram: m.mintOwner,
      associatedTokenProgram: ATA_PROGRAM,
      systemProgram: SystemProgram.programId,
      limits: pda.limits(),
    })
    .instruction();
  assert.equal(open.keys.length, 28);
  assert.ok(open.keys[27].pubkey.equals(pda.limits()), "limits is the last account");
  const buyback = Keypair.generate().publicKey;
  const slice = await program.methods
    .sellDiamondSlice(new BN(0))
    .accountsStrict({
      keeper: kp.publicKey,
      config: pda.config(),
      pool: pda.pool(),
      poolVault: pda.poolVault(),
      insurance: pda.insurance(),
      backing: pda.backing(mint),
      sale: saleAccounts(m, buyback),
      diamond: pda.diamondMarket(market),
      book: pda.diamondBook(),
      loan,
      loanVault: ata(loan, mint, m.mintOwner),
      borrower: kp.publicKey,
      borrowerToken: ata(kp.publicKey, mint, m.mintOwner),
      treasury: pda.treasury(),
      borrowerStats: pda.borrower(kp.publicKey),
    })
    .instruction();
  assert.equal(slice.keys.length, 35);
});
