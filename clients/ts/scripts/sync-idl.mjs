// Copy the IDL and Anchor types produced by `anchor build` (program/idl/) into src/idl.
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const here = dirname(fileURLToPath(import.meta.url));
const idlDir = join(here, "..", "..", "..", "idl");
const out = join(here, "..", "src", "idl");
mkdirSync(out, { recursive: true });
copyFileSync(join(idlDir, "vouch.json"), join(out, "vouch.json"));
copyFileSync(join(idlDir, "vouch.ts"), join(out, "vouch.ts"));
console.log("synced IDL from", idlDir);
