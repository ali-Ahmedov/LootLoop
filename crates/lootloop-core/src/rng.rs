use crate::selection::RandomSource;

#[derive(Debug, Clone)]
pub struct SeededRng {
    state: u64,
}

impl SeededRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl RandomSource for SeededRng {
    fn next_unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Outcome, QuantityRange, RewardTable, SelectionConfig};

    #[test]
    fn same_seed_reproduces_the_same_sequence() {
        let mut a = SeededRng::new(42);
        let mut b = SeededRng::new(42);
        let seq_a: Vec<u64> = (0..10).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..10).map(|_| b.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = SeededRng::new(1);
        let mut b = SeededRng::new(2);
        assert_ne!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn units_stay_in_half_open_range() {
        let mut rng = SeededRng::new(7);
        for _ in 0..1000 {
            let unit = rng.next_unit();
            assert!((0.0..1.0).contains(&unit));
        }
    }

    #[test]
    fn unit_mean_is_near_half_for_fixed_seed() {
        let mut rng = SeededRng::new(7);
        let total: f64 = (0..10_000).map(|_| rng.next_unit()).sum();
        let mean = total / 10_000.0;
        assert!((0.47..=0.53).contains(&mean), "mean was {mean}");
    }

    #[test]
    fn seeded_attempts_are_reproducible() {
        let table = RewardTable {
            id: "t".to_string(),
            name: "T".to_string(),
            selection: SelectionConfig::WeightedSingle,
            outcomes: vec![
                Outcome {
                    id: "a".to_string(),
                    item_id: "sword".to_string(),
                    weight: 1.0,
                    probability: None,
                    quantity: QuantityRange { min: 1, max: 3 },
                    enabled: true,
                },
                Outcome {
                    id: "b".to_string(),
                    item_id: "potion".to_string(),
                    weight: 3.0,
                    probability: None,
                    quantity: QuantityRange { min: 1, max: 2 },
                    enabled: true,
                },
            ],
        };
        let mut first = SeededRng::new(99);
        let mut second = SeededRng::new(99);
        for _ in 0..20 {
            assert_eq!(
                crate::selection::attempt(&table, &mut first).unwrap(),
                crate::selection::attempt(&table, &mut second).unwrap()
            );
        }
    }
}
