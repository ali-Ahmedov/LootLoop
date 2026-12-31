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

pub fn roll_normal(mean: f64, stddev: f64, rng: &mut SeededRng) -> Result<f64> {
    if !mean.is_finite() || !stddev.is_finite() || stddev < 0.0 {
        return Err(CoreError::Validation(
            "normal mean must be finite and stddev finite and >= 0".to_string(),
        ));
    }
    if stddev == 0.0 {
        return Ok(mean);
    }
    let u1 = 1.0 - rng.next_unit();
    let u2 = rng.next_unit();
    let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
    let value = mean + stddev * z;
    if !value.is_finite() {
        return Err(CoreError::Validation(
            "normal roll is not finite".to_string(),
        ));
    }
    Ok(value)
}

pub fn roll_poisson(lambda: f64, rng: &mut SeededRng) -> Result<i64> {
    if !lambda.is_finite() || lambda < 0.0 {
        return Err(CoreError::Validation(
            "poisson lambda must be finite and >= 0".to_string(),
        ));
    }
    if lambda == 0.0 {
        return Ok(0);
    }
    let mut t = 0.0f64;
    let mut count: i64 = 0;
    loop {
        t += -(1.0 - rng.next_unit()).ln() / lambda;
        if t > 1.0 {
            return Ok(count);
        }
        count += 1;
        if count > 10_000_000 {
            return Err(CoreError::Validation(
                "poisson roll exceeded iteration cap".to_string(),
            ));
        }
    }
}

pub fn roll_geometric(probability: f64, rng: &mut SeededRng) -> Result<i64> {
    if !probability.is_finite() || probability <= 0.0 || probability > 1.0 {
        return Err(CoreError::Validation(
            "geometric probability must be finite and in (0, 1]".to_string(),
        ));
    }
    let mut failures: i64 = 0;
    loop {
        if rng.next_unit() < probability {
            return Ok(failures);
        }
        failures += 1;
        if failures > 10_000_000 {
            return Err(CoreError::Validation(
                "geometric roll exceeded iteration cap".to_string(),
            ));
        }
    }
}

pub fn roll_binomial(trials: u32, probability: f64, rng: &mut SeededRng) -> Result<i64> {
    if !probability.is_finite() || !(0.0..=1.0).contains(&probability) {
        return Err(CoreError::Validation(
            "binomial probability must be finite and in [0, 1]".to_string(),
        ));
    }
    let mut successes: i64 = 0;
    for _ in 0..trials {
        if rng.next_unit() < probability {
            successes += 1;
        }
    }
    Ok(successes)
}

pub fn roll_exponential(rate: f64, rng: &mut SeededRng) -> Result<f64> {
    if !rate.is_finite() || rate <= 0.0 {
        return Err(CoreError::Validation(
            "exponential rate must be finite and > 0".to_string(),
        ));
    }
    let value = -(1.0 - rng.next_unit()).ln() / rate;
    if !value.is_finite() {
        return Err(CoreError::Validation(
            "exponential roll is not finite".to_string(),
        ));
    }
    Ok(value)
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
    fn normal_mean_and_stddev_match() {
        let mut rng = SeededRng::new(4);
        let trials = 20_000;
        let values: Vec<f64> = (0..trials)
            .map(|_| roll_normal(10.0, 2.0, &mut rng).unwrap())
            .collect();
        let mean = values.iter().sum::<f64>() / trials as f64;
        let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / trials as f64;
        assert!((9.9..=10.1).contains(&mean), "mean {mean}");
        assert!((3.6..=4.4).contains(&var), "var {var}");
        assert_eq!(roll_normal(3.0, 0.0, &mut rng).unwrap(), 3.0);
        assert!(roll_normal(0.0, -1.0, &mut rng).is_err());
    }

    #[test]
    fn poisson_mean_matches_lambda() {
        let mut rng = SeededRng::new(6);
        let trials = 20_000;
        let total: i64 = (0..trials)
            .map(|_| roll_poisson(4.0, &mut rng).unwrap())
            .sum();
        let mean = total as f64 / trials as f64;
        assert!((3.85..=4.15).contains(&mean), "mean {mean}");
        assert_eq!(roll_poisson(0.0, &mut rng).unwrap(), 0);
        assert!(roll_poisson(-1.0, &mut rng).is_err());
        let mut a = SeededRng::new(6);
        let mut b = SeededRng::new(6);
        assert_eq!(
            roll_poisson(4.0, &mut a).unwrap(),
            roll_poisson(4.0, &mut b).unwrap()
        );
    }

    #[test]
    fn exponential_mean_matches_inverse_rate() {
        let mut rng = SeededRng::new(8);
        let trials = 20_000;
        let total: f64 = (0..trials)
            .map(|_| roll_exponential(2.0, &mut rng).unwrap())
            .sum();
        let mean = total / trials as f64;
        assert!((0.46..=0.54).contains(&mean), "mean {mean}");
        assert!(roll_exponential(0.0, &mut rng).is_err());
    }

    #[test]
    fn geometric_and_binomial_means_match() {
        let mut rng = SeededRng::new(11);
        let trials = 20_000;
        let geo_mean: f64 = (0..trials)
            .map(|_| roll_geometric(0.25, &mut rng).unwrap() as f64)
            .sum::<f64>()
            / trials as f64;
        assert!(
            (2.85..=3.15).contains(&geo_mean),
            "geometric mean {geo_mean}"
        );
        let bin_mean: f64 = (0..trials)
            .map(|_| roll_binomial(20, 0.25, &mut rng).unwrap() as f64)
            .sum::<f64>()
            / trials as f64;
        assert!(
            (4.85..=5.15).contains(&bin_mean),
            "binomial mean {bin_mean}"
        );
        assert_eq!(roll_geometric(1.0, &mut rng).unwrap(), 0);
        assert!(roll_geometric(0.0, &mut rng).is_err());
        assert!(roll_binomial(10, 1.5, &mut rng).is_err());
        assert_eq!(roll_binomial(0, 0.5, &mut rng).unwrap(), 0);
    }

    #[test]
    fn distribution_tails_match_theory() {
        let mut rng = SeededRng::new(21);
        let trials = 40_000;
        let tail = (0..trials)
            .filter(|_| roll_normal(0.0, 1.0, &mut rng).unwrap().abs() > 3.0)
            .count() as f64
            / trials as f64;
        assert!((0.001..=0.005).contains(&tail), "normal tail {tail}");

        let mut rng = SeededRng::new(22);
        let zeros = (0..trials)
            .filter(|_| roll_poisson(2.0, &mut rng).unwrap() == 0)
            .count() as f64
            / trials as f64;
        assert!((0.12..=0.15).contains(&zeros), "poisson P(0) {zeros}");

        let mut rng = SeededRng::new(23);
        let mut values: Vec<f64> = (0..trials)
            .map(|_| roll_exponential(2.0, &mut rng).unwrap())
            .collect();
        values.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let median = values[trials / 2];
        assert!(
            (0.32..=0.37).contains(&median),
            "exponential median {median}"
        );

        let mut rng = SeededRng::new(24);
        let first_try = (0..trials)
            .filter(|_| roll_geometric(0.25, &mut rng).unwrap() == 0)
            .count() as f64
            / trials as f64;
        assert!(
            (0.23..=0.27).contains(&first_try),
            "geometric P(0) {first_try}"
        );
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
