use crate::error::{CoreError, Result};
use crate::rng::SeededRng;
use crate::selection::RandomSource;

pub fn roll_chance(probability: f64, rng: &mut SeededRng) -> Result<bool> {
    if !probability.is_finite() || !(0.0..=1.0).contains(&probability) {
        return Err(CoreError::Validation(format!(
            "chance probability {probability} outside [0, 1]"
        )));
    }
    Ok(rng.next_unit() < probability)
}

pub fn roll_integer_range(min: i64, max: i64, rng: &mut SeededRng) -> Result<i64> {
    if min > max {
        return Err(CoreError::Validation(format!(
            "integer_range min {min} greater than max {max}"
        )));
    }
    let span = (max as i128 - min as i128 + 1) as u128;
    if span == (1u128 << 64) {
        return Ok(rng.next_u64() as i64);
    }
    let draw = (rng.next_unit() * span as f64) as u128;
    Ok((min as i128 + draw.min(span - 1) as i128) as i64)
}

pub fn roll_decimal_range(min: f64, max: f64, rng: &mut SeededRng) -> Result<f64> {
    if !min.is_finite() || !max.is_finite() {
        return Err(CoreError::Validation(
            "decimal_range bounds must be finite".to_string(),
        ));
    }
    if min > max {
        return Err(CoreError::Validation(format!(
            "decimal_range min {min} greater than max {max}"
        )));
    }
    let unit = rng.next_unit();
    let value = min * (1.0 - unit) + max * unit;
    if !value.is_finite() {
        return Err(CoreError::Validation(
            "decimal_range roll is not finite".to_string(),
        ));
    }
    Ok(value.clamp(min, max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_reproduces_all_rolls() {
        let mut a = SeededRng::new(11);
        let mut b = SeededRng::new(11);
        assert_eq!(
            roll_integer_range(10, 20, &mut a).unwrap(),
            roll_integer_range(10, 20, &mut b).unwrap()
        );
        assert_eq!(
            roll_decimal_range(0.0, 1.0, &mut a).unwrap(),
            roll_decimal_range(0.0, 1.0, &mut b).unwrap()
        );
        assert_eq!(
            roll_chance(0.25, &mut a).unwrap(),
            roll_chance(0.25, &mut b).unwrap()
        );
    }

    #[test]
    fn integer_range_mean_matches_inclusive_uniform() {
        let mut rng = SeededRng::new(5);
        let trials = 20_000;
        let total: i64 = (0..trials)
            .map(|_| roll_integer_range(10, 20, &mut rng).unwrap())
            .sum();
        let mean = total as f64 / trials as f64;
        assert!((14.7..=15.3).contains(&mean), "mean {mean}");
    }

    #[test]
    fn chance_rate_matches_probability() {
        let mut rng = SeededRng::new(9);
        let trials = 20_000;
        let hits = (0..trials)
            .filter(|_| roll_chance(0.25, &mut rng).unwrap())
            .count();
        let rate = hits as f64 / trials as f64;
        assert!((0.23..=0.27).contains(&rate), "rate {rate}");
        assert!(!roll_chance(0.0, &mut SeededRng::new(1)).unwrap());
        assert!(roll_chance(1.0, &mut SeededRng::new(1)).unwrap());
    }

    #[test]
    fn decimal_range_stays_in_bounds() {
        let mut rng = SeededRng::new(3);
        for _ in 0..1000 {
            let v = roll_decimal_range(-2.5, 7.5, &mut rng).unwrap();
            assert!((-2.5..7.5).contains(&v), "value {v}");
        }
    }

    #[test]
    fn extreme_bounds_do_not_overflow() {
        let mut rng = SeededRng::new(3);
        let full = roll_integer_range(i64::MIN, i64::MAX, &mut rng).unwrap();
        let _ = full;
        for _ in 0..100 {
            let v = roll_decimal_range(-1e308, 1e308, &mut rng).unwrap();
            assert!(v.is_finite(), "value {v}");
            assert!((-1e308..=1e308).contains(&v));
        }
        let shifted = roll_integer_range(i64::MAX - 2, i64::MAX, &mut rng).unwrap();
        assert!((i64::MAX - 2..=i64::MAX).contains(&shifted));
    }

    #[test]
    fn invalid_inputs_rejected() {
        let mut rng = SeededRng::new(1);
        assert!(roll_chance(-0.1, &mut rng).is_err());
        assert!(roll_chance(1.1, &mut rng).is_err());
        assert!(roll_chance(f64::NAN, &mut rng).is_err());
        assert!(roll_integer_range(20, 10, &mut rng).is_err());
        assert!(roll_decimal_range(1.0, 0.0, &mut rng).is_err());
        assert!(roll_decimal_range(f64::INFINITY, 0.0, &mut rng).is_err());
    }
}
