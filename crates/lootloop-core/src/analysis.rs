#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Comparison {
    AtLeast,
    AtMost,
    Near,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssertionOutcome {
    pub passed: bool,
    pub observed: Option<f64>,
    pub expected: f64,
}

pub fn check_statistic(
    observed: Option<f64>,
    comparison: Comparison,
    expected: f64,
    tolerance: f64,
) -> AssertionOutcome {
    let passed = match (observed, comparison) {
        (Some(value), Comparison::AtLeast) => value >= expected,
        (Some(value), Comparison::AtMost) => value <= expected,
        (Some(value), Comparison::Near) => (value - expected).abs() <= tolerance.abs(),
        (None, _) => false,
    };
    AssertionOutcome {
        passed,
        observed,
        expected,
    }
}

pub fn check_percentile(
    samples: &[f64],
    p: f64,
    comparison: Comparison,
    expected: f64,
    tolerance: f64,
) -> AssertionOutcome {
    check_statistic(percentile(samples, p), comparison, expected, tolerance)
}

pub fn check_mean(
    samples: &[f64],
    comparison: Comparison,
    expected: f64,
    tolerance: f64,
) -> AssertionOutcome {
    check_statistic(mean(samples), comparison, expected, tolerance)
}

pub fn percentile(samples: &[f64], p: f64) -> Option<f64> {
    if samples.is_empty() || !p.is_finite() || !(0.0..=100.0).contains(&p) {
        return None;
    }
    let mut sorted: Vec<f64> = samples.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let rank = (p / 100.0) * (sorted.len() - 1) as f64;
    let low = rank.floor() as usize;
    let high = rank.ceil() as usize;
    if low == high {
        return Some(sorted[low]);
    }
    let frac = rank - low as f64;
    Some(sorted[low] + frac * (sorted[high] - sorted[low]))
}

pub fn attempts_to_first(samples: &[f64], threshold: f64) -> Option<u64> {
    if !threshold.is_finite() {
        return None;
    }
    samples
        .iter()
        .position(|v| v.is_finite() && *v >= threshold)
        .map(|index| index as u64 + 1)
}

pub fn stddev(samples: &[f64]) -> Option<f64> {
    let finite: Vec<f64> = samples.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.len() < 2 {
        return None;
    }
    let mean_value = finite.iter().sum::<f64>() / finite.len() as f64;
    let variance = finite
        .iter()
        .map(|v| (v - mean_value) * (v - mean_value))
        .sum::<f64>()
        / (finite.len() - 1) as f64;
    Some(variance.sqrt())
}

pub fn stderr_mean(samples: &[f64]) -> Option<f64> {
    let finite_count = samples.iter().filter(|v| v.is_finite()).count();
    if finite_count < 2 {
        return None;
    }
    stddev(samples).map(|sd| sd / (finite_count as f64).sqrt())
}

pub fn mean(samples: &[f64]) -> Option<f64> {
    let finite: Vec<f64> = samples.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        return None;
    }
    Some(finite.iter().sum::<f64>() / finite.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_known_values() {
        let samples: Vec<f64> = (0..=100).map(|v| v as f64).collect();
        assert_eq!(percentile(&samples, 0.0), Some(0.0));
        assert_eq!(percentile(&samples, 50.0), Some(50.0));
        assert_eq!(percentile(&samples, 90.0), Some(90.0));
        assert_eq!(percentile(&samples, 100.0), Some(100.0));
        assert_eq!(percentile(&[10.0, 20.0], 50.0), Some(15.0));
        assert_eq!(percentile(&[5.0], 37.0), Some(5.0));
    }

    #[test]
    fn percentile_unsorted_and_invalid_inputs() {
        assert_eq!(percentile(&[30.0, 10.0, 20.0], 50.0), Some(20.0));
        assert_eq!(percentile(&[], 50.0), None);
        assert_eq!(percentile(&[1.0], -1.0), None);
        assert_eq!(percentile(&[1.0], 101.0), None);
        assert_eq!(percentile(&[1.0], f64::NAN), None);
        assert_eq!(mean(&[]), None);
        assert_eq!(mean(&[2.0, 4.0]), Some(3.0));
    }

    #[test]
    fn statistic_assertions_pass_and_fail() {
        let samples: Vec<f64> = (0..=100).map(|v| v as f64).collect();
        assert!(check_percentile(&samples, 90.0, Comparison::AtLeast, 80.0, 0.0).passed);
        assert!(!check_percentile(&samples, 90.0, Comparison::AtMost, 80.0, 0.0).passed);
        assert!(check_percentile(&samples, 50.0, Comparison::Near, 52.0, 5.0).passed);
        assert!(!check_percentile(&samples, 50.0, Comparison::Near, 52.0, 1.0).passed);
        assert!(check_mean(&samples, Comparison::Near, 50.0, 0.0).passed);
        let empty = check_mean(&[], Comparison::AtLeast, 0.0, 0.0);
        assert!(!empty.passed);
        assert_eq!(empty.observed, None);
    }

    #[test]
    fn stddev_and_stderr_known_values() {
        assert_eq!(stddev(&[10.0]), None);
        assert_eq!(stddev(&[]), None);
        let sd = stddev(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
        assert!((sd - 2.138089935299395f64).abs() < 1e-12, "sd {sd}");
        let se = stderr_mean(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
        assert!((se - sd / (8f64).sqrt()).abs() < 1e-12, "se {se}");
        assert_eq!(stderr_mean(&[1.0]), None);
    }

    #[test]
    fn time_to_target_finds_first_crossing() {
        let cumulative = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(attempts_to_first(&cumulative, 25.0), Some(3));
        assert_eq!(attempts_to_first(&cumulative, 10.0), Some(1));
        assert_eq!(attempts_to_first(&cumulative, 40.0), Some(4));
        assert_eq!(attempts_to_first(&cumulative, 41.0), None);
        assert_eq!(attempts_to_first(&[], 1.0), None);
        assert_eq!(attempts_to_first(&cumulative, f64::NAN), None);
    }
}
