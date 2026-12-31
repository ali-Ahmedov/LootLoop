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

#[allow(clippy::excessive_precision)]
fn normsinv(p: f64) -> f64 {
    if !(0.0..1.0).contains(&p) {
        return f64::NAN;
    }
    let a = [
        -3.969683028665376e01,
        2.209460984245205e02,
        -2.759285984469534e02,
        1.383577518672690e02,
        -3.066479806614716e01,
        2.506628277459239e00,
    ];
    let b = [
        -5.447609879822406e01,
        1.615858368580409e02,
        -1.556989798598866e02,
        6.680131188771972e01,
        -1.328068155288572e01,
    ];
    let c = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e00,
        -2.549732539343734e00,
        4.374664141464968e00,
        2.938163982698783e00,
    ];
    let d = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e00,
        3.754408661907416e00,
    ];
    let p_low = 0.02425;
    if p < p_low {
        let q = (-2.0 * p.ln()).sqrt();
        return (((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5])
            / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0);
    }
    if p > 1.0 - p_low {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        return -(((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5])
            / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0);
    }
    let q = p - 0.5;
    let r = q * q;
    (((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q
        / (((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1.0)
}

pub fn confidence_interval(samples: &[f64], level: f64) -> Option<(f64, f64)> {
    if !(0.0..1.0).contains(&level) {
        return None;
    }
    let mean_value = mean(samples)?;
    let stderr = stderr_mean(samples)?;
    let z = normsinv(0.5 + level / 2.0);
    if !z.is_finite() {
        return None;
    }
    Some((mean_value - z * stderr, mean_value + z * stderr))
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
    fn confidence_interval_known_values() {
        let samples: Vec<f64> = (0..=100).map(|v| v as f64).collect();
        let (lo, hi) = confidence_interval(&samples, 0.95).unwrap();
        assert!((lo - 44.16).abs() < 0.6, "lo {lo}");
        assert!((hi - 55.84).abs() < 0.6, "hi {hi}");
        assert!(lo < 50.0 && hi > 50.0);
        let (lo99, hi99) = confidence_interval(&samples, 0.99).unwrap();
        assert!(lo99 < lo && hi99 > hi);
        assert_eq!(confidence_interval(&samples, 1.0), None);
        assert_eq!(confidence_interval(&[1.0], 0.95), None);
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
