use std::{error::Error, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub capacity: u64,
    pub block_size: u64,
    pub ways: usize,
    pub seed: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            capacity: 128,
            block_size: 16,
            ways: 2,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigField {
    Capacity,
    BlockSize,
    Ways,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigError {
    pub field: ConfigField,
    pub message: &'static str,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)
    }
}

impl Error for ConfigError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    config: Config,
    sets: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressParts {
    pub block: u64,
    pub set: u64,
    pub tag: u64,
    pub offset: u64,
}

impl Config {
    pub fn validate(self) -> Result<Geometry, ConfigError> {
        let error = |field, message| ConfigError { field, message };
        if !self.block_size.is_power_of_two() {
            return Err(error(ConfigField::BlockSize, "块大小必须是 2 的幂"));
        }
        if self.ways == 0 {
            return Err(error(ConfigField::Ways, "路数必须大于 0"));
        }
        if self.capacity == 0 || !self.capacity.is_multiple_of(self.block_size) {
            return Err(error(ConfigField::Capacity, "容量必须为正且能被块大小整除"));
        }
        let lines = self.capacity / self.block_size;
        if !lines.is_multiple_of(self.ways as u64) {
            return Err(error(
                ConfigField::Capacity,
                "容量必须能被块大小 × 路数整除",
            ));
        }
        let sets = lines / self.ways as u64;
        if !sets.is_power_of_two() {
            return Err(error(ConfigField::Capacity, "推导出的组数必须是 2 的幂"));
        }
        Ok(Geometry { config: self, sets })
    }
}

impl Geometry {
    pub fn config(self) -> Config {
        self.config
    }

    pub fn lines(self) -> u64 {
        self.config.capacity / self.config.block_size
    }

    pub fn sets(self) -> u64 {
        self.sets
    }

    pub fn mapping_name(self) -> &'static str {
        match (self.config.ways, self.sets) {
            (1, _) => "直接映射",
            (_, 1) => "全相联",
            _ => "组相联",
        }
    }

    pub fn split(self, address: u64) -> AddressParts {
        let block = address >> self.config.block_size.trailing_zeros();
        AddressParts {
            block,
            set: block & (self.sets - 1),
            tag: block >> self.sets.trailing_zeros(),
            offset: address & (self.config.block_size - 1),
        }
    }
}
