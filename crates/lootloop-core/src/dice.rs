use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::rng::SeededRng;
use crate::selection::RandomSource;

pub const MAX_DICE_COUNT: u32 = 100;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepMode {
    #[default]
    None,
    Highest,
    Lowest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiceSpec {
    pub count: u32,
    pub sides: u32,
    pub modifier: i64,
    pub keep_mode: KeepMode,
    pub keep_count: u32,
    pub target: Option<i64>,
}

impl DiceSpec {
    pub fn new(count: u32, sides: u32, modifier: i64) -> Self {
        DiceSpec {
            count,
            sides,
            modifier,
            keep_mode: KeepMode::None,
            keep_count: count,
            target: None,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.count == 0 || self.count > MAX_DICE_COUNT {
            return Err(CoreError::Validation(format!(
                "dice count {} outside 1..={MAX_DICE_COUNT}",
                self.count
            )));
        }
        if self.sides < 2 {
            return Err(CoreError::Validation(format!(
                "dice sides {} below minimum 2",
                self.sides
            )));
        }
        if matches!(self.keep_mode, KeepMode::Highest | KeepMode::Lowest)
            && (self.keep_count == 0 || self.keep_count > self.count)
        {
            return Err(CoreError::Validation(format!(
                "keep_count {} outside 1..={}",
                self.keep_count, self.count
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiceRoll {
    pub faces: Vec<i64>,
    pub kept: Vec<i64>,
    pub total: i64,
    pub success: Option<bool>,
    pub critical_success: bool,
    pub critical_failure: bool,
}

pub const MAX_EXACT_COMBINATIONS: u64 = 1_000_000;

fn kept_faces(spec: &DiceSpec, faces: &[i64]) -> Vec<i64> {
    let mut kept = faces.to_vec();
    match spec.keep_mode {
        KeepMode::None => {}
        KeepMode::Highest => {
            kept.sort_unstable_by(|a, b| b.cmp(a));
            kept.truncate(spec.keep_count as usize);
        }
        KeepMode::Lowest => {
            kept.sort_unstable();
            kept.truncate(spec.keep_count as usize);
        }
    }
    kept
}

fn exact_combinations(spec: &DiceSpec) -> Result<u64> {
    spec.validate()?;
    let combinations = (spec.sides as u64).checked_pow(spec.count).ok_or_else(|| {
        CoreError::Unsupported("dice combinations overflow enumeration".to_string())
    })?;
    if combinations > MAX_EXACT_COMBINATIONS {
        return Err(CoreError::Unsupported(format!(
            "dice combinations {combinations} exceed exact cap {MAX_EXACT_COMBINATIONS}"
        )));
    }
    Ok(combinations)
}

fn enumerate_totals(spec: &DiceSpec, combinations: u64, mut visit: impl FnMut(i64)) {
    for index in 0..combinations {
        let mut remainder = index;
        let mut faces = Vec::with_capacity(spec.count as usize);
        for _ in 0..spec.count {
            faces.push((remainder % u64::from(spec.sides)) as i64 + 1);
            remainder /= u64::from(spec.sides);
        }
        let kept = kept_faces(spec, &faces);
        visit(
            kept.iter()
                .fold(spec.modifier, |acc, face| acc.saturating_add(*face)),
        );
    }
}

pub fn exact_success_probability(spec: &DiceSpec) -> Result<f64> {
    let Some(target) = spec.target else {
        return Err(CoreError::Validation(
            "exact dice probability requires a target".to_string(),
        ));
    };
    let combinations = exact_combinations(spec)?;
    let mut successes = 0u64;
    enumerate_totals(spec, combinations, |total| {
        if total >= target {
            successes += 1;
        }
    });
    Ok(successes as f64 / combinations as f64)
}

pub fn exact_expected_total(spec: &DiceSpec) -> Result<f64> {
    let combinations = exact_combinations(spec)?;
    let mut sum = 0f64;
    enumerate_totals(spec, combinations, |total| {
        sum += total as f64;
    });
    Ok(sum / combinations as f64)
}

pub fn roll_dice(spec: &DiceSpec, rng: &mut SeededRng) -> Result<DiceRoll> {
    spec.validate()?;
    let mut faces = Vec::with_capacity(spec.count as usize);
    for _ in 0..spec.count {
        let unit = rng.next_unit();
        let face = 1 + (unit * f64::from(spec.sides)) as i64;
        faces.push(face.min(i64::from(spec.sides)));
    }
    let kept = kept_faces(spec, &faces);
    let total: i64 = kept
        .iter()
        .fold(spec.modifier, |acc, face| acc.saturating_add(*face));
    let success = spec.target.map(|t| total >= t);
    let critical_success = spec.target.is_some()
        && !kept.is_empty()
        && kept.iter().all(|f| *f == i64::from(spec.sides));
    let critical_failure =
        spec.target.is_some() && !kept.is_empty() && kept.iter().all(|f| *f == 1);
    Ok(DiceRoll {
        faces,
        kept,
        total,
        success,
        critical_success,
        critical_failure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_reproduces_roll() {
        let spec = DiceSpec::new(2, 6, 1);
        let mut a = SeededRng::new(42);
        let mut b = SeededRng::new(42);
        assert_eq!(
            roll_dice(&spec, &mut a).unwrap(),
            roll_dice(&spec, &mut b).unwrap()
        );
    }

    #[test]
    fn faces_stay_in_range_and_total_matches() {
        let spec = DiceSpec::new(5, 20, 3);
        let mut rng = SeededRng::new(7);
        for _ in 0..500 {
            let roll = roll_dice(&spec, &mut rng).unwrap();
            assert!(roll.faces.iter().all(|f| (1..=20).contains(f)));
            assert_eq!(roll.total, roll.faces.iter().sum::<i64>() + 3);
            assert_eq!(roll.success, None);
        }
    }

    #[test]
    fn d20_check_success_rate_matches_exact_nine_twentieths() {
        let mut spec = DiceSpec::new(1, 20, 3);
        spec.target = Some(15);
        let mut rng = SeededRng::new(99);
        let trials = 20_000;
        let mut successes = 0usize;
        for _ in 0..trials {
            if roll_dice(&spec, &mut rng).unwrap().success == Some(true) {
                successes += 1;
            }
        }
        let rate = successes as f64 / trials as f64;
        assert!((0.42..=0.48).contains(&rate), "rate {rate}");
    }

    #[test]
    fn keep_highest_and_lowest() {
        let mut spec = DiceSpec::new(4, 6, 0);
        spec.keep_mode = KeepMode::Highest;
        spec.keep_count = 2;
        let mut rng = SeededRng::new(3);
        let roll = roll_dice(&spec, &mut rng).unwrap();
        let mut sorted = roll.faces.clone();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(roll.kept, sorted[..2].to_vec());

        spec.keep_mode = KeepMode::Lowest;
        let mut rng = SeededRng::new(3);
        let roll = roll_dice(&spec, &mut rng).unwrap();
        let mut sorted = roll.faces.clone();
        sorted.sort_unstable();
        assert_eq!(roll.kept, sorted[..2].to_vec());
    }

    #[test]
    fn exact_probabilities_match_known_values() {
        let mut d20 = DiceSpec::new(1, 20, 3);
        d20.target = Some(15);
        let p = exact_success_probability(&d20).unwrap();
        assert!((p - 0.45).abs() < 1e-12, "p {p}");

        let mut two_d6 = DiceSpec::new(2, 6, 0);
        two_d6.target = Some(7);
        let p = exact_success_probability(&two_d6).unwrap();
        assert!((p - 21.0 / 36.0).abs() < 1e-12, "p {p}");
    }

    #[test]
    fn exact_expected_totals_match_known_values() {
        let two_d6 = DiceSpec::new(2, 6, 0);
        assert!((exact_expected_total(&two_d6).unwrap() - 7.0).abs() < 1e-12);
        let d20_plus = DiceSpec::new(1, 20, 3);
        assert!((exact_expected_total(&d20_plus).unwrap() - 13.5).abs() < 1e-12);
        let mut big = DiceSpec::new(20, 20, 0);
        big.target = Some(100);
        assert!(matches!(
            exact_expected_total(&big),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn exact_probability_requires_target_and_respects_cap() {
        assert!(exact_success_probability(&DiceSpec::new(1, 20, 0)).is_err());
        let mut big = DiceSpec::new(20, 20, 0);
        big.target = Some(100);
        assert!(matches!(
            exact_success_probability(&big),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn invalid_specs_rejected() {
        let mut rng = SeededRng::new(1);
        assert!(roll_dice(&DiceSpec::new(0, 6, 0), &mut rng).is_err());
        assert!(roll_dice(&DiceSpec::new(101, 6, 0), &mut rng).is_err());
        assert!(roll_dice(&DiceSpec::new(1, 1, 0), &mut rng).is_err());
        let mut spec = DiceSpec::new(2, 6, 0);
        spec.keep_mode = KeepMode::Highest;
        spec.keep_count = 3;
        assert!(roll_dice(&spec, &mut rng).is_err());
    }
}
