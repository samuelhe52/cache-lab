use std::{error::Error, fmt};

use crate::{Geometry, MAX_ACCESSES, parse_address, policy::SplitMix64};

#[derive(Clone, Copy)]
pub enum ParameterKind {
    Integer { minimum: u64 },
    Probability,
    Choice(&'static [&'static str]),
}

pub struct Parameter {
    pub name: &'static str,
    pub kind: ParameterKind,
    // A missing default follows the cache block size.
    pub default: Option<&'static str>,
}

impl Parameter {
    const fn integer(name: &'static str, minimum: u64, default: &'static str) -> Self {
        Self {
            name,
            kind: ParameterKind::Integer { minimum },
            default: Some(default),
        }
    }

    pub fn default_value(&self, geometry: Geometry) -> String {
        self.default
            .map_or_else(|| geometry.config().block_size.to_string(), str::to_owned)
    }
}

enum Value {
    Integer(u64),
    Probability(f64),
    Choice(usize),
}

struct Arguments(Vec<Value>);

impl Arguments {
    fn int(&self, index: usize) -> u64 {
        match self.0[index] {
            Value::Integer(value) => value,
            _ => unreachable!("integer parameter"),
        }
    }

    fn probability(&self, index: usize) -> f64 {
        match self.0[index] {
            Value::Probability(value) => value,
            _ => unreachable!("probability parameter"),
        }
    }

    fn choice(&self, index: usize) -> usize {
        match self.0[index] {
            Value::Choice(index) => index,
            _ => unreachable!("choice parameter"),
        }
    }
}

pub struct Workload {
    pub id: &'static str,
    pub name: &'static str,
    pub parameters: &'static [Parameter],
    generate: fn(&Arguments, Geometry) -> Result<Generated, WorkloadError>,
}

#[derive(Debug)]
pub struct Generated {
    pub description: String,
    pub addresses: Vec<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WorkloadError {
    pub parameter: Option<usize>,
    pub message: String,
}

impl WorkloadError {
    fn general(message: impl Into<String>) -> Self {
        Self {
            parameter: None,
            message: message.into(),
        }
    }
}

impl fmt::Display for WorkloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for WorkloadError {}

impl Workload {
    pub fn generate(
        &self,
        values: &[impl AsRef<str>],
        geometry: Geometry,
    ) -> Result<Generated, WorkloadError> {
        if values.len() != self.parameters.len() {
            return Err(WorkloadError::general("生成器参数数量有误"));
        }
        let mut parsed = Vec::with_capacity(values.len());
        for (index, (value, parameter)) in values.iter().zip(self.parameters).enumerate() {
            let value = value.as_ref().trim();
            let (parsed_value, expectation) = match parameter.kind {
                ParameterKind::Integer { minimum } => (
                    parse_address(value)
                        .filter(|&v| v >= minimum)
                        .map(Value::Integer),
                    format!("请输入不小于 {minimum} 的整数"),
                ),
                ParameterKind::Probability => (
                    value
                        .parse::<f64>()
                        .ok()
                        .filter(|v| (0.0..=1.0).contains(v))
                        .map(Value::Probability),
                    "请输入 0 到 1 之间的概率".to_owned(),
                ),
                ParameterKind::Choice(choices) => (
                    choices
                        .iter()
                        .position(|&choice| choice == value)
                        .map(Value::Choice),
                    "请选择一个有效选项".to_owned(),
                ),
            };
            parsed.push(parsed_value.ok_or_else(|| WorkloadError {
                parameter: Some(index),
                message: format!("{}：{expectation}", parameter.name),
            })?);
        }
        (self.generate)(&Arguments(parsed), geometry)
    }
}

pub fn workloads() -> &'static [Workload] {
    WORKLOADS
}

static TRAVERSALS: &[&str] = &["行优先", "列优先"];

static WORKLOADS: &[Workload] = &[
    Workload {
        id: "scan",
        name: "顺序扫描",
        parameters: &[
            Parameter::integer("起始地址", 0, "0"),
            Parameter::integer("长度 (B)", 1, "4096"),
            Parameter::integer("步长 (B)", 1, "1"),
        ],
        generate: scan,
    },
    Workload {
        id: "cycle",
        name: "循环工作集",
        parameters: &[
            Parameter::integer("块数", 1, "9"),
            Parameter::integer("轮数", 1, "100"),
            Parameter {
                name: "步长 (B)",
                kind: ParameterKind::Integer { minimum: 1 },
                default: None,
            },
        ],
        generate: cycle,
    },
    Workload {
        id: "matrix",
        name: "矩阵遍历",
        parameters: &[
            Parameter::integer("行数", 1, "64"),
            Parameter::integer("列数", 1, "64"),
            Parameter::integer("元素大小 (B)", 1, "4"),
            Parameter::integer("起始地址", 0, "0"),
            Parameter {
                name: "顺序",
                kind: ParameterKind::Choice(TRAVERSALS),
                default: Some("列优先"),
            },
        ],
        generate: matrix,
    },
    Workload {
        id: "hot-scan",
        name: "热点加扫描",
        parameters: &[
            Parameter::integer("热点块数", 1, "4"),
            Parameter::integer("热点重复次数", 1, "2"),
            Parameter::integer("每轮扫描块数", 0, "8"),
            Parameter::integer("轮数", 1, "100"),
        ],
        generate: hot_scan,
    },
    Workload {
        id: "phases",
        name: "阶段切换",
        parameters: &[
            Parameter::integer("第一阶段轮数", 0, "2"),
            Parameter::integer("第二阶段轮数", 0, "100"),
        ],
        generate: phases,
    },
    Workload {
        id: "random-hot",
        name: "热点随机",
        parameters: &[
            Parameter::integer("访问次数", 1, "100000"),
            Parameter::integer("热点块数", 1, "8"),
            Parameter {
                name: "热点概率",
                kind: ParameterKind::Probability,
                default: Some("0.8"),
            },
            Parameter::integer("冷区块数", 1, "128"),
        ],
        generate: hot_random,
    },
];

fn count(value: Option<u64>) -> Result<usize, WorkloadError> {
    match value {
        Some(0) => Err(WorkloadError::general("访问序列为空")),
        Some(n) if n <= MAX_ACCESSES as u64 => Ok(n as usize),
        _ => Err(WorkloadError::general(format!(
            "生成结果最多 {MAX_ACCESSES} 次访问"
        ))),
    }
}

fn validate_last(base: u64, index: u64, stride: u64) -> Result<(), WorkloadError> {
    index
        .checked_mul(stride)
        .and_then(|offset| base.checked_add(offset))
        .map(|_| ())
        .ok_or_else(|| WorkloadError::general("生成地址超出 u64 范围"))
}

fn scan(args: &Arguments, _: Geometry) -> Result<Generated, WorkloadError> {
    let (base, len, stride) = (args.int(0), args.int(1), args.int(2));
    let size = count(Some(len.div_ceil(stride)))?;
    validate_last(base, size as u64 - 1, stride)?;
    Ok(Generated {
        description: format!("顺序扫描 · {len} B · 步长 {stride} B"),
        addresses: (0..size as u64)
            .map(|index| base + index * stride)
            .collect(),
    })
}

fn cycle(args: &Arguments, _: Geometry) -> Result<Generated, WorkloadError> {
    let (blocks, rounds, stride) = (args.int(0), args.int(1), args.int(2));
    let size = count(blocks.checked_mul(rounds))?;
    validate_last(0, blocks - 1, stride)?;
    Ok(Generated {
        description: format!("循环工作集 · {blocks} 块 × {rounds} 轮"),
        addresses: (0..size as u64)
            .map(|index| (index % blocks) * stride)
            .collect(),
    })
}

fn matrix(args: &Arguments, _: Geometry) -> Result<Generated, WorkloadError> {
    let (rows, cols, element, base) = (args.int(0), args.int(1), args.int(2), args.int(3));
    let order = args.choice(4);
    let size = count(rows.checked_mul(cols))?;
    validate_last(base, size as u64 - 1, element)?;
    Ok(Generated {
        description: format!("矩阵{}遍历 · {rows}×{cols}×{element} B", TRAVERSALS[order]),
        addresses: (0..size as u64)
            .map(|index| {
                let offset = if order == 0 {
                    index
                } else {
                    (index % rows) * cols + index / rows
                };
                base + offset * element
            })
            .collect(),
    })
}

fn hot_scan(args: &Arguments, geometry: Geometry) -> Result<Generated, WorkloadError> {
    let (hot, repeats, scan, rounds) = (args.int(0), args.int(1), args.int(2), args.int(3));
    let size = count(
        hot.checked_mul(repeats)
            .and_then(|n| n.checked_add(scan))
            .and_then(|n| n.checked_mul(rounds)),
    )?;
    let block_size = geometry.config().block_size;
    validate_last(0, hot + scan * rounds - 1, block_size)?;
    let mut addresses = Vec::with_capacity(size);
    let mut cold = hot;
    for _ in 0..rounds {
        for _ in 0..repeats {
            addresses.extend((0..hot).map(|block| block * block_size));
        }
        addresses.extend((cold..cold + scan).map(|block| block * block_size));
        cold += scan;
    }
    Ok(Generated {
        description: format!("热点加扫描 · {hot} 热块 · {rounds} 轮"),
        addresses,
    })
}

fn phases(args: &Arguments, geometry: Geometry) -> Result<Generated, WorkloadError> {
    let (first, second) = (args.int(0), args.int(1));
    let size = count(
        first
            .checked_mul(4)
            .zip(second.checked_mul(8))
            .and_then(|(a, b)| a.checked_add(b)),
    )?;
    let block_size = geometry.config().block_size;
    validate_last(0, if second == 0 { 3 } else { 11 }, block_size)?;
    let mut addresses = Vec::with_capacity(size);
    for _ in 0..first {
        addresses.extend((0..4).map(|block| block * block_size));
    }
    for _ in 0..second {
        addresses.extend((4..12).map(|block| block * block_size));
    }
    Ok(Generated {
        description: format!("阶段切换 · {first} + {second} 轮"),
        addresses,
    })
}

fn hot_random(args: &Arguments, geometry: Geometry) -> Result<Generated, WorkloadError> {
    let (n, hot, p, cold) = (args.int(0), args.int(1), args.probability(2), args.int(3));
    let size = count(Some(n))?;
    let last = (hot - 1)
        .checked_add(cold)
        .ok_or_else(|| WorkloadError::general("块编号超出 u64 范围"))?;
    let config = geometry.config();
    validate_last(0, last, config.block_size)?;
    let mut rng = SplitMix64::new(config.seed);
    let addresses = (0..size)
        .map(|_| {
            let block = if rng.unit() < p {
                rng.below(hot)
            } else {
                hot + rng.below(cold)
            };
            block * config.block_size
        })
        .collect();
    Ok(Generated {
        description: format!("热点随机 · {hot} 热块 · 概率 {p}"),
        addresses,
    })
}
