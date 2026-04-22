use crate::errors::K2Error;
use anchor_lang::prelude::*;

/// Fixed-point scale: 1e18 represents 1.0
pub const SCALE: u128 = 1_000_000_000_000_000_000u128;

/// Weight scale factor: 1e9 represents 1.0
pub const WEIGHT_SCALE: u64 = 1_000_000_000u64;

/// ln(2) * SCALE
const LN2_SCALED: u128 = 693_147_180_559_945_309u128;

/// e * SCALE (used for exp decomposition)
const E_SCALED: u128 = 2_718_281_828_459_045_235u128;

/// Computes ln(x / SCALE) * SCALE using fixed-point arithmetic.
///
/// Input: x is in SCALE units (x = 1.0 means x = SCALE)
/// Output: result in SCALE units (result = 1.0 means result = SCALE as i128)
///
/// Method: decompose x = 2^k * m, m in [SCALE, 2*SCALE)
/// then ln(x/SCALE) = k*ln(2) + ln(m/SCALE)
/// ln(m/SCALE) approximated via Taylor series of ln(1+t) where t = m/SCALE - 1, t in [0, 1)
pub fn ln_fixed(x: u128) -> Result<i128> {
    require!(x > 0, K2Error::ArithmeticOverflow);

    // Find k such that x / 2^k is in [SCALE, 2*SCALE)
    // i.e., normalize x to [1.0, 2.0) in SCALE units
    let mut val = x;
    let mut k: i32 = 0;

    // If val >= 2*SCALE, right-shift until in [SCALE, 2*SCALE)
    while val >= 2 * SCALE {
        val >>= 1;
        k += 1;
    }
    // If val < SCALE, left-shift until in [SCALE, 2*SCALE)
    while val < SCALE {
        val <<= 1;
        k -= 1;
    }
    // Now val in [SCALE, 2*SCALE), i.e. m/SCALE in [1, 2)
    // t = val/SCALE - 1, t in [0, 1)
    // We work with t_scaled = val - SCALE (in SCALE units, t_scaled/SCALE = t)

    let t_scaled = (val - SCALE) as i128; // t * SCALE, in [0, SCALE)

    // Taylor series: ln(1+t) = t - t^2/2 + t^3/3 - t^4/4 + ... (8 terms)
    // All intermediate values in units of SCALE^n / SCALE^(n-1) = SCALE
    // term_n = t^n / n  (in SCALE units)
    // We compute t^n iteratively, keeping one factor of SCALE at each step

    let scale_i = SCALE as i128;

    // t^1
    let t1 = t_scaled;
    // t^2 / SCALE (to keep units correct)
    let t2 = t_scaled
        .checked_mul(t_scaled)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(scale_i)
        .ok_or(K2Error::ArithmeticOverflow)?;
    // t^3 / SCALE^2
    let t3 = t2
        .checked_mul(t_scaled)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(scale_i)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let t4 = t3
        .checked_mul(t_scaled)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(scale_i)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let t5 = t4
        .checked_mul(t_scaled)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(scale_i)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let t6 = t5
        .checked_mul(t_scaled)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(scale_i)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let t7 = t6
        .checked_mul(t_scaled)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(scale_i)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let t8 = t7
        .checked_mul(t_scaled)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_div(scale_i)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // ln(1+t) ≈ t1 - t2/2 + t3/3 - t4/4 + t5/5 - t6/6 + t7/7 - t8/8
    let ln_m = t1
        .checked_sub(t2 / 2)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_add(t3 / 3)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_sub(t4 / 4)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_add(t5 / 5)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_sub(t6 / 6)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_add(t7 / 7)
        .ok_or(K2Error::ArithmeticOverflow)?
        .checked_sub(t8 / 8)
        .ok_or(K2Error::ArithmeticOverflow)?;

    // Total: ln(x/SCALE) = k * ln(2) + ln(m/SCALE)
    let k_ln2 = (k as i128)
        .checked_mul(LN2_SCALED as i128)
        .ok_or(K2Error::ArithmeticOverflow)?;

    let result = k_ln2
        .checked_add(ln_m)
        .ok_or(K2Error::ArithmeticOverflow)?;

    Ok(result)
}

/// Computes exp(x / SCALE) * SCALE using fixed-point arithmetic.
///
/// Input: x in SCALE units (x = SCALE means x = 1.0)
/// Output: result in SCALE units
///
/// Method: decompose x = k*ln(2)*SCALE + r, where k is integer and r is remainder
/// Then exp(x/SCALE) = 2^k * exp(r/SCALE)
/// exp(r/SCALE) via Taylor series for small r
pub fn exp_fixed(x: i128) -> Result<u128> {
    let scale_i = SCALE as i128;

    // Guard against extreme values to avoid overflow.
    // We store exp(x/SCALE) * SCALE in a u128.
    // u128::MAX ≈ 3.4e38, so exp(x/SCALE) * SCALE < 3.4e38
    // => exp(x/SCALE) < 3.4e20  => x/SCALE < ln(3.4e20) ≈ 47
    // Use 46 as a safe limit: exp(46) ≈ 9.5e19, exp(46)*1e18 ≈ 9.5e37 < u128::MAX
    let max_exp: i128 = 46_i128 * scale_i;
    require!(x <= max_exp, K2Error::ArithmeticOverflow);

    if x <= -max_exp {
        // exp of very negative number ~ 0
        return Ok(0u128);
    }

    // Decompose: x = k * ln2_scaled + r, with r in [0, ln2_scaled)
    // Use floor division (not truncation) so that r >= 0 for all x.
    let ln2_i = LN2_SCALED as i128;
    // Rust's / truncates toward zero. For floor division on i128:
    //   floor(a/b) = a/b if (a%b == 0 or sign(a) == sign(b)), else a/b - 1
    let k_trunc = x.checked_div(ln2_i).ok_or(K2Error::ArithmeticOverflow)?;
    let r_trunc = x
        .checked_sub(
            k_trunc
                .checked_mul(ln2_i)
                .ok_or(K2Error::ArithmeticOverflow)?,
        )
        .ok_or(K2Error::ArithmeticOverflow)?;
    // Adjust to make r >= 0 (floor semantics)
    let (k, r) = if r_trunc < 0 {
        (k_trunc - 1, r_trunc + ln2_i)
    } else {
        (k_trunc, r_trunc)
    };
    // Now r is in [0, ln2_scaled), guaranteed positive

    // Compute exp(r/SCALE) via Taylor: sum_{n=0}^{20} r^n / n!
    // All in SCALE units
    let mut sum: u128 = SCALE; // n=0 term: 1.0
    let mut term: u128 = SCALE; // current term starts at 1.0

    // r is guaranteed >= 0 from the floor decomposition above
    let r_u = r as u128;

    for n in 1u32..=20u32 {
        // term_{n} = term_{n-1} * r / (n * SCALE)
        term = term
            .checked_mul(r_u)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(SCALE)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(n as u128)
            .ok_or(K2Error::ArithmeticOverflow)?;

        if term == 0 {
            break;
        }

        sum = sum
            .checked_add(term)
            .ok_or(K2Error::ArithmeticOverflow)?;
    }

    // Now multiply by 2^k (or divide if k < 0)
    if k >= 0 {
        let k_u = k as u32;
        // checked_shl guards against shift >= 128 (returns None)
        let result = sum
            .checked_shl(k_u)
            .ok_or(K2Error::ArithmeticOverflow)?;
        Ok(result)
    } else {
        let k_u = (-k) as u32;
        if k_u >= 128 {
            return Ok(0u128);
        }
        let result = sum >> k_u;
        Ok(result)
    }
}

/// Computes (base / SCALE)^(exp_num / exp_den) * SCALE
///
/// Uses: pow = exp(exp_num/exp_den * ln(base/SCALE)) * SCALE
/// Optimizes for integer exponents to avoid ln/exp precision loss
pub fn pow_fixed(base: u128, exp_num: u64, exp_den: u64) -> Result<u128> {
    require!(exp_den > 0, K2Error::ArithmeticOverflow);

    if base == SCALE {
        // 1.0 ^ anything = 1.0
        return Ok(SCALE);
    }

    // Optimization: for integer exponents (exp_den == 1), use repeated multiplication
    if exp_den == 1 && exp_num <= 10 {
        let mut result = SCALE;
        for _ in 0..exp_num {
            result = result
                .checked_mul(base)
                .ok_or(K2Error::ArithmeticOverflow)?
                .checked_div(SCALE)
                .ok_or(K2Error::ArithmeticOverflow)?;
        }
        return Ok(result);
    }

    // Optimization: for exponent == 1 (exp_num == exp_den), return base directly
    if exp_num == exp_den {
        return Ok(base);
    }

    let ln_base = ln_fixed(base)?; // ln(base/SCALE) * SCALE

    // exponent = exp_num / exp_den
    // ln_base * exp_num / exp_den (all in SCALE units for the multiplicand)
    let numerator = (ln_base as i128)
        .checked_mul(exp_num as i128)
        .ok_or(K2Error::ArithmeticOverflow)?;
    let scaled_exp = numerator
        .checked_div(exp_den as i128)
        .ok_or(K2Error::ArithmeticOverflow)?;

    exp_fixed(scaled_exp)
}

/// Calculate output amount for exact-input swap using WGMM formula.
///
/// WGMM formula: y_in^w_in * y_out^w_out = (y_in + delta_x)^w_in * (y_out - delta_y)^w_out
/// Solving for delta_y:
///   delta_y = y_out * (1 - (y_in / (y_in + delta_x))^(w_in/w_out))
///
/// Special case w_in == w_out (CPMM):
///   delta_y = y_out * delta_x / (y_in + delta_x)
///
/// All balances in token smallest units (lamports / USDC atoms).
/// Returns: output amount in token smallest units.
pub fn calculate_swap_exact_in(
    y_in: u128,
    y_out: u128,
    w_in: u64,
    w_out: u64,
    delta_x: u64,
) -> Result<u64> {
    require!(y_in > 0, K2Error::InsufficientLiquidity);
    require!(y_out > 0, K2Error::InsufficientLiquidity);
    require!(delta_x > 0, K2Error::ZeroAmount);
    require!(w_in > 0, K2Error::InvalidWeight);
    require!(w_out > 0, K2Error::InvalidWeight);

    let delta_x_u128 = delta_x as u128;

    if w_in == w_out {
        // Standard CPMM: delta_y = y_out * delta_x / (y_in + delta_x)
        let denominator = y_in
            .checked_add(delta_x_u128)
            .ok_or(K2Error::ArithmeticOverflow)?;
        let delta_y = y_out
            .checked_mul(delta_x_u128)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(denominator)
            .ok_or(K2Error::ArithmeticOverflow)?;
        require!(delta_y <= y_out, K2Error::InsufficientLiquidity);
        let result = u64::try_from(delta_y).map_err(|_| K2Error::ArithmeticOverflow)?;
        Ok(result)
    } else {
        // General WGMM:
        // ratio = y_in / (y_in + delta_x)  in SCALE units
        let new_y_in = y_in
            .checked_add(delta_x_u128)
            .ok_or(K2Error::ArithmeticOverflow)?;

        // ratio_scaled = (y_in * SCALE) / new_y_in
        let ratio_scaled = y_in
            .checked_mul(SCALE)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(new_y_in)
            .ok_or(K2Error::ArithmeticOverflow)?;

        // ratio^(w_in/w_out) in SCALE units
        let ratio_pow = pow_fixed(ratio_scaled, w_in, w_out)?;

        // delta_y = y_out * (1 - ratio_pow/SCALE)
        // = y_out * (SCALE - ratio_pow) / SCALE
        require!(ratio_pow <= SCALE, K2Error::ArithmeticOverflow);
        let one_minus_ratio = SCALE
            .checked_sub(ratio_pow)
            .ok_or(K2Error::ArithmeticOverflow)?;

        let delta_y = y_out
            .checked_mul(one_minus_ratio)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(SCALE)
            .ok_or(K2Error::ArithmeticOverflow)?;

        require!(delta_y <= y_out, K2Error::InsufficientLiquidity);
        let result = u64::try_from(delta_y).map_err(|_| K2Error::ArithmeticOverflow)?;
        Ok(result)
    }
}

/// Calculate input amount for exact-output swap using WGMM formula.
///
/// WGMM exact-out formula:
///   delta_x = y_in * ((y_out / (y_out - delta_y))^(w_out/w_in) - 1)
///
/// Special case w_in == w_out (CPMM):
///   delta_x = y_in * delta_y / (y_out - delta_y)
///
/// Returns: required input amount in token smallest units.
pub fn calculate_swap_exact_out(
    y_in: u128,
    y_out: u128,
    w_in: u64,
    w_out: u64,
    delta_y: u64,
) -> Result<u64> {
    require!(y_in > 0, K2Error::InsufficientLiquidity);
    require!(y_out > 0, K2Error::InsufficientLiquidity);
    require!(delta_y > 0, K2Error::ZeroAmount);
    require!(w_in > 0, K2Error::InvalidWeight);
    require!(w_out > 0, K2Error::InvalidWeight);

    let delta_y_u128 = delta_y as u128;
    require!(delta_y_u128 < y_out, K2Error::InsufficientLiquidity);

    if w_in == w_out {
        // CPMM: delta_x = y_in * delta_y / (y_out - delta_y)
        let denominator = y_out
            .checked_sub(delta_y_u128)
            .ok_or(K2Error::ArithmeticOverflow)?;
        let delta_x = y_in
            .checked_mul(delta_y_u128)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(denominator)
            .ok_or(K2Error::ArithmeticOverflow)?;
        let result = u64::try_from(delta_x).map_err(|_| K2Error::ArithmeticOverflow)?;
        Ok(result)
    } else {
        // General WGMM:
        // ratio = y_out / (y_out - delta_y) in SCALE units
        let new_y_out = y_out
            .checked_sub(delta_y_u128)
            .ok_or(K2Error::ArithmeticOverflow)?;

        // ratio_scaled = (y_out * SCALE) / new_y_out
        let ratio_scaled = y_out
            .checked_mul(SCALE)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(new_y_out)
            .ok_or(K2Error::ArithmeticOverflow)?;

        // ratio^(w_out/w_in) in SCALE units
        let ratio_pow = pow_fixed(ratio_scaled, w_out, w_in)?;

        // delta_x = y_in * (ratio_pow/SCALE - 1)
        // = y_in * (ratio_pow - SCALE) / SCALE
        require!(ratio_pow >= SCALE, K2Error::ArithmeticOverflow);
        let ratio_minus_one = ratio_pow
            .checked_sub(SCALE)
            .ok_or(K2Error::ArithmeticOverflow)?;

        let delta_x = y_in
            .checked_mul(ratio_minus_one)
            .ok_or(K2Error::ArithmeticOverflow)?
            .checked_div(SCALE)
            .ok_or(K2Error::ArithmeticOverflow)?;

        let result = u64::try_from(delta_x).map_err(|_| K2Error::ArithmeticOverflow)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE: u128 = 1_000_000_000u128; // 1e9, i.e. 1e-9 relative

    fn rel_err(a: u128, b: u128) -> u128 {
        let diff = if a > b { a - b } else { b - a };
        diff.checked_mul(SCALE).unwrap_or(u128::MAX) / b.max(1)
    }

    #[test]
    fn test_ln_fixed_one() {
        // ln(1.0) = 0
        let result = ln_fixed(SCALE).unwrap();
        assert_eq!(result, 0, "ln(1.0) should be 0");
    }

    #[test]
    fn test_ln_fixed_two() {
        // ln(2.0) ≈ 0.693147...
        let result = ln_fixed(2 * SCALE).unwrap();
        let expected = LN2_SCALED as i128;
        let diff = (result - expected).unsigned_abs();
        // Allow 1e-6 relative error
        assert!(
            diff < SCALE / 1_000_000,
            "ln(2.0) = {}, expected ~{}",
            result,
            expected
        );
    }

    #[test]
    fn test_ln_fixed_e() {
        // ln(e) = 1.0
        let result = ln_fixed(E_SCALED).unwrap();
        let expected = SCALE as i128;
        let diff = (result - expected).unsigned_abs();
        assert!(
            diff < SCALE / 1_000,
            "ln(e) = {}, expected ~{}",
            result,
            expected
        );
    }

    #[test]
    fn test_ln_fixed_half() {
        // ln(0.5) = -ln(2)
        let result = ln_fixed(SCALE / 2).unwrap();
        let expected = -(LN2_SCALED as i128);
        let diff = (result - expected).unsigned_abs();
        assert!(
            diff < SCALE / 1_000_000,
            "ln(0.5) = {}, expected ~{}",
            result,
            expected
        );
    }

    #[test]
    fn test_exp_fixed_zero() {
        // exp(0) = 1
        let result = exp_fixed(0).unwrap();
        assert_eq!(result, SCALE, "exp(0) should be SCALE");
    }

    #[test]
    fn test_exp_fixed_one() {
        // exp(1.0) ≈ 2.71828...
        let result = exp_fixed(SCALE as i128).unwrap();
        let expected = E_SCALED;
        let err = rel_err(result, expected);
        assert!(
            err < TOLERANCE,
            "exp(1) = {}, expected ~{}, rel_err = {}",
            result,
            expected,
            err
        );
    }

    #[test]
    fn test_exp_fixed_neg_one() {
        // exp(-1.0) ≈ 0.36787944...
        let result = exp_fixed(-(SCALE as i128)).unwrap();
        let expected = 367_879_441_171_442_321u128;
        let err = rel_err(result, expected);
        assert!(
            err < TOLERANCE,
            "exp(-1) = {}, expected ~{}, rel_err = {}",
            result,
            expected,
            err
        );
    }

    #[test]
    fn test_exp_ln_roundtrip() {
        // exp(ln(x)) ≈ x for various x
        let values = [SCALE / 2, SCALE, 2 * SCALE, 4 * SCALE];
        for &x in &values {
            let ln_x = ln_fixed(x).unwrap();
            let exp_ln_x = exp_fixed(ln_x).unwrap();
            let err = rel_err(exp_ln_x, x);
            assert!(
                err < TOLERANCE,
                "exp(ln({})) = {}, expected {}, rel_err = {}",
                x,
                exp_ln_x,
                x,
                err
            );
        }
    }

    #[test]
    fn test_pow_fixed_square_root() {
        // (4.0)^(1/2) = 2.0
        let base = 4 * SCALE;
        let result = pow_fixed(base, 1, 2).unwrap();
        let expected = 2 * SCALE;
        let err = rel_err(result, expected);
        assert!(
            err < TOLERANCE,
            "4^0.5 = {}, expected {}, rel_err = {}",
            result,
            expected,
            err
        );
    }

    #[test]
    fn test_pow_fixed_square() {
        // (3.0)^2 = 9.0
        let base = 3 * SCALE;
        let result = pow_fixed(base, 2, 1).unwrap();
        let expected = 9 * SCALE;
        let err = rel_err(result, expected);
        assert!(
            err < TOLERANCE,
            "3^2 = {}, expected {}, rel_err = {}",
            result,
            expected,
            err
        );
    }

    #[test]
    fn test_pow_fixed_one_exponent() {
        // x^1 = x
        let base = 7 * SCALE / 3;
        let result = pow_fixed(base, 1, 1).unwrap();
        let err = rel_err(result, base);
        assert!(
            err < TOLERANCE,
            "x^1 = {}, expected {}, rel_err = {}",
            result,
            base,
            err
        );
    }

    #[test]
    fn test_swap_exact_in_equal_weights() {
        // Standard CPMM: y_in = 1000, y_out = 1000, delta_x = 100
        // Expected: delta_y = 1000 * 100 / (1000 + 100) = 90.909...
        let result = calculate_swap_exact_in(1000, 1000, 1, 1, 100).unwrap();
        assert_eq!(result, 90, "CPMM swap: expected 90 (truncated)");
    }

    #[test]
    fn test_swap_exact_in_zero_delta() {
        let result = calculate_swap_exact_in(1000, 1000, 1, 1, 0);
        assert!(result.is_err(), "Zero delta_x should error");
    }

    #[test]
    fn test_swap_exact_out_equal_weights() {
        // Standard CPMM: y_in = 1000, y_out = 1000, delta_y = 100
        // Expected: delta_x = 1000 * 100 / (1000 - 100) = 111.11...
        let result = calculate_swap_exact_out(1000, 1000, 1, 1, 100).unwrap();
        assert_eq!(result, 111, "CPMM exact-out: expected 111 (truncated)");
    }

    #[test]
    fn test_swap_exact_out_exceeds_liquidity() {
        let result = calculate_swap_exact_out(1000, 1000, 1, 1, 1000);
        assert!(result.is_err(), "delta_y >= y_out should error");
    }

    #[test]
    fn test_swap_exact_in_unequal_weights() {
        // w_in=2, w_out=1 (input heavier weight)
        // y_in = 2000, y_out = 1000, delta_x = 100
        let result = calculate_swap_exact_in(2000, 1000, 2, 1, 100);
        assert!(result.is_ok(), "Unequal weight swap should succeed");
        let out = result.unwrap();
        assert!(out > 0 && out < 1000, "Output should be positive and less than reserve");
    }

    #[test]
    fn test_swap_round_trip_cpmm() {
        // For CPMM: swap in delta_x, get out, then compute required input for same out
        // Due to double integer truncation, back may be slightly less than delta_x
        // The difference should be minimal (within a small tolerance)
        let y_in: u128 = 1_000_000;
        let y_out: u128 = 1_000_000;
        let delta_x: u64 = 10_000;
        let out = calculate_swap_exact_in(y_in, y_out, 1, 1, delta_x).unwrap();
        let back = calculate_swap_exact_out(y_in, y_out, 1, 1, out).unwrap();

        // Allow small difference due to double truncation: |back - delta_x| / delta_x should be small
        let diff = if back > delta_x {
            back - delta_x
        } else {
            delta_x - back
        };
        let rel_diff = (diff as f64) / (delta_x as f64);

        assert!(
            rel_diff < 0.01, // 1% tolerance
            "Round-trip error too large: delta_x={}, out={}, back={}, rel_diff={:.4}%",
            delta_x, out, back, rel_diff * 100.0
        );
    }
}
