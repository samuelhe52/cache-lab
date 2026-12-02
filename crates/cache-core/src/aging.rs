use std::{error::Error, fmt};

use crate::policy::write_way;
use crate::{Access, Decision, SetEvent, SetPolicy, SetView};

/// Which counter measures how long ago a protected block was last hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecayClock {
    /// Global access steps since the hit.
    GlobalAccesses,
    /// Replacements in the block's own set since the hit, the current one included.
    SetReplacements,
}

/// Parameters of the aging protected LRU.
///
/// A hit grants a block `strength` steps of protection: at replacement time it is
/// treated as that many steps younger than it really is. The bonus decays as
/// `strength · exp(−d / decay)`, where `d` is measured on `clock`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgingOptions {
    strength: f64,
    decay: f64,
    clock: DecayClock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgingParameterError {
    Strength,
    Decay,
}

impl fmt::Display for AgingParameterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Strength => "保护量 B 必须为有限非负数",
            Self::Decay => "衰减时间 T 必须为有限正数",
        })
    }
}

impl Error for AgingParameterError {}

impl Default for AgingOptions {
    fn default() -> Self {
        Self {
            strength: 30.,
            decay: 20.,
            clock: DecayClock::SetReplacements,
        }
    }
}

impl AgingOptions {
    pub fn new(strength: f64, decay: f64, clock: DecayClock) -> Result<Self, AgingParameterError> {
        if !strength.is_finite() || strength < 0. {
            return Err(AgingParameterError::Strength);
        }
        if !decay.is_finite() || decay <= 0. {
            return Err(AgingParameterError::Decay);
        }
        Ok(Self {
            strength,
            decay,
            clock,
        })
    }

    pub fn strength(self) -> f64 {
        self.strength
    }

    pub fn decay(self) -> f64 {
        self.decay
    }

    pub fn clock(self) -> DecayClock {
        self.clock
    }
}

#[derive(Clone, Copy)]
struct Way {
    last_access: u32,
    /// Set replacement count at the last hit. `None` until the block is hit.
    last_hit_at_replacement: Option<u32>,
}

/// Protected LRU whose protection fades instead of lasting until the whole set is
/// protected. With `strength = 0` it is exactly LRU.
#[derive(Clone, Default)]
pub(crate) struct AgingProtectedLru {
    options: AgingOptions,
    replacements: u32,
    ways: Vec<Way>,
}

impl AgingProtectedLru {
    /// Remaining protection of a way, in access steps.
    fn bonus(&self, way: Way, step: u32) -> f64 {
        let Some(last_hit_at_replacement) = way.last_hit_at_replacement else {
            return 0.;
        };
        let age = match self.options.clock {
            DecayClock::GlobalAccesses => step - way.last_access,
            DecayClock::SetReplacements => self.replacements - last_hit_at_replacement,
        };
        self.options.strength * (-f64::from(age) / self.options.decay).exp()
    }
}

impl SetPolicy for AgingProtectedLru {
    fn configure_aging(&mut self, options: AgingOptions) {
        self.options = options;
    }

    fn choose_victim(&mut self, access: &Access, _: &SetView<'_>) -> Decision {
        self.replacements += 1;
        let score =
            |way: Way| f64::from(access.step - way.last_access) - self.bonus(way, access.step);
        let mut selected = 0;
        for index in 1..self.ways.len() {
            let (candidate, best) = (self.ways[index], self.ways[selected]);
            let (a, b) = (score(candidate), score(best));
            if a > b || (a == b && candidate.last_access < best.last_access) {
                selected = index;
            }
        }
        let reason = if self.bonus(self.ways[selected], access.step) > 0. {
            "保护已衰减，该块的有效年龄（年龄减剩余保护）仍最大"
        } else {
            "淘汰有效年龄（年龄减剩余保护）最大的块"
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
        let age = step - way.last_access;
        if way.last_hit_at_replacement.is_some() {
            format!("age={age} P+{:.1}", self.bonus(way, step))
        } else {
            format!("age={age}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_decays_on_the_selected_clock() {
        let way = Way {
            last_access: 4,
            last_hit_at_replacement: Some(2),
        };
        let mut policy = AgingProtectedLru {
            replacements: 3,
            ..Default::default()
        };
        assert!((policy.bonus(way, 404) - 30. * (-1f64 / 20.).exp()).abs() < 1e-12);
        policy.options = AgingOptions::new(30., 20., DecayClock::GlobalAccesses).unwrap();
        assert!((policy.bonus(way, 404) - 30. * (-20f64).exp()).abs() < 1e-12);
        let unprotected = Way {
            last_hit_at_replacement: None,
            ..way
        };
        assert_eq!(policy.bonus(unprotected, 404), 0.);
    }
}
