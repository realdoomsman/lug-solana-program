import { test } from "node:test";
import assert from "node:assert/strict";
import { AnchorProvider } from "@anchor-lang/core";
import { Connection, Keypair, PublicKey } from "@solana/web3.js";
import { getProgram, pda, priceAccounts, pumpPda } from "../index.js";

const kp = Keypair.generate();
const wallet = {
  publicKey: kp.publicKey,
  signTransaction: async <T>(t: T) => t,
  signAllTransactions: async <T>(t: T[]) => t,
};
const provider = new AnchorProvider(new Connection("http://127.0.0.1:8899"), wallet, {});

test("builds an unsigned flag_liquidatable with the px account group", async () => {
  const program = getProgram(provider);
  const mint = new PublicKey("9cRCn9rGT8V2imeM2BaKs13yhMEais3ruM3rPvTGpump");
  const px = priceAccounts({
    mint,
    ammPool: pumpPda.canonicalPool(mint),
    baseVault: new PublicKey("BmCXK8QFCHgjiqGm7peAtBbZpFPJNsp5fYP5rSRazMS8"),
    quoteVault: new PublicKey("DaXhQ3pfN3J5dQnXxVU8YqW9bwA3RUVxXvq2iBjTDVt4"),
  });
  const loan = pda.loan(kp.publicKey, mint, 0);
  const diamond = pda.diamondMarket(pda.market(mint));
  const ix = await program.methods.flagLiquidatable().accountsStrict({ px, loan, diamond }).instruction();
  assert.equal(ix.keys.length, 11); // px group (ends with lp_mint), loan, DiamondMarket PDA
  assert.equal(ix.keys[0].pubkey.toBase58(), pda.market(mint).toBase58());
  assert.equal(ix.keys[9].pubkey.toBase58(), loan.toBase58());
  assert.equal(ix.keys[10].pubkey.toBase58(), diamond.toBase58());
});
