use std::{
    collections::HashSet,
    error::Error,
    fmt,
    io::{self, BufRead, Write},
};

use crate::Geometry;

pub const MAX_MANUAL_ACCESSES: usize = 10_000;
pub const MAX_ACCESSES: usize = 1_000_000;

#[derive(Debug)]
pub enum SequenceError {
    Empty,
    ManualAddress { index: usize, value: String },
    FileAddress { line: usize, value: String },
    ManualLimit,
    FileLimit { line: usize },
    Read { line: usize, error: io::Error },
}

impl fmt::Display for SequenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("访问序列为空"),
            Self::ManualAddress { index, value } => write!(f, "第 {index} 个地址无效：{value:?}"),
            Self::FileAddress { line, value } => write!(f, "文件第 {line} 行的地址无效：{value:?}"),
            Self::ManualLimit => write!(f, "手动输入最多 {MAX_MANUAL_ACCESSES} 个地址"),
            Self::FileLimit { line } => write!(f, "文件第 {line} 行超出 {MAX_ACCESSES} 次访问上限"),
            Self::Read { line, error } => write!(f, "无法读取文件第 {line} 行：{error}"),
        }
    }
}

impl Error for SequenceError {}

pub fn parse_address(value: &str) -> Option<u64> {
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        if hex.is_empty() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        return u64::from_str_radix(hex, 16).ok();
    }
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

pub fn parse_manual(text: &str) -> Result<Vec<u64>, SequenceError> {
    let mut addresses = Vec::new();
    for (index, value) in text
        .split(|ch: char| ch.is_whitespace() || ch == ',')
        .filter(|word| !word.is_empty())
        .enumerate()
    {
        if index == MAX_MANUAL_ACCESSES {
            return Err(SequenceError::ManualLimit);
        }
        addresses.push(
            parse_address(value).ok_or_else(|| SequenceError::ManualAddress {
                index: index + 1,
                value: value.into(),
            })?,
        );
    }
    if addresses.is_empty() {
        return Err(SequenceError::Empty);
    }
    Ok(addresses)
}

pub fn read_sequence(reader: impl BufRead) -> Result<Vec<u64>, SequenceError> {
    let mut addresses = Vec::new();
    for (index, line) in reader.lines().enumerate() {
        let line_number = index + 1;
        let line = line.map_err(|error| SequenceError::Read {
            line: line_number,
            error,
        })?;
        let value = line.trim();
        if value.is_empty() || value.starts_with('#') {
            continue;
        }
        if addresses.len() == MAX_ACCESSES {
            return Err(SequenceError::FileLimit { line: line_number });
        }
        addresses.push(
            parse_address(value).ok_or_else(|| SequenceError::FileAddress {
                line: line_number,
                value: value.into(),
            })?,
        );
    }
    if addresses.is_empty() {
        return Err(SequenceError::Empty);
    }
    Ok(addresses)
}

pub fn write_sequence(mut writer: impl Write, addresses: &[u64]) -> io::Result<()> {
    for address in addresses {
        writeln!(writer, "{address:#X}")?;
    }
    writer.flush()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SequenceSummary {
    pub accesses: usize,
    pub blocks: usize,
    pub minimum: u64,
    pub maximum: u64,
}

impl SequenceSummary {
    pub fn new(addresses: &[u64], geometry: Geometry) -> Option<Self> {
        let &first = addresses.first()?;
        let mut summary = Self {
            accesses: addresses.len(),
            blocks: 0,
            minimum: first,
            maximum: first,
        };
        let mut blocks = HashSet::new();
        let shift = geometry.config().block_size.trailing_zeros();
        for &address in addresses {
            summary.minimum = summary.minimum.min(address);
            summary.maximum = summary.maximum.max(address);
            blocks.insert(address >> shift);
        }
        summary.blocks = blocks.len();
        Some(summary)
    }
}
