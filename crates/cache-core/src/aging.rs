use std::{error::Error, fmt};

use crate::policy::{SplitMix64, write_way};
use crate::{Access, Decision, SetEvent, SetPolicy, SetView};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecayClock {
    GlobalAccesses,
    SetReplacements,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgingOptions {
    tau: f64,
    decay: f64,
    beta: f64,
    clock: DecayClock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgingParameterError {
    Temperature,
    Decay,
    Strength,
}

impl fmt::Display for AgingParameterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Temperature => "τ 必须为有限正数",
            Self::Decay => "T 必须为有限正数",
            Self::Strength => "β 必须为有限非负数",
        })
    }
}

impl Error for AgingParameterError {}

impl Default for AgingOptions {
    fn default() -> Self {
        Self {
            tau: 10.,
            decay: 20.,
            beta: 3.,
            clock: DecayClock::SetReplacements,
        }
    }
}

impl AgingOptions {
    pub fn new(
        tau: f64,
        decay: f64,
        beta: f64,
        clock: DecayClock,
    ) -> Result<Self, AgingParameterError> {
        if !tau.is_finite() || tau <= 0. {
            return Err(AgingParameterError::Temperature);
        }
        if !decay.is_finite() || decay <= 0. {
            return Err(AgingParameterError::Decay);
        }
        if !beta.is_finite() || beta < 0. {
            return Err(AgingParameterError::Strength);
        }
        Ok(Self {
            tau,
            decay,
            beta,
            clock,
        })
    }

    pub fn tau(self) -> f64 {
        self.tau
    }
    pub fn decay(self) -> f64 {
        self.decay
    }
    pub fn beta(self) -> f64 {
        self.beta
    }
    pub fn clock(self) -> DecayClock {
        self.clock
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AgingMode {
    RecencyOnly,
    Deterministic,
    Stochastic,
}

#[derive(Clone, Copy)]
struct Way {
    last_access: u32,
    last_hit_at_replacement: Option<u32>,
}

#[derive(Clone)]
pub(crate) struct AgingPolicy {
    mode: AgingMode,
    options: AgingOptions,
    rng: SplitMix64,
    replacements: u32,
    ways: Vec<Way>,
    weights: Vec<f64>,
}

impl AgingPolicy {
    pub(crate) fn new(mode: AgingMode, set: u64, seed: u64) -> Self {
        Self {
            mode,
            options: AgingOptions::default(),
            rng: SplitMix64::for_set(set, seed),
            replacements: 0,
            ways: Vec::new(),
            weights: Vec::new(),
        }
    }

    fn protection(&self, way: Way, step: u32) -> f64 {
        let Some(last_hit_at_replacement) = way.last_hit_at_replacement else {
            return 0.;
        };
        let age = match self.options.clock {
            DecayClock::GlobalAccesses => step - way.last_access,
            DecayClock::SetReplacements => self.replacements - last_hit_at_replacement,
        };
        (-(age as f64) / self.options.decay).exp()
    }
}

impl SetPolicy for AgingPolicy {
    fn configure_aging(&mut self, options: AgingOptions) {
        self.options = options;
    }

    fn choose_victim(&mut self, access: &Access, _: &SetView<'_>) -> Decision {
        self.replacements += 1;
        let earliest = self.ways.iter().map(|way| way.last_access).min().unwrap();
        self.weights.clear();
        for &way in &self.ways {
            // Shift age by the largest age before division. Even for subnormal τ
            // the oldest way has a finite score, so the later softmax has a pivot.
            let recency = -f64::from(way.last_access - earliest) / self.options.tau;
            let penalty = if self.mode == AgingMode::RecencyOnly || self.options.beta == 0. {
                0.
            } else {
                self.options.beta * self.protection(way, access.step)
            };
            self.weights.push(recency - penalty);
        }
        let mut selected = 0;
        for way in 1..self.weights.len() {
            if self.weights[way] > self.weights[selected]
                || (self.weights[way] == self.weights[selected]
                    && self.ways[way].last_access < self.ways[selected].last_access)
            {
                selected = way;
            }
        }

        if self.mode == AgingMode::Deterministic {
            return Decision::new(selected, "淘汰近期性与衰减保护综合分最高的块");
        }

        let peak = self.weights[selected];
        let total = softmax_weights(&mut self.weights, peak);
        let mut remaining = self.rng.unit() * total;
        for (index, &weight) in self.weights.iter().enumerate() {
            remaining -= weight;
            if remaining < 0. {
                selected = index;
                break;
            }
        }
        let reason = if self.mode == AgingMode::RecencyOnly {
            "按访问年龄的 Softmax 概率抽选一路"
        } else {
            "按近期性与衰减保护的 Softmax 概率抽选一路"
        };
        Decision::new(selected, reason)
    }

    fn observe(&mut self, access: &Access, event: SetEvent) {
        match event {
            SetEvent::Hit { way } => {
                self.ways[way] = Way {
                    last_access: access.step,
                    last_hit_at_replacement: Some(self.replacements),
                };
            }
            SetEvent::Fill { way, .. } => write_way(
                &mut self.ways,
                way,
                Way {
                    last_access: access.step,
                    last_hit_at_replacement: None,
                },
            ),
        }
    }

    fn describe_way_at(&self, way: usize, step: u32) -> String {
        let way = self.ways[way];
        if self.mode == AgingMode::RecencyOnly {
            format!("age={}", step - way.last_access)
        } else {
            format!("r={:.3}", self.protection(way, step))
        }
    }
}

fn softmax_weights(scores: &mut [f64], peak: f64) -> f64 {
    scores
        .iter_mut()
        .map(|score| {
            *score = (*score - peak).exp();
            *score
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softmax_matches_formula_and_temperature_limits() {
        let ages = [2., 5., 10., 20.];
        for (tau, expected) in [
            (10., [0.094_098, 0.127_019, 0.209_419, 0.569_464]),
            (f64::MIN_POSITIVE, [0., 0., 0., 1.]),
            (1e20, [0.25; 4]),
        ] {
            let mut scores = ages.map(|age| (age - 20.) / tau);
            let total = softmax_weights(&mut scores, 0.);
            for (weight, expected) in scores.into_iter().zip(expected) {
                assert!((weight / total - expected).abs() < 0.000_5);
            }
        }
    }

    #[test]
    fn protection_decays_on_the_selected_clock() {
        let way = Way {
            last_access: 4,
            last_hit_at_replacement: Some(2),
        };
        let mut policy = AgingPolicy::new(AgingMode::Stochastic, 0, 42);
        policy.replacements = 3;
        assert!((policy.protection(way, 404) - (-1f64 / 20.).exp()).abs() < 1e-12);
        policy.options = AgingOptions::new(10., 20., 3., DecayClock::GlobalAccesses).unwrap();
        assert!((policy.protection(way, 404) - (-20f64).exp()).abs() < 1e-12);
    }
}
