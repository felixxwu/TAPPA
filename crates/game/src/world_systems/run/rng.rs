//! A small seeded generator, so a run's stages and card draws replay the same from its seed.

#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn state(&self) -> u64 {
        self.0
    }

    pub fn from_state(state: u64) -> Rng {
        Rng(state.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            ((self.next_u64() >> 11) % n as u64) as usize
        }
    }

    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn below_draws_the_same_numbers_whatever_the_width_of_usize() {
        let mut rng = Rng::new(1);
        assert_eq!([(); 4].map(|_| rng.below(50_000)), [21881, 19523, 10897, 15848]);
    }

    #[test]
    fn a_restored_state_continues_the_same_draws() {
        let mut saved = Rng::new(1);
        while saved.state() % 2 == 1 {
            saved.next_u64();
        }
        let mut restored = Rng::from_state(saved.state());
        let from_saved: Vec<u64> = (0..8).map(|_| saved.next_u64()).collect();
        let from_restored: Vec<u64> = (0..8).map(|_| restored.next_u64()).collect();
        assert_eq!(from_saved, from_restored);
    }
}
