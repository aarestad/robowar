//! The random number generator behind Visual Basic 6's `Rnd`, which RoboWar 5
//! uses for start positions and the RANDOM register. Seeding it makes a
//! battle repeatable (Repeat Battle, tests).

/// VB6's `Rnd`: a 24-bit linear congruential generator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rng {
    state: u32,
}

const MASK: u32 = 0x00FF_FFFF;

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self { state: seed & MASK }
    }

    /// The next value in [0, 1), like `Rnd`.
    pub fn next_f64(&mut self) -> f64 {
        self.state = (self
            .state
            .wrapping_mul(0x43FD_43FD)
            .wrapping_add(0x00C3_9EC3))
            & MASK;
        f64::from(self.state) / f64::from(MASK + 1)
    }

    /// `Round(n * Rnd)`: an integer in 0..=n, rounded half-to-even like VB.
    pub fn round_scaled(&mut self, n: i32) -> i32 {
        (f64::from(n) * self.next_f64()).round_ties_even() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Rng::new(1234);
        let mut b = Rng::new(1234);
        for _ in 0..100 {
            assert_eq!(a.next_f64(), b.next_f64());
        }
        assert_ne!(Rng::new(1).next_f64(), Rng::new(2).next_f64());
    }

    #[test]
    fn values_are_in_range() {
        let mut rng = Rng::new(42);
        for _ in 0..10_000 {
            let v = rng.next_f64();
            assert!((0.0..1.0).contains(&v));
            assert!((0..=360).contains(&rng.round_scaled(360)));
        }
    }

    #[test]
    fn matches_vb6_rnd() {
        // VB6's default seed is &H50000; its first Rnd values (without
        // Randomize) are 0.7055475, 0.533424, 0.5795186.
        let mut rng = Rng::new(0x50000);
        for expected in [0.705_547_5, 0.533_424, 0.579_518_6] {
            assert!((rng.next_f64() - expected).abs() < 1e-6);
        }
    }
}
