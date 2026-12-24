use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::rng::SeededRng;
use crate::selection::RandomSource;

pub const MAX_DICE_COUNT: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepMode {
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

pub fn roll_dice(spec: &DiceSpec, rng: &mut SeededRng) -> Result<DiceRoll> {
    spec.validate()?;
    let mut faces = Vec::with_capacity(spec.count as usize);
    for _ in 0..spec.count {
        let unit = rng.next_unit();
        let face = 1 + (unit * f64::from(spec.sides)) as i64;
        faces.push(face.min(i64::from(spec.sides)));
    }
    let mut kept = faces.clone();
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
    let total: i64 = kept.iter().sum::<i64>() + spec.modifier;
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
