//! The player's level: XP comes in with every stage cleared (as much as the stage paid) and each level needs a little more
//! than the one before (`run_level_xp_base × run_level_xp_growth^(level - 1)`). The level decides which opponents can be raced.

/// The XP curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    /// XP from level 1 to level 2.
    pub base: f64,
    /// How much more each later level needs than the one before.
    pub growth: f64,
}

/// Where a total of XP stands: the level reached, the XP into it and the XP the next level needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub level: i64,
    pub into: i64,
    pub need: i64,
}

impl Progress {
    /// How far through the level, 0 to 1.
    pub fn fraction(&self) -> f32 {
        (self.into as f32 / self.need.max(1) as f32).clamp(0.0, 1.0)
    }
}

/// Levels past this stop the count (a guard against a broken curve, never reached in play).
const MAX_LEVEL: i64 = 10_000;

impl Curve {
    /// XP needed to go from `level` to the next (never under 1).
    pub fn need(&self, level: i64) -> i64 {
        (self.base * self.growth.max(1.0).powi((level - 1).clamp(0, i32::MAX as i64) as i32)).round().max(1.0) as i64
    }

    /// The level a total of `xp` reaches, starting from level 1.
    pub fn progress(&self, xp: i64) -> Progress {
        let (mut level, mut left) = (1, xp.max(0));
        while level < MAX_LEVEL && left >= self.need(level) {
            left -= self.need(level);
            level += 1;
        }
        Progress { level, into: left, need: self.need(level) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Curve = Curve { base: 100.0, growth: 1.5 };

    #[test]
    fn each_level_needs_more_than_the_one_before() {
        for level in 1..20 {
            assert!(C.need(level + 1) >= C.need(level), "level {level}");
        }
        assert!(C.need(5) > C.need(1));
    }

    #[test]
    fn progress_counts_whole_levels_and_the_rest() {
        assert_eq!(C.progress(0), Progress { level: 1, into: 0, need: C.need(1) });
        assert_eq!(C.progress(C.need(1) - 1).level, 1);
        let two = C.need(1) + C.need(2);
        assert_eq!(C.progress(two), Progress { level: 3, into: 0, need: C.need(3) });
        assert_eq!(C.progress(two + 7), Progress { level: 3, into: 7, need: C.need(3) });
        assert_eq!(C.progress(-50).level, 1, "negative XP is none");
    }

    #[test]
    fn a_flat_or_broken_curve_still_ends() {
        let flat = Curve { base: 0.0, growth: 0.5 };
        assert!(flat.need(1) >= 1);
        assert!(flat.progress(i64::MAX / 2).level <= MAX_LEVEL);
    }
}
