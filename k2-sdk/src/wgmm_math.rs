//! Fixed-point WGMM swap math — mirrors `programs/k2-core/src/math.rs` for off-chain quotes.

/// Fixed-point scale: 1e18 represents 1.0
pub const SCALE: u128 = 1_000_000_000_000_000_000u128;

const LN2_SCALED: u128 = 693_147_180_559_945_309u128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WgmmMathError {
    InsufficientLiquidity,
    ZeroAmount,
    InvalidWeight,
    Overflow,
}

pub type WgmmResult<T> = Result<T, WgmmMathError>;

fn ln_fixed(x: u128) -> WgmmResult<i128> {
    if x == 0 {
        return Err(WgmmMathError::Overflow);
    }

    let mut val = x;
    let mut k: i32 = 0;

    while val >= 2 * SCALE {
        val >>= 1;
        k += 1;
    }
    while val < SCALE {
        val <<= 1;
        k -= 1;
    }

    let t_scaled = (val - SCALE) as i128;
    let scale_i = SCALE as i128;

    let t1 = t_scaled;
    let t2 = t_scaled
        .checked_mul(t_scaled)
        .ok_or(WgmmMathError::Overflow)?
        .checked_div(scale_i)
        .ok_or(WgmmMathError::Overflow)?;
    let t3 = t2
        .checked_mul(t_scaled)
        .ok_or(WgmmMathError::Overflow)?
        .checked_div(scale_i)
        .ok_or(WgmmMathError::Overflow)?;
    let t4 = t3
        .checked_mul(t_scaled)
        .ok_or(WgmmMathError::Overflow)?
        .checked_div(scale_i)
        .ok_or(WgmmMathError::Overflow)?;
    let t5 = t4
        .checked_mul(t_scaled)
        .ok_or(WgmmMathError::Overflow)?
        .checked_div(scale_i)
        .ok_or(WgmmMathError::Overflow)?;
    let t6 = t5
        .checked_mul(t_scaled)
        .ok_or(WgmmMathError::Overflow)?
        .checked_div(scale_i)
        .ok_or(WgmmMathError::Overflow)?;
    let t7 = t6
        .checked_mul(t_scaled)
        .ok_or(WgmmMathError::Overflow)?
        .checked_div(scale_i)
        .ok_or(WgmmMathError::Overflow)?;
    let t8 = t7
        .checked_mul(t_scaled)
        .ok_or(WgmmMathError::Overflow)?
        .checked_div(scale_i)
        .ok_or(WgmmMathError::Overflow)?;

    let ln_m = t1
        .checked_sub(t2 / 2)
        .ok_or(WgmmMathError::Overflow)?
        .checked_add(t3 / 3)
        .ok_or(WgmmMathError::Overflow)?
        .checked_sub(t4 / 4)
        .ok_or(WgmmMathError::Overflow)?
        .checked_add(t5 / 5)
        .ok_or(WgmmMathError::Overflow)?
        .checked_sub(t6 / 6)
        .ok_or(WgmmMathError::Overflow)?
        .checked_add(t7 / 7)
        .ok_or(WgmmMathError::Overflow)?
        .checked_sub(t8 / 8)
        .ok_or(WgmmMathError::Overflow)?;

    let k_ln2 = (k as i128)
        .checked_mul(LN2_SCALED as i128)
        .ok_or(WgmmMathError::Overflow)?;

    k_ln2
        .checked_add(ln_m)
        .ok_or(WgmmMathError::Overflow)
}

fn exp_fixed(x: i128) -> WgmmResult<u128> {
    let scale_i = SCALE as i128;
    let max_exp: i128 = 46_i128 * scale_i;
    if x > max_exp {
        return Err(WgmmMathError::Overflow);
    }

    if x <= -max_exp {
        return Ok(0u128);
    }

    let ln2_i = LN2_SCALED as i128;
    let k_trunc = x.checked_div(ln2_i).ok_or(WgmmMathError::Overflow)?;
    let r_trunc = x
        .checked_sub(
            k_trunc
                .checked_mul(ln2_i)
                .ok_or(WgmmMathError::Overflow)?,
        )
        .ok_or(WgmmMathError::Overflow)?;
    let (k, r) = if r_trunc < 0 {
        (k_trunc - 1, r_trunc + ln2_i)
    } else {
        (k_trunc, r_trunc)
    };

    let mut sum: u128 = SCALE;
    let mut term: u128 = SCALE;
    let r_u = r as u128;

    for n in 1u32..=20u32 {
        term = term
            .checked_mul(r_u)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(SCALE)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(n as u128)
            .ok_or(WgmmMathError::Overflow)?;
        if term == 0 {
            break;
        }
        sum = sum.checked_add(term).ok_or(WgmmMathError::Overflow)?;
    }

    if k >= 0 {
        sum
            .checked_shl(k as u32)
            .ok_or(WgmmMathError::Overflow)
    } else {
        let k_u = (-k) as u32;
        if k_u >= 128 {
            Ok(0u128)
        } else {
            Ok(sum >> k_u)
        }
    }
}

fn pow_fixed(base: u128, exp_num: u64, exp_den: u64) -> WgmmResult<u128> {
    if exp_den == 0 {
        return Err(WgmmMathError::Overflow);
    }
    if base == SCALE {
        return Ok(SCALE);
    }

    let ln_base = ln_fixed(base)?;
    let numerator = (ln_base as i128)
        .checked_mul(exp_num as i128)
        .ok_or(WgmmMathError::Overflow)?;
    let scaled_exp = numerator
        .checked_div(exp_den as i128)
        .ok_or(WgmmMathError::Overflow)?;

    exp_fixed(scaled_exp)
}

/// Same semantics as `k2_core::math::calculate_swap_exact_in`.
pub fn calculate_swap_exact_in(
    y_in: u128,
    y_out: u128,
    w_in: u64,
    w_out: u64,
    delta_x: u64,
) -> WgmmResult<u64> {
    if y_in == 0 || y_out == 0 {
        return Err(WgmmMathError::InsufficientLiquidity);
    }
    if delta_x == 0 {
        return Err(WgmmMathError::ZeroAmount);
    }
    if w_in == 0 || w_out == 0 {
        return Err(WgmmMathError::InvalidWeight);
    }

    let delta_x_u128 = delta_x as u128;

    if w_in == w_out {
        let denominator = y_in
            .checked_add(delta_x_u128)
            .ok_or(WgmmMathError::Overflow)?;
        let delta_y = y_out
            .checked_mul(delta_x_u128)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(denominator)
            .ok_or(WgmmMathError::Overflow)?;
        if delta_y > y_out {
            return Err(WgmmMathError::InsufficientLiquidity);
        }
        u64::try_from(delta_y).map_err(|_| WgmmMathError::Overflow)
    } else {
        let new_y_in = y_in
            .checked_add(delta_x_u128)
            .ok_or(WgmmMathError::Overflow)?;
        let ratio_scaled = y_in
            .checked_mul(SCALE)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(new_y_in)
            .ok_or(WgmmMathError::Overflow)?;
        let ratio_pow = pow_fixed(ratio_scaled, w_in, w_out)?;
        if ratio_pow > SCALE {
            return Err(WgmmMathError::Overflow);
        }
        let one_minus_ratio = SCALE
            .checked_sub(ratio_pow)
            .ok_or(WgmmMathError::Overflow)?;
        let delta_y = y_out
            .checked_mul(one_minus_ratio)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(SCALE)
            .ok_or(WgmmMathError::Overflow)?;
        if delta_y > y_out {
            return Err(WgmmMathError::InsufficientLiquidity);
        }
        u64::try_from(delta_y).map_err(|_| WgmmMathError::Overflow)
    }
}

/// Same semantics as `k2_core::math::calculate_swap_exact_out`.
pub fn calculate_swap_exact_out(
    y_in: u128,
    y_out: u128,
    w_in: u64,
    w_out: u64,
    delta_y: u64,
) -> WgmmResult<u64> {
    if y_in == 0 || y_out == 0 {
        return Err(WgmmMathError::InsufficientLiquidity);
    }
    if delta_y == 0 {
        return Err(WgmmMathError::ZeroAmount);
    }
    if w_in == 0 || w_out == 0 {
        return Err(WgmmMathError::InvalidWeight);
    }

    let delta_y_u128 = delta_y as u128;
    if delta_y_u128 >= y_out {
        return Err(WgmmMathError::InsufficientLiquidity);
    }

    if w_in == w_out {
        let denominator = y_out
            .checked_sub(delta_y_u128)
            .ok_or(WgmmMathError::Overflow)?;
        let delta_x = y_in
            .checked_mul(delta_y_u128)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(denominator)
            .ok_or(WgmmMathError::Overflow)?;
        u64::try_from(delta_x).map_err(|_| WgmmMathError::Overflow)
    } else {
        let new_y_out = y_out
            .checked_sub(delta_y_u128)
            .ok_or(WgmmMathError::Overflow)?;
        let ratio_scaled = y_out
            .checked_mul(SCALE)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(new_y_out)
            .ok_or(WgmmMathError::Overflow)?;
        let ratio_pow = pow_fixed(ratio_scaled, w_out, w_in)?;
        if ratio_pow < SCALE {
            return Err(WgmmMathError::Overflow);
        }
        let ratio_minus_one = ratio_pow
            .checked_sub(SCALE)
            .ok_or(WgmmMathError::Overflow)?;
        let delta_x = y_in
            .checked_mul(ratio_minus_one)
            .ok_or(WgmmMathError::Overflow)?
            .checked_div(SCALE)
            .ok_or(WgmmMathError::Overflow)?;
        u64::try_from(delta_x).map_err(|_| WgmmMathError::Overflow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpmm_matches_on_chain_truncation() {
        // Same numbers as k2-core math unit test: y_in=y_out=1000, delta_x=100 -> 90
        let out = calculate_swap_exact_in(1000, 1000, 1, 1, 100).unwrap();
        assert_eq!(out, 90);
    }
}
