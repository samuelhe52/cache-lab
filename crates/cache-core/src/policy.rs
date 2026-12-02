use std::borrow::Cow;

use crate::{
    AgingOptions,
    aging::{AgingMode, AgingPolicy},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub step: u32,
    pub address: u64,
    pub block: u64,
    pub set: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct SetView<'a> {
    blocks: &'a [u64],
}

impl<'a> SetView<'a> {
    pub(crate) fn new(blocks: &'a [u64]) -> Self {
        Self { blocks }
    }

    /// Resident block numbers in stable way order. A victim is requested only for a full set.
    pub fn blocks(self) -> &'a [u64] {
        self.blocks
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub way: usize,
    pub reason: Cow<'static, str>,
}

impl Decision {
    pub fn new(way: usize, reason: impl Into<Cow<'static, str>>) -> Self {
        Self {
            way,
            reason: reason.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetEvent {
    Hit {
        way: usize,
    },
    Fill {
        way: usize,
        evicted_block: Option<u64>,
    },
}

/// Implementors normally derive Clone. A clone preserves all replacement state,
/// including the RNG stream, so that checkpoints can be replayed.
pub trait SetPolicy: ClonePolicy + Send + Sync {
    fn choose_victim(&mut self, access: &Access, set: &SetView<'_>) -> Decision;
    fn observe(&mut self, access: &Access, event: SetEvent);

    fn configure_aging(&mut self, _options: AgingOptions) {}

    fn describe_way(&self, _way: usize) -> String {
        String::new()
    }

    fn describe_way_at(&self, way: usize, _step: u32) -> String {
        self.describe_way(way)
    }
}

pub trait ClonePolicy {
    fn clone_policy(&self) -> Box<dyn SetPolicy>;
}

impl<T: SetPolicy + Clone + 'static> ClonePolicy for T {
    fn clone_policy(&self) -> Box<dyn SetPolicy> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn SetPolicy> {
    fn clone(&self) -> Self {
        self.clone_policy()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PolicyTuning {
    None,
    Temperature,
    Aging,
}

pub struct PolicySpec {
    pub id: &'static str,
    pub name: &'static str,
    pub tuning: PolicyTuning,
    pub factory: fn(ways: usize, set: u64, seed: u64) -> Box<dyn SetPolicy>,
}

pub fn policies() -> &'static [PolicySpec] {
    POLICIES
}

static POLICIES: &[PolicySpec] = &[
    PolicySpec {
        id: "fifo",
        name: "FIFO",
        tuning: PolicyTuning::None,
        factory: |_, _, _| Box::new(Fifo::default()),
    },
    PolicySpec {
        id: "lru",
        name: "LRU",
        tuning: PolicyTuning::None,
        factory: |_, _, _| Box::new(Lru::default()),
    },
    PolicySpec {
        id: "lfu",
        name: "LFU",
        tuning: PolicyTuning::None,
        factory: |_, _, _| Box::new(Lfu::default()),
    },
    PolicySpec {
        id: "random",
        name: "Random",
        tuning: PolicyTuning::None,
        factory: |_, set, seed| Box::new(Random(SplitMix64::for_set(set, seed))),
    },
    PolicySpec {
        id: "protected-lru",
        name: "一次复用保护 LRU",
        tuning: PolicyTuning::None,
        factory: |_, _, _| Box::new(ProtectedLru::default()),
    },
    PolicySpec {
        id: "stochastic-lru",
        name: "Stochastic LRU",
        tuning: PolicyTuning::Temperature,
        factory: |_, set, seed| Box::new(AgingPolicy::new(AgingMode::RecencyOnly, set, seed)),
    },
    PolicySpec {
        id: "aging-protected-lru",
        name: "Aging Protected LRU",
        tuning: PolicyTuning::Aging,
        factory: |_, set, seed| Box::new(AgingPolicy::new(AgingMode::Deterministic, set, seed)),
    },
    PolicySpec {
        id: "sap-lru",
        name: "SAP-LRU",
        tuning: PolicyTuning::Aging,
        factory: |_, set, seed| Box::new(AgingPolicy::new(AgingMode::Stochastic, set, seed)),
    },
    #[cfg(feature = "test-policies")]
    PolicySpec {
        id: "always-zero",
        name: "测试 · 始终选择第 0 路",
        tuning: PolicyTuning::None,
        factory: |_, _, _| Box::new(FixedVictim(0)),
    },
    #[cfg(feature = "test-policies")]
    PolicySpec {
        id: "invalid-victim",
        name: "测试 · 越界路号",
        tuning: PolicyTuning::None,
        factory: |ways, _, _| Box::new(FixedVictim(ways)),
    },
];

#[cfg(feature = "test-policies")]
#[derive(Clone)]
struct FixedVictim(usize);

#[cfg(feature = "test-policies")]
impl SetPolicy for FixedVictim {
    fn choose_victim(&mut self, _: &Access, _: &SetView<'_>) -> Decision {
        Decision::new(self.0, "测试策略指定路号")
    }

    fn observe(&mut self, _: &Access, _: SetEvent) {}
}

pub(crate) fn write_way<T>(values: &mut Vec<T>, way: usize, value: T) {
    if way == values.len() {
        values.push(value);
    } else {
        values[way] = value;
    }
}

fn oldest(values: &[u32]) -> usize {
    values
        .iter()
        .enumerate()
        .min_by_key(|&(_, value)| value)
        .unwrap()
        .0
}

#[derive(Clone, Default)]
struct Fifo {
    order: Vec<u32>,
    fills: u32,
}

impl SetPolicy for Fifo {
    fn choose_victim(&mut self, _: &Access, _: &SetView<'_>) -> Decision {
        Decision::new(oldest(&self.order), "淘汰最早装入的块")
    }

    fn observe(&mut self, _: &Access, event: SetEvent) {
        if let SetEvent::Fill { way, .. } = event {
            self.fills += 1;
            write_way(&mut self.order, way, self.fills);
        }
    }

    fn describe_way(&self, way: usize) -> String {
        format!("装入 #{}", self.order[way])
    }
}

#[derive(Clone, Default)]
struct Lru {
    used_at: Vec<u32>,
}

impl SetPolicy for Lru {
    fn choose_victim(&mut self, _: &Access, _: &SetView<'_>) -> Decision {
        Decision::new(oldest(&self.used_at), "淘汰最久未访问的块")
    }

    fn observe(&mut self, access: &Access, event: SetEvent) {
        let way = match event {
            SetEvent::Hit { way } | SetEvent::Fill { way, .. } => way,
        };
        write_way(&mut self.used_at, way, access.step);
    }

    fn describe_way(&self, way: usize) -> String {
        self.describe_way_at(way, *self.used_at.iter().max().unwrap())
    }

    fn describe_way_at(&self, way: usize, step: u32) -> String {
        format!("age={}", step - self.used_at[way])
    }
}

#[derive(Clone, Default)]
struct Lfu {
    // Tuple order resolves equal counts by last access.
    usage: Vec<(u32, u32)>,
}

impl SetPolicy for Lfu {
    fn choose_victim(&mut self, _: &Access, _: &SetView<'_>) -> Decision {
        let (way, (count, _)) = self
            .usage
            .iter()
            .enumerate()
            .min_by_key(|&(_, entry)| entry)
            .unwrap();
        let tied = self
            .usage
            .iter()
            .filter(|(other, _)| other == count)
            .take(2)
            .count()
            == 2;
        let reason = if tied {
            "最小计数相同，淘汰其中最久未访问的块"
        } else {
            "淘汰访问计数最小的块"
        };
        Decision::new(way, reason)
    }

    fn observe(&mut self, access: &Access, event: SetEvent) {
        match event {
            SetEvent::Hit { way } => {
                self.usage[way].0 += 1;
                self.usage[way].1 = access.step;
            }
            SetEvent::Fill { way, .. } => write_way(&mut self.usage, way, (1, access.step)),
        }
    }

    fn describe_way(&self, way: usize) -> String {
        format!("cnt={}", self.usage[way].0)
    }
}

#[derive(Clone, Default)]
struct ProtectedLru {
    usage: Vec<(bool, u32)>,
}

impl SetPolicy for ProtectedLru {
    fn choose_victim(&mut self, _: &Access, _: &SetView<'_>) -> Decision {
        let (way, &(protected, _)) = self
            .usage
            .iter()
            .enumerate()
            .min_by_key(|&(_, entry)| entry)
            .unwrap();
        if protected {
            for (is_protected, _) in &mut self.usage {
                *is_protected = false;
            }
            Decision::new(way, "全组受保护，按 LRU 淘汰并清除保护位")
        } else {
            Decision::new(way, "淘汰未受保护且最久未访问的块")
        }
    }

    fn observe(&mut self, access: &Access, event: SetEvent) {
        match event {
            SetEvent::Hit { way } => self.usage[way] = (true, access.step),
            SetEvent::Fill { way, .. } => write_way(&mut self.usage, way, (false, access.step)),
        }
    }

    fn describe_way(&self, way: usize) -> String {
        if self.usage[way].0 {
            "P".into()
        } else {
            String::new()
        }
    }
}

#[derive(Clone)]
struct Random(SplitMix64);

impl SetPolicy for Random {
    fn choose_victim(&mut self, _: &Access, set: &SetView<'_>) -> Decision {
        Decision::new(
            self.0.below(set.blocks().len() as u64) as usize,
            "在当前组内等概率抽选一路",
        )
    }

    fn observe(&mut self, _: &Access, _: SetEvent) {}
}

const GAMMA: u64 = 0x9E3779B97F4A7C15;

#[derive(Clone)]
pub(crate) struct SplitMix64(u64);

impl SplitMix64 {
    pub(crate) fn for_set(set: u64, seed: u64) -> Self {
        Self::new(seed ^ set.wrapping_mul(GAMMA))
    }

    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(GAMMA);
        let value = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        let value = (value ^ (value >> 27)).wrapping_mul(0x94D049BB133111EB);
        value ^ (value >> 31)
    }

    pub(crate) fn below(&mut self, upper: u64) -> u64 {
        // Multiply-high reduction, rejecting low products in the incomplete range.
        let mut product = u128::from(self.next()) * u128::from(upper);
        if (product as u64) < upper {
            let threshold = upper.wrapping_neg() % upper;
            while (product as u64) < threshold {
                product = u128::from(self.next()) * u128::from(upper);
            }
        }
        (product >> 64) as u64
    }

    pub(crate) fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}
