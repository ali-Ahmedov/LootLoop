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

pub fn variance(samples: &[f64]) -> Option<f64> {
    stddev(samples).map(|sd| sd * sd)
}

pub fn t_critical(degrees_freedom: usize, level: f64) -> Option<f64> {
    if degrees_freedom == 0 || !(0.0..1.0).contains(&level) {
        return None;
    }
    let z = normsinv(0.5 + level / 2.0);
    if !z.is_finite() {
        return None;
    }
    let df = degrees_freedom as f64;
    let z2 = z * z;
    let t = z
        + (z2 * z + z) / (4.0 * df)
        + (5.0 * z2 * z2 * z + 16.0 * z2 * z + 3.0 * z) / (96.0 * df * df)
        + (3.0 * z2 * z2 * z2 * z + 19.0 * z2 * z2 * z + 17.0 * z2 * z - 15.0 * z)
            / (384.0 * df * df * df);
    if t.is_finite() { Some(t) } else { None }
}

pub fn t_confidence_interval(samples: &[f64], level: f64) -> Option<(f64, f64)> {
    let finite_count = samples.iter().filter(|v| v.is_finite()).count();
    if finite_count < 2 {
        return None;
    }
    let mean_value = mean(samples)?;
    let stderr = stderr_mean(samples)?;
    let t = t_critical(finite_count - 1, level)?;
    Some((mean_value - t * stderr, mean_value + t * stderr))
}

pub fn wilson_interval(successes: u64, trials: u64, level: f64) -> Option<(f64, f64)> {
    if trials == 0 || successes > trials || !(0.0..1.0).contains(&level) {
        return None;
    }
    let z = normsinv(0.5 + level / 2.0);
    if !z.is_finite() {
        return None;
    }
    let n = trials as f64;
    let p = successes as f64 / n;
    let z2 = z * z;
    let denominator = 1.0 + z2 / n;
    let centre = (p + z2 / (2.0 * n)) / denominator;
    let margin = (z / denominator) * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    Some((
        (centre - margin).clamp(0.0, 1.0),
        (centre + margin).clamp(0.0, 1.0),
    ))
}

pub fn bootstrap_ci(
    samples: &[f64],
    level: f64,
    seed: u64,
    resamples: usize,
) -> Option<(f64, f64)> {
    let finite: Vec<f64> = samples.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() || resamples == 0 || !(0.0..1.0).contains(&level) {
        return None;
    }
    let mut rng = crate::rng::SeededRng::new(seed);
    let mut means = Vec::with_capacity(resamples);
    for _ in 0..resamples {
        let mut total = 0.0;
        for _ in 0..finite.len() {
            let index = (rng.next_u64() % finite.len() as u64) as usize;
            total += finite[index];
        }
        means.push(total / finite.len() as f64);
    }
    let lower_p = (1.0 - level) / 2.0 * 100.0;
    let upper_p = (1.0 - (1.0 - level) / 2.0) * 100.0;
    Some((percentile(&means, lower_p)?, percentile(&means, upper_p)?))
}

pub fn correlation(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() != ys.len() || xs.len() < 2 {
        return None;
    }
    let pairs: Vec<(f64, f64)> = xs
        .iter()
        .zip(ys)
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .map(|(x, y)| (*x, *y))
        .collect();
    if pairs.len() < 2 {
        return None;
    }
    let mean_x = pairs.iter().map(|(x, _)| x).sum::<f64>() / pairs.len() as f64;
    let mean_y = pairs.iter().map(|(_, y)| y).sum::<f64>() / pairs.len() as f64;
    let mut covariance = 0.0;
    let (mut var_x, mut var_y) = (0.0, 0.0);
    for (x, y) in &pairs {
        covariance += (x - mean_x) * (y - mean_y);
        var_x += (x - mean_x).powi(2);
        var_y += (y - mean_y).powi(2);
    }
    if var_x <= 0.0 || var_y <= 0.0 {
        return None;
    }
    let value = covariance / (var_x * var_y).sqrt();
    if value.is_finite() {
        Some(value.clamp(-1.0, 1.0))
    } else {
        None
    }
}

pub fn mean_is_stable(samples: &[f64], relative_tolerance: f64) -> bool {
    if !relative_tolerance.is_finite() || relative_tolerance < 0.0 {
        return false;
    }
    let (Some(mean_value), Some(stderr)) = (mean(samples), stderr_mean(samples)) else {
        return false;
    };
    if mean_value == 0.0 {
        return stderr == 0.0;
    }
    stderr / mean_value.abs() <= relative_tolerance
}

pub fn distribution_stable(a: &[f64], b: &[f64], relative_tolerance: f64) -> bool {
    if !relative_tolerance.is_finite() || relative_tolerance < 0.0 {
        return false;
    }
    let (Some(a_p10), Some(a_p50), Some(a_p90)) = (
        percentile(a, 10.0),
        percentile(a, 50.0),
        percentile(a, 90.0),
    ) else {
        return false;
    };
    let (Some(b_p10), Some(b_p50), Some(b_p90)) = (
        percentile(b, 10.0),
        percentile(b, 50.0),
        percentile(b, 90.0),
    ) else {
        return false;
    };
    let scale = (a_p90 - a_p10).abs().max((b_p90 - b_p10).abs()).max(1e-12);
    (a_p10 - b_p10).abs() <= relative_tolerance * scale
        && (a_p50 - b_p50).abs() <= relative_tolerance * scale
        && (a_p90 - b_p90).abs() <= relative_tolerance * scale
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
    fn statistical_reliability_helpers() {
        let samples: Vec<f64> = (0..=100).map(|v| v as f64).collect();
        assert!((variance(&samples).unwrap() - 858.5).abs() < 0.01);
        let (normal_lo, normal_hi) = confidence_interval(&samples, 0.95).unwrap();
        let (t_lo, t_hi) = t_confidence_interval(&samples, 0.95).unwrap();
        assert!(t_lo < normal_lo && t_hi > normal_hi);
        let (boot_lo, boot_hi) = bootstrap_ci(&samples, 0.95, 42, 1000).unwrap();
        assert!(boot_lo < 50.0 && boot_hi > 50.0);
        assert_eq!(
            bootstrap_ci(&samples, 0.95, 42, 1000),
            bootstrap_ci(&samples, 0.95, 42, 1000)
        );

        let (w_lo, w_hi) = wilson_interval(50, 100, 0.95).unwrap();
        assert!((w_lo - 0.4038).abs() < 0.002, "wilson lo {w_lo}");
        assert!((w_hi - 0.5962).abs() < 0.002, "wilson hi {w_hi}");
        assert_eq!(wilson_interval(0, 0, 0.95), None);

        assert!((correlation(&[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0]).unwrap() - 1.0).abs() < 1e-12);
        assert!((correlation(&[1.0, 2.0, 3.0], &[6.0, 4.0, 2.0]).unwrap() + 1.0).abs() < 1e-12);
        assert_eq!(correlation(&[1.0, 1.0], &[2.0, 3.0]), None);
        assert_eq!(correlation(&[1.0], &[1.0, 2.0]), None);

        assert!(mean_is_stable(&vec![10.0; 100], 0.01));
        assert!(!mean_is_stable(&samples, 0.001));
        assert!(!mean_is_stable(&samples, -1.0));
    }

    #[test]
    fn distribution_stability_detects_drift() {
        let a: Vec<f64> = (0..=100).map(|v| v as f64).collect();
        let shifted: Vec<f64> = a.iter().map(|v| v + 20.0).collect();
        assert!(distribution_stable(&a, &a, 0.01));
        assert!(!distribution_stable(&a, &shifted, 0.01));
        assert!(distribution_stable(&a, &shifted, 1.0));
        assert!(!distribution_stable(&a, &shifted, -1.0));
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
