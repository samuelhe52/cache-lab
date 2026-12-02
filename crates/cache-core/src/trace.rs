use std::{borrow::Cow, error::Error, fmt, sync::Arc};

use crate::{
    Access, AgingOptions, Geometry, MAX_ACCESSES, PolicySpec, SetEvent, SetPolicy, SetView,
};

pub const CHECKPOINT_INTERVAL: u32 = 1024;
const RECENT_GROUPS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub hits: u32,
    pub misses: u32,
}

impl Totals {
    pub fn accesses(self) -> u32 {
        self.hits + self.misses
    }

    pub fn hit_rate(self) -> Option<f64> {
        let count = self.accesses();
        (count != 0).then(|| f64::from(self.hits) / f64::from(count))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub access: Access,
    pub event: SetEvent,
    pub reason: Cow<'static, str>,
    pub totals: Totals,
}

impl Step {
    pub fn way(&self) -> usize {
        match self.event {
            SetEvent::Hit { way } | SetEvent::Fill { way, .. } => way,
        }
    }

    pub fn is_hit(&self) -> bool {
        matches!(self.event, SetEvent::Hit { .. })
    }

    pub fn evicted_block(&self) -> Option<u64> {
        match self.event {
            SetEvent::Hit { .. } => None,
            SetEvent::Fill { evicted_block, .. } => evicted_block,
        }
    }

    pub fn filled_block(&self) -> Option<u64> {
        (!self.is_hit()).then_some(self.access.block)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    Empty,
    TooLong,
    InvalidVictim {
        policy: &'static str,
        step: u32,
        way: usize,
        ways: usize,
    },
    InvalidStep(u32),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("访问序列为空"),
            Self::TooLong => write!(f, "访问序列最多 {MAX_ACCESSES} 次"),
            Self::InvalidVictim {
                policy,
                step,
                way,
                ways,
            } => {
                write!(
                    f,
                    "策略 {policy} 在第 {step} 步返回越界路号 {way}（共 {ways} 路）"
                )
            }
            Self::InvalidStep(step) => write!(f, "第 {step} 步超出轨迹范围"),
        }
    }
}

impl Error for RunError {}

#[derive(Clone)]
struct Group {
    // Empty ways are always at the end. Allocate only occupied ways.
    blocks: Vec<u64>,
    policy: Box<dyn SetPolicy>,
}

#[derive(Clone, Default)]
struct State {
    // Checkpoints share untouched groups and paths through the map.
    groups: im::HashMap<u64, Arc<Group>>,
    recent: Vec<u64>,
}

impl State {
    fn access(
        &mut self,
        geometry: Geometry,
        policy: &PolicySpec,
        aging: AgingOptions,
        access: Access,
    ) -> Result<(SetEvent, Cow<'static, str>), RunError> {
        let config = geometry.config();
        let group = self.groups.entry(access.set).or_insert_with(|| {
            let mut policy = (policy.factory)(config.ways, access.set, config.seed);
            policy.configure_aging(aging);
            Arc::new(Group {
                blocks: Vec::new(),
                policy,
            })
        });
        let group = Arc::make_mut(group);
        let (event, reason) =
            if let Some(way) = group.blocks.iter().position(|&block| block == access.block) {
                (SetEvent::Hit { way }, Cow::Borrowed("地址所属块已驻留"))
            } else if group.blocks.len() < config.ways {
                let way = group.blocks.len();
                group.blocks.push(access.block);
                (
                    SetEvent::Fill {
                        way,
                        evicted_block: None,
                    },
                    Cow::Borrowed("填入编号最小的空路"),
                )
            } else {
                let decision = group
                    .policy
                    .choose_victim(&access, &SetView::new(&group.blocks));
                let old = group
                    .blocks
                    .get_mut(decision.way)
                    .ok_or(RunError::InvalidVictim {
                        policy: policy.id,
                        step: access.step,
                        way: decision.way,
                        ways: config.ways,
                    })?;
                let evicted_block = Some(std::mem::replace(old, access.block));
                (
                    SetEvent::Fill {
                        way: decision.way,
                        evicted_block,
                    },
                    decision.reason,
                )
            };
        group.policy.observe(&access, event);
        if self.recent.first() != Some(&access.set) {
            if let Some(index) = self.recent.iter().position(|&set| set == access.set) {
                self.recent.remove(index);
            } else if self.recent.len() == RECENT_GROUPS {
                self.recent.pop();
            }
            self.recent.insert(0, access.set);
        }
        Ok((event, reason))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayState {
    pub block: Option<u64>,
    pub metadata: String,
}

#[derive(Clone, Default)]
pub struct Cursor {
    step: u32,
    state: State,
}

impl Cursor {
    pub fn recent_groups(&self) -> &[u64] {
        &self.state.recent
    }

    pub fn way(&self, group: u64, way: usize) -> WayState {
        let resident = self.state.groups.get(&group).and_then(|set| {
            set.blocks
                .get(way)
                .map(|&block| (block, set.policy.describe_way_at(way, self.step)))
        });
        match resident {
            Some((block, metadata)) => WayState {
                block: Some(block),
                metadata,
            },
            None => WayState {
                block: None,
                metadata: String::new(),
            },
        }
    }
}

pub struct Track {
    policy: &'static PolicySpec,
    geometry: Geometry,
    aging: AgingOptions,
    steps: Vec<Step>,
    misses: Vec<u32>,
    checkpoints: Vec<State>,
}

impl Track {
    pub fn policy(&self) -> &'static PolicySpec {
        self.policy
    }

    pub fn aging_options(&self) -> AgingOptions {
        self.aging
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn step(&self, step: u32) -> Option<&Step> {
        self.steps.get(step.checked_sub(1)? as usize)
    }

    pub fn totals_at(&self, step: u32) -> Totals {
        self.step(step)
            .map_or(Totals::default(), |record| record.totals)
    }

    pub fn final_totals(&self) -> Totals {
        self.totals_at(self.steps.len() as u32)
    }

    pub fn next_miss(&self, step: u32) -> Option<u32> {
        next(&self.misses, step)
    }

    pub fn previous_miss(&self, step: u32) -> Option<u32> {
        previous(&self.misses, step)
    }

    pub fn cursor(&self) -> Cursor {
        Cursor::default()
    }

    pub fn seek(&self, cursor: &mut Cursor, step: u32) -> Result<(), RunError> {
        if step as usize > self.steps.len() {
            return Err(RunError::InvalidStep(step));
        }
        let checkpoint = step / CHECKPOINT_INTERVAL;
        if step < cursor.step || checkpoint != cursor.step / CHECKPOINT_INTERVAL {
            cursor.state = self.checkpoints[checkpoint as usize].clone();
            cursor.step = checkpoint * CHECKPOINT_INTERVAL;
        }
        for record in &self.steps[cursor.step as usize..step as usize] {
            let (event, reason) =
                cursor
                    .state
                    .access(self.geometry, self.policy, self.aging, record.access)?;
            debug_assert_eq!((&event, &reason), (&record.event, &record.reason));
            cursor.step = record.access.step;
        }
        Ok(())
    }
}

pub struct Experiment {
    pub geometry: Geometry,
    pub addresses: Arc<[u64]>,
    pub left: Track,
    pub right: Option<Track>,
    pub first_eviction_difference: Option<u32>,
    hit_differences: Vec<u32>,
}

impl Experiment {
    pub fn run(
        geometry: Geometry,
        addresses: impl Into<Arc<[u64]>>,
        left: &'static PolicySpec,
        right: Option<&'static PolicySpec>,
    ) -> Result<Self, RunError> {
        Self::run_with_aging(geometry, addresses, left, right, AgingOptions::default())
    }

    pub fn run_with_aging(
        geometry: Geometry,
        addresses: impl Into<Arc<[u64]>>,
        left: &'static PolicySpec,
        right: Option<&'static PolicySpec>,
        aging: AgingOptions,
    ) -> Result<Self, RunError> {
        let addresses = addresses.into();
        if addresses.is_empty() {
            return Err(RunError::Empty);
        }
        if addresses.len() > MAX_ACCESSES {
            return Err(RunError::TooLong);
        }
        let left = run_track(geometry, &addresses, left, aging)?;
        let right = right
            .map(|policy| run_track(geometry, &addresses, policy, aging))
            .transpose()?;
        let mut first_eviction_difference = None;
        let mut hit_differences = Vec::new();
        if let Some(right) = &right {
            for (a, b) in left.steps.iter().zip(&right.steps) {
                if a.is_hit() != b.is_hit() {
                    hit_differences.push(a.access.step);
                }
                if first_eviction_difference.is_none()
                    && let (Some(first), Some(second)) = (a.evicted_block(), b.evicted_block())
                    && first != second
                {
                    first_eviction_difference = Some(a.access.step);
                }
            }
        }
        Ok(Self {
            geometry,
            addresses,
            left,
            right,
            first_eviction_difference,
            hit_differences,
        })
    }

    pub fn len(&self) -> u32 {
        self.addresses.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        self.addresses.is_empty()
    }

    pub fn next_hit_difference(&self, step: u32) -> Option<u32> {
        next(&self.hit_differences, step)
    }

    pub fn previous_hit_difference(&self, step: u32) -> Option<u32> {
        previous(&self.hit_differences, step)
    }
}

fn run_track(
    geometry: Geometry,
    addresses: &[u64],
    policy: &'static PolicySpec,
    aging: AgingOptions,
) -> Result<Track, RunError> {
    let mut state = State::default();
    let mut track = Track {
        policy,
        geometry,
        aging,
        steps: Vec::with_capacity(addresses.len()),
        misses: Vec::new(),
        checkpoints: vec![state.clone()],
    };
    let mut totals = Totals::default();
    for (index, &address) in addresses.iter().enumerate() {
        let step = index as u32 + 1;
        let parts = geometry.split(address);
        let access = Access {
            step,
            address,
            block: parts.block,
            set: parts.set,
        };
        let (event, reason) = state.access(geometry, policy, aging, access)?;
        match event {
            SetEvent::Hit { .. } => totals.hits += 1,
            SetEvent::Fill { .. } => {
                totals.misses += 1;
                track.misses.push(step);
            }
        }
        track.steps.push(Step {
            access,
            event,
            reason,
            totals,
        });
        if step.is_multiple_of(CHECKPOINT_INTERVAL) {
            track.checkpoints.push(state.clone());
        }
    }
    Ok(track)
}

fn next(steps: &[u32], step: u32) -> Option<u32> {
    steps
        .get(steps.partition_point(|&candidate| candidate <= step))
        .copied()
}

fn previous(steps: &[u32], step: u32) -> Option<u32> {
    steps
        .partition_point(|&candidate| candidate < step)
        .checked_sub(1)
        .map(|index| steps[index])
}
