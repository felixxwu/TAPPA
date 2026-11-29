//! One setting the controller turns up and down, with what it has learned about its cost (`adaptive_knob.gd`).

#[derive(Clone, Debug)]
pub struct Knob {
    pub id: String,
    pub name: String,
    pub levels: i64,
    pub level: i64,
    /// What the look loses going from level `at` to `at - 1`, indexed by `at`; levels past the end weigh 1.
    pub weights: Vec<f64>,
    pub prior_ms: f64,
    pub cost_ms: f64,
    pub samples: i64,
    pub from_fit: bool,
    pub last_resort: bool,
    pub miss_target: bool,
    pub backoff_until_s: f64,
    pub fails: i64,
    pub last_fail_s: f64,
}

impl Knob {
    pub fn new(id: &str, name: &str, levels: i64) -> Knob {
        Knob {
            id: id.to_string(),
            name: name.to_string(),
            levels,
            level: levels - 1,
            weights: Vec::new(),
            prior_ms: 0.3,
            cost_ms: 0.3,
            samples: 0,
            from_fit: false,
            last_resort: false,
            miss_target: false,
            backoff_until_s: 0.0,
            fails: 0,
            last_fail_s: 0.0,
        }
    }

    pub fn top(&self) -> i64 {
        self.levels - 1
    }

    pub fn step_weight(&self, at: i64) -> f64 {
        usize::try_from(at).ok().and_then(|i| self.weights.get(i)).copied().unwrap_or(1.0)
    }

    pub fn set_level(&mut self, to: i64) {
        self.level = to.clamp(0, self.top().max(0));
    }
}
