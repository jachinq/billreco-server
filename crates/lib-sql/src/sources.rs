use std::{fmt::Debug, sync::OnceLock};

use sqlite::Connection;

use crate::{
    traits::{Connect, Error},
    utils::{Config, read_config},
};

#[derive(Debug)]
pub enum Mode {
    Mysql,
    Sqlite,
    PostgrepSql,
}

/// 默认配置文件路径
pub const DEFAULT_CONFIG_PATH: &str = "./conf/config.toml";

/// 默认配置只读取一次并缓存
static DEFAULT_CONFIG: OnceLock<Config> = OnceLock::new();

/// 获取默认配置（./conf/config.toml），首次调用时读取并缓存
pub fn default_config() -> Result<&'static Config, Error> {
    if let Some(config) = DEFAULT_CONFIG.get() {
        return Ok(config);
    }
    let config = read_config(DEFAULT_CONFIG_PATH)?;
    Ok(DEFAULT_CONFIG.get_or_init(|| config))
}

// T: 实现了 Connect 的连接实例，通过 T 来控制不同类型的数据库连接
pub struct Dao<T: Connect> {
    pub datasource: String,
    pub connect: T,
}

// sqlite 的 dao
impl Connect for Connection {}
impl Dao<Connection> {
    /// 创建dao，使用默认配置文件（./conf/config.toml）中的数据源进行连接
    pub fn new() -> Result<Self, Error> {
        Dao::with_datasource(&default_config()?.datasource)
    }

    /// 创建dao，使用指定的配置文件进行连接，配置文件为 toml 格式
    pub fn new_with_path(config_path: &str) -> Result<Self, Error> {
        let config = read_config(config_path)?;
        Dao::with_datasource(&config.datasource)
    }

    /// 创建dao，直接使用指定的 sqlite 数据源（文件路径或 ":memory:"）
    pub fn with_datasource(datasource: &str) -> Result<Self, Error> {
        let mut connect = sqlite::open(datasource)
            .map_err(|e| Error::SqlError(format!("open {}: {}", datasource, e)))?;
        // 并发写入时等待锁释放，而不是立即返回 SQLITE_BUSY
        connect
            .set_busy_timeout(5000)
            .map_err(|e| Error::SqlError(format!("set busy timeout: {}", e)))?;
        Ok(Dao {
            datasource: datasource.to_string(),
            connect,
        })
    }
}
