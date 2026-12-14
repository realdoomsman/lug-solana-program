//! Collateral mint checks (SPEC §3.4): owner is SPL Token or Token-2022, no mint
//! or freeze authority, and for Token-2022 only allowlisted extensions. The
//! extension set is stored as a bitmask fingerprint at listing and re-checked on
//! every instruction that reads the mint.
use crate::constants::*;
use crate::error::VouchError;
use crate::pump::{rd_u16, rd_u32, rd_u64, rd_u8};
use anchor_lang::prelude::*;

pub const MINT_BASE_LEN: usize = 82;
const ACCOUNT_TYPE_OFF: usize = 165;
const TLV_START: usize = 166;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MintInfo {
    pub supply: u64,
    pub decimals: u8,
    /// bit i set = Token-2022 extension type i present (types < 64)
    pub ext_mask: u64,
    pub has_mint_authority: bool,
    pub has_freeze_authority: bool,
}

/// Parse raw mint data. `is_2022` selects TLV parsing.
pub fn parse_mint(d: &[u8], is_2022: bool) -> Result<MintInfo> {
    require!(d.len() >= MINT_BASE_LEN, VouchError::AccountTooShort);
    require!(rd_u8(d, 45) == 1, VouchError::IneligibleMint); // is_initialized
    let mut info = MintInfo {
        supply: rd_u64(d, 36),
        decimals: rd_u8(d, 44),
        ext_mask: 0,
        has_mint_authority: rd_u32(d, 0) != 0,
        has_freeze_authority: rd_u32(d, 46) != 0,
    };
    if d.len() == MINT_BASE_LEN {
        return Ok(info);
    }
    // SPL Token mints are exactly 82 bytes; anything longer must be Token-2022.
    require!(is_2022, VouchError::IneligibleMint);
    require!(d.len() >= TLV_START, VouchError::AccountTooShort);
    require!(d[MINT_BASE_LEN..ACCOUNT_TYPE_OFF].iter().all(|b| *b == 0), VouchError::IneligibleMint);
    require!(d[ACCOUNT_TYPE_OFF] == 1, VouchError::IneligibleMint); // AccountType::Mint
    let mut off = TLV_START;
    while off + 4 <= d.len() {
        let ty = rd_u16(d, off);
        let len = rd_u16(d, off + 2) as usize;
        if ty == 0 {
            break; // Uninitialized: trailing space
        }
        require!(ty < 64, VouchError::BadExtension);
        info.ext_mask |= 1u64 << ty;
        off = off.checked_add(4 + len).ok_or(VouchError::BadExtension)?;
        require!(off <= d.len(), VouchError::BadExtension);
    }
    Ok(info)
}

pub fn ext_allowed(mask: u64) -> bool {
    let mut allowed = 0u64;
    for t in T22_ALLOWED_EXTS {
        allowed |= 1u64 << t;
    }
    mask & !allowed == 0
}

/// Full eligibility check used at listing.
pub fn check_mint_eligible(mint: &AccountInfo) -> Result<MintInfo> {
    let owner = *mint.owner;
    require!(owner == SPL_TOKEN || owner == TOKEN_2022, VouchError::BadOwner);
    let d = mint.try_borrow_data()?;
    let info = parse_mint(&d, owner == TOKEN_2022)?;
    require!(!info.has_mint_authority && !info.has_freeze_authority, VouchError::AuthorityPresent);
    require!(ext_allowed(info.ext_mask), VouchError::BadExtension);
    Ok(info)
}

/// Per-instruction re-check against the stored fingerprint.
pub fn recheck_mint(mint: &AccountInfo, mint_owner: &Pubkey, fingerprint: u64) -> Result<MintInfo> {
    require_keys_eq!(*mint.owner, *mint_owner, VouchError::BadOwner);
    let d = mint.try_borrow_data()?;
    let info = parse_mint(&d, *mint_owner == TOKEN_2022)?;
    require!(info.ext_mask == fingerprint, VouchError::FingerprintChanged);
    require!(!info.has_mint_authority && !info.has_freeze_authority, VouchError::AuthorityPresent);
    Ok(info)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Build Token-2022 mint bytes with the given (type, len) extensions.
    pub fn t22_mint(exts: &[(u16, usize)], mint_auth: bool) -> Vec<u8> {
        let mut d = vec![0u8; TLV_START];
        if mint_auth {
            d[0] = 1;
        }
        d[36..44].copy_from_slice(&1_000_000_000_000_000u64.to_le_bytes());
        d[44] = 6;
        d[45] = 1;
        d[ACCOUNT_TYPE_OFF] = 1;
        for (ty, len) in exts {
            d.extend_from_slice(&ty.to_le_bytes());
            d.extend_from_slice(&(*len as u16).to_le_bytes());
            d.extend(std::iter::repeat(7u8).take(*len));
        }
        d
    }

    #[test]
    fn metadata_only_passes() {
        let d = t22_mint(&[(18, 64), (19, 120)], false);
        let i = parse_mint(&d, true).unwrap();
        assert!(ext_allowed(i.ext_mask));
        assert_eq!(i.decimals, 6);
        assert_eq!(i.ext_mask, (1 << 18) | (1 << 19));
    }

    #[test]
    fn bad_extensions_rejected() {
        // TransferFeeConfig(1), MintCloseAuthority(3), PermanentDelegate(12),
        // TransferHook(14), Pausable(26)
        for bad in [1u16, 3, 6, 9, 10, 12, 14, 25, 26] {
            let d = t22_mint(&[(18, 64), (bad, 8)], false);
            let i = parse_mint(&d, true).unwrap();
            assert!(!ext_allowed(i.ext_mask), "ext {bad} must be rejected");
        }
    }

    #[test]
    fn malformed_tlv_rejected() {
        let mut d = t22_mint(&[(18, 64)], false);
        // length runs past the end
        d.extend_from_slice(&19u16.to_le_bytes());
        d.extend_from_slice(&500u16.to_le_bytes());
        assert!(parse_mint(&d, true).is_err());
        // SPL Token owner with extension bytes
        let d2 = t22_mint(&[(18, 8)], false);
        assert!(parse_mint(&d2, false).is_err());
    }

    #[test]
    fn authority_flags_read() {
        let d = t22_mint(&[], true);
        assert!(parse_mint(&d, true).unwrap().has_mint_authority);
    }
}
