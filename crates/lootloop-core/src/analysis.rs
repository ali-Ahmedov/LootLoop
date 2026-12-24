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
