//! Checked integer math. Everything rounds against the user unless noted; a
//! 256-bit slow path keeps `a*b/d` exact when the product overflows u128.
use crate::error::VouchError;
use anchor_lang::prelude::*;

pub const Q64: u128 = 1u128 << 64;

#[inline]
pub fn err_math() -> Error {
    error!(VouchError::MathOverflow)
}

/// Full 128x128 -> 256 bit product as (hi, lo).
fn mul_wide(a: u128, b: u128) -> (u128, u128) {
    let mask = u64::MAX as u128;
    let (a0, a1) = (a & mask, a >> 64);
    let (b0, b1) = (b & mask, b >> 64);
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let p11 = a1 * b1;
    let mid = (p00 >> 64) + (p01 & mask) + (p10 & mask);
    let lo = (p00 & mask) | (mid << 64);
    let hi = p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64);
    (hi, lo)
}

/// (hi:lo) / d with remainder, requiring the quotient to fit in u128.
fn div_wide(hi: u128, lo: u128, d: u128) -> Option<(u128, u128)> {
    if d == 0 || hi >= d {
        return None;
    }
    if hi == 0 {
        return Some((lo / d, lo % d));
    }
    // restoring long division, 128 steps; only reached when a*b > u128::MAX
    let mut rem = hi;
    let mut q: u128 = 0;
    for i in (0..128).rev() {
        let carry = rem >> 127;
        rem = (rem << 1) | ((lo >> i) & 1);
        q <<= 1;
        if carry == 1 || rem >= d {
            rem = rem.wrapping_sub(d);
            q |= 1;
        }
    }
    Some((q, rem))
}

pub fn mul_div_floor(a: u128, b: u128, d: u128) -> Result<u128> {
    if d == 0 {
        return Err(err_math());
    }
    if let Some(p) = a.checked_mul(b) {
        // native 64-bit division when it fits (u128 division is a software routine on SBF)
        if p <= u64::MAX as u128 && d <= u64::MAX as u128 {
            return Ok(((p as u64) / (d as u64)) as u128);
        }
        return Ok(p / d);
    }
    let (hi, lo) = mul_wide(a, b);
    div_wide(hi, lo, d).map(|(q, _)| q).ok_or_else(err_math)
}

pub fn mul_div_ceil(a: u128, b: u128, d: u128) -> Result<u128> {
    if d == 0 {
        return Err(err_math());
    }
    if let Some(p) = a.checked_mul(b) {
        if p <= u64::MAX as u128 && d <= u64::MAX as u128 {
            return Ok((p as u64).div_ceil(d as u64) as u128);
        }
        return Ok(p.div_ceil(d));
    }
    let (hi, lo) = mul_wide(a, b);
    let (q, r) = div_wide(hi, lo, d).ok_or_else(err_math)?;
    if r > 0 {
        q.checked_add(1).ok_or_else(err_math)
    } else {
        Ok(q)
    }
}

/// floor(x * bps / 10_000)
pub fn bps_floor(x: u64, bps: u64) -> Result<u64> {
    to_u64(mul_div_floor(x as u128, bps as u128, 10_000)?)
}

/// ceil(x * bps / 10_000) -- pump's per-fee rounding (09 §5).
pub fn bps_ceil(x: u64, bps: u64) -> Result<u64> {
    to_u64(mul_div_ceil(x as u128, bps as u128, 10_000)?)
}

pub fn to_u64(x: u128) -> Result<u64> {
    u64::try_from(x).map_err(|_| err_math())
}

pub fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or_else(err_math)
}
pub fn sub(a: u64, b: u64) -> Result<u64> {
    a.checked_sub(b).ok_or_else(err_math)
}
pub fn add128(a: u128, b: u128) -> Result<u128> {
    a.checked_add(b).ok_or_else(err_math)
}
pub fn sub128(a: u128, b: u128) -> Result<u128> {
    a.checked_sub(b).ok_or_else(err_math)
}

/// The middle value of three.
pub fn median3(a: u128, b: u128, c: u128) -> u128 {
    a.min(b).max(a.max(b).min(c))
}

/// floor(√x). u64 Newton (native division on SBF) when x fits; otherwise Newton from
/// the over-estimate (⌊√(x/4^k)⌋ + 1)·2^k, which converges in a couple of steps.
pub fn isqrt(x: u128) -> u128 {
    if x < 2 {
        return x;
    }
    if x <= u64::MAX as u128 {
        return isqrt64(x as u64) as u128;
    }
    let k = (128 - x.leading_zeros() - 63).div_ceil(2);
    let mut r = ((isqrt64((x >> (2 * k)) as u64) as u128) + 1) << k;
    loop {
        let next = (r + x / r) >> 1;
        if next >= r {
            return r;
        }
        r = next;
    }
}

fn isqrt64(x: u64) -> u64 {
    if x < 2 {
        return x;
    }
    let mut r = 1u64 << (64 - x.leading_zeros()).div_ceil(2);
    loop {
        let next = (r + x / r) >> 1;
        if next >= r {
            return r;
        }
        r = next;
    }
}

/// LTV in bps = debt / value, saturating at u64::MAX when value is 0.
pub fn ltv_bps(debt: u64, value: u64) -> u64 {
    if value == 0 {
        return if debt == 0 { 0 } else { u64::MAX };
    }
    let v = (debt as u128) * 10_000 / (value as u128);
    u64::try_from(v).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mul_div_wide_matches_exact() {
        let a = u128::MAX / 3;
        let b = 1u128 << 70;
        let d = 1u128 << 72;
        // a * 2^70 / 2^72 = a / 4
        assert_eq!(mul_div_floor(a, b, d).unwrap(), a / 4);
        assert_eq!(mul_div_ceil(a, b, d).unwrap(), a.div_ceil(4));
        assert!(mul_div_floor(u128::MAX, u128::MAX, 1).is_err());
        assert_eq!(mul_div_floor(7, 3, 2).unwrap(), 10);
        assert_eq!(mul_div_ceil(7, 3, 2).unwrap(), 11);
        assert!(mul_div_floor(1, 1, 0).is_err());
    }

    #[test]
    fn wide_division_random_cross_check() {
        // compare against a split computation for products just above u128
        let mut x: u128 = 0x9e37_79b9_7f4a_7c15_f39c_c060_5ced_c834;
        for _ in 0..200 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let a = (x >> 1) | (1 << 100);
            let b = (x & ((1u128 << 40) - 1)) | (1 << 39);
            let d = b; // a*b/b == a
            assert_eq!(mul_div_floor(a, b, d).unwrap(), a);
            assert_eq!(mul_div_ceil(a, b, d).unwrap(), a);
        }
    }

    #[test]
    fn bps_rounding_directions() {
        assert_eq!(bps_ceil(1, 1).unwrap(), 1);
        assert_eq!(bps_floor(1, 1).unwrap(), 0);
        assert_eq!(bps_ceil(3_489_048_041, 20).unwrap(), 6_978_097);
        assert_eq!(ltv_bps(1, 0), u64::MAX);
        assert_eq!(ltv_bps(0, 0), 0);
        assert_eq!(ltv_bps(50, 100), 5_000);
    }
}
