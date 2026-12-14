#!/usr/bin/env python3
"""Snapshot the mainnet pump accounts VOUCH tests run against (read-only RPC).

Writes programs/vouch/tests/fixtures/mainnet.json: every account as
{pubkey, lamports, owner, executable, data(base64)} plus a `meta` block with
derived addresses. The pump AMM program binary is dumped separately by
scripts/fetch-fixtures.sh (`solana program dump`), because it is ~MBs and
third-party; it is gitignored.

Usage: python3 tests/fixtures/fetch.py [MINT]
Default mint: ANSEM (Token-2022, canonical PumpSwap pool, R ~ 5k SOL on 2026-11-29).
"""
import base64
import hashlib
import json
import os
import struct
import sys
import time
import urllib.request

RPC = os.environ.get("RPC_URL", "https://api.mainnet-beta.solana.com")
PUMP = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"
PUMP_AMM = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"
AMM_GLOBAL = "ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"
AMM_FEE = "5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"
WSOL = "So11111111111111111111111111111111111111112"
SPL_TOKEN = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
ATA = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
DEFAULT_MINT = "9cRCn9rGT8V2imeM2BaKs13yhMEais3ruM3rPvTGpump"

ALPH = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def b58e(b: bytes) -> str:
    n = int.from_bytes(b, "big")
    s = ""
    while n:
        n, r = divmod(n, 58)
        s = ALPH[r] + s
    return "1" * (len(b) - len(b.lstrip(b"\0"))) + s


def b58d(s: str) -> bytes:
    n = 0
    for c in s:
        n = n * 58 + ALPH.index(c)
    b = n.to_bytes(32, "big") if n else b""
    pad = len(s) - len(s.lstrip("1"))
    out = b"\0" * pad + b.lstrip(b"\0")
    return out.rjust(32, b"\0")


# --- ed25519 on-curve test (for PDA derivation) -------------------------------
P = 2**255 - 19
D = (-121665 * pow(121666, P - 2, P)) % P


def on_curve(b: bytes) -> bool:
    y = int.from_bytes(b, "little") & ((1 << 255) - 1)
    if y >= P:
        return False
    x2 = (y * y - 1) * pow(D * y * y + 1, P - 2, P) % P
    if x2 == 0:
        return True
    return pow(x2, (P - 1) // 2, P) == 1


def pda(seeds, program):
    prog = b58d(program)
    for bump in range(255, -1, -1):
        h = hashlib.sha256(b"".join(seeds) + bytes([bump]) + prog + b"ProgramDerivedAddress").digest()
        if not on_curve(h):
            return b58e(h), bump
    raise RuntimeError("no pda")


def ata(owner, mint, token_program):  # noqa: unused helper kept for manual checks
    return pda([b58d(owner), b58d(token_program), b58d(mint)], ATA)[0]


def rpc(method, params):
    for attempt in range(5):
        try:
            req = urllib.request.Request(
                RPC,
                data=json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode(),
                headers={"Content-Type": "application/json", "User-Agent": "vouch-fixtures"},
            )
            return json.loads(urllib.request.urlopen(req, timeout=60).read())["result"]
        except Exception as e:  # rate limits on the public RPC
            time.sleep(2 + attempt * 2)
            err = e
    raise err


def main():
    mint = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_MINT
    out_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "programs", "vouch", "tests", "fixtures")
    os.makedirs(out_dir, exist_ok=True)

    pool_auth = pda([b"pool-authority", b58d(mint)], PUMP)[0]
    pool = pda([b"pool", struct.pack("<H", 0), b58d(pool_auth), b58d(mint), b58d(WSOL)], PUMP_AMM)[0]
    curve = pda([b"bonding-curve", b58d(mint)], PUMP)[0]
    event_auth = pda([b"__event_authority"], PUMP_AMM)[0]

    res = rpc("getMultipleAccounts", [[AMM_GLOBAL, AMM_FEE, pool, mint, curve], {"encoding": "base64"}])
    slot = res["context"]["slot"]
    vals = res["value"]
    if vals[2] is None:
        raise SystemExit(f"no canonical pool for {mint}")
    pd = base64.b64decode(vals[2]["data"][0])
    base_vault = b58e(pd[139:171])
    quote_vault = b58e(pd[171:203])
    lp_mint = b58e(pd[107:139])  # LP mint: its supply vs pool.lp_supply = burned LP (f_a)
    gd = base64.b64decode(vals[0]["data"][0])
    buyback = [b58e(gd[643 + 32 * i: 675 + 32 * i]) for i in range(8)]
    # Look up the live buyback WSOL token accounts (their ATAs on 2026-11-29).
    buyback_atas = []
    for r in buyback[:2]:
        res = rpc("getTokenAccountsByOwner", [r, {"mint": WSOL}, {"encoding": "base64"}])
        buyback_atas += [x["pubkey"] for x in res["value"][:1]]
    mint_owner = vals[3]["owner"]

    keys = [AMM_GLOBAL, AMM_FEE, pool, mint, curve, base_vault, quote_vault, lp_mint] + buyback_atas
    res = rpc("getMultipleAccounts", [keys, {"encoding": "base64"}])
    accounts = []
    for k, v in zip(keys, res["value"]):
        if v is None:
            continue
        accounts.append(
            {
                "pubkey": k,
                "lamports": v["lamports"],
                "owner": v["owner"],
                "executable": v["executable"],
                "data": v["data"][0],
            }
        )
    meta = {
        "slot": slot,
        "fetched_at": int(time.time()),
        "mint": mint,
        "mint_owner": mint_owner,
        "pool": pool,
        "pool_authority": pool_auth,
        "base_vault": base_vault,
        "quote_vault": quote_vault,
        "lp_mint": lp_mint,
        "bonding_curve": curve,
        "amm_event_authority": event_auth,
        "buyback_recipients": buyback,
        "buyback_token_accounts": buyback_atas,
    }
    path = os.path.join(out_dir, "mainnet.json")
    with open(path, "w") as f:
        json.dump({"meta": meta, "accounts": accounts}, f, indent=1)
    print(f"wrote {path}: {len(accounts)} accounts at slot {slot}")


if __name__ == "__main__":
    main()
