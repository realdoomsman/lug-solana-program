import { test } from "node:test";
import assert from "node:assert/strict";
import { PublicKey } from "@solana/web3.js";
import { IDL, VOUCH_PROGRAM_ID, pumpPda, sellerAccounts, TOKEN_2022 } from "../index.js";

// Values checked against mainnet (research/09 §1 and the test fixtures).
test("canonical PumpSwap pool derivation", () => {
  const ansem = new PublicKey("9cRCn9rGT8V2imeM2BaKs13yhMEais3ruM3rPvTGpump");
  assert.equal(pumpPda.canonicalPool(ansem).toBase58(), "FnzKY6x7entQ1eR3D225dQyT7ybfka4PskBMQhb8L3CC");
  const docs = new PublicKey("7LSsEoJGhLeZzGvDofTdNg7M3JttxQqGWNLo6vWMpump");
  assert.equal(pumpPda.poolAuthority(docs).toBase58(), "9XDYTfQKwW8sHPqnFdUreMmtmffmkHVPGTNV2e3LKxNW");
  assert.equal(pumpPda.ammEventAuthority().toBase58(), "GS4CU59F31iL7aR2Q8zVS8DRrcRnXX1yjQ66TqNVQnaR");
  // the pool's LP mint on mainnet (VOUCH reads its supply for f_a)
  assert.equal(pumpPda.ammLpMint(pumpPda.canonicalPool(ansem)).toBase58(), "CevNeicTXqL1oAjqZ3FNmexftzKD4ozqev5DgX2sAgFq");
});

test("IDL carries every instruction", () => {
  assert.equal(IDL.address, VOUCH_PROGRAM_ID.toBase58());
  // 65 in release bda5988 (46 + 12 Diamond + FreshBudget/migrations/remove_keeper), + set_limits
  assert.equal(IDL.instructions.length, 66);
  // the JSON carries snake_case names; the Anchor type spells them camelCase
  assert.ok((IDL.instructions as { name: string }[]).some((i) => i.name === "set_limits"));
  const s = sellerAccounts(new PublicKey("9cRCn9rGT8V2imeM2BaKs13yhMEais3ruM3rPvTGpump"), TOKEN_2022);
  assert.ok(PublicKey.isOnCurve(s.seller.toBytes()) === false);
});
