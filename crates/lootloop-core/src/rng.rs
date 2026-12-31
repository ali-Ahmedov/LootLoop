use crate::selection::RandomSource;

const SPLITMIX_INCREMENT: u64 = 0x9E37_79B9_7F4A_7C15;
const SPLITMIX_MIX_MULTIPLIER_A: u64 = 0xBF58_476D_1CE4_E5B9;
const SPLITMIX_MIX_MULTIPLIER_B: u64 = 0x94D0_49BB_1331_11EB;
const TWO_POW_53: f64 = 9_007_199_254_740_992.0;

#[derive(Debug, Clone)]
pub struct SeededRng {
    state: u64,
    initial_seed: u64,
}

pub fn derived_stream_seed(root_seed: u64, stream_name: &str, counter: u64) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in stream_name.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut mixed = root_seed ^ hash ^ counter.wrapping_mul(SPLITMIX_INCREMENT);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(SPLITMIX_MIX_MULTIPLIER_A);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(SPLITMIX_MIX_MULTIPLIER_B);
    mixed ^ (mixed >> 31)
}

impl SeededRng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed,
            initial_seed: seed,
        }
    }

    pub fn seed(&self) -> u64 {
        self.initial_seed
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(SPLITMIX_INCREMENT);
        let mut mixed = self.state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(SPLITMIX_MIX_MULTIPLIER_A);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(SPLITMIX_MIX_MULTIPLIER_B);
        mixed ^ (mixed >> 31)
    }
}

impl RandomSource for SeededRng {
    fn next_unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / TWO_POW_53)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SelectionConfig;
    use crate::test_support::{outcome, table};

    #[test]
    fn same_seed_reproduces_the_same_sequence() {
        let mut a = SeededRng::new(42);
        let mut b = SeededRng::new(42);
        let seq_a: Vec<u64> = (0..10).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..10).map(|_| b.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
    }

    #[test]
    fn golden_vector_seed_zero_first_output() {
        let mut rng = SeededRng::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = SeededRng::new(1);
        let mut b = SeededRng::new(2);
        let seq_a: Vec<u64> = (0..10).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..10).map(|_| b.next_u64()).collect();
        assert_ne!(seq_a, seq_b);
    }

    #[test]
    fn unit_buckets_are_evenly_filled_for_fixed_seed() {
        let mut rng = SeededRng::new(7);
        let mut buckets = [0usize; 10];
        for _ in 0..10_000 {
            let unit = rng.next_unit();
            buckets[(unit * 10.0) as usize] += 1;
        }
        for count in buckets {
            assert!((850..=1150).contains(&count), "bucket count {count}");
        }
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
        let table = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 3, true),
                outcome("b", 3.0, None, 1, 2, true),
            ],
        );
        let mut first = SeededRng::new(99);
        let mut second = SeededRng::new(99);
        for _ in 0..20 {
            assert_eq!(
                crate::selection::attempt(&table, &mut first).unwrap(),
                crate::selection::attempt(&table, &mut second).unwrap()
            );
        }
    }

    #[test]
    fn attempt_frequency_tracks_weights() {
        let table = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 3.0, None, 1, 1, true),
            ],
        );
        let mut rng = SeededRng::new(99);
        let mut b_count = 0usize;
        for _ in 0..4000 {
            let grants = crate::selection::attempt(&table, &mut rng).unwrap();
            if grants[0].outcome_id == "b" {
                b_count += 1;
            }
        }
        let frequency = b_count as f64 / 4000.0;
        assert!((0.72..=0.78).contains(&frequency), "frequency {frequency}");
    }
}
