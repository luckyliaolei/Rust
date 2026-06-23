//! Fls 模块编译时配置
//!
//! 数值常量由 build.rs 从 Fls.yaml 读取后通过 `cargo:rustc-env` 注入。
//! 布尔开关由 build.rs 通过 `cargo:rustc-cfg` 注入，源码用 `#[cfg(fls_xxx)]`。

// ── 辅助宏（必须在使用前定义）────────────────────────────────────────

macro_rules! env_u8 {
    ($key:literal, $default:expr) => {{
        const S: &str = env!($key, concat!("build.rs did not set ", $key));
        parse_u8_str(S, $default)
    }};
}

macro_rules! env_u16 {
    ($key:literal, $default:expr) => {{
        const S: &str = env!($key, concat!("build.rs did not set ", $key));
        parse_u16_str(S, $default)
    }};
}

macro_rules! env_u32 {
    ($key:literal, $default:expr) => {{
        const S: &str = env!($key, concat!("build.rs did not set ", $key));
        parse_u32_str(S, $default)
    }};
}

macro_rules! env_u64 {
    ($key:literal, $default:expr) => {{
        const S: &str = env!($key, concat!("build.rs did not set ", $key));
        parse_u64_str(S, $default)
    }};
}

// const fn 十进制字符串解析
const fn parse_u64_str(s: &str, default: u64) -> u64 {
    let bytes = s.as_bytes();
    if bytes.is_empty() { return default; }
    let mut result: u64 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < b'0' || b > b'9' { return default; }
        result = result * 10 + (b - b'0') as u64;
        i += 1;
    }
    result
}
const fn parse_u32_str(s: &str, default: u32) -> u32 { parse_u64_str(s, default as u64) as u32 }
const fn parse_u16_str(s: &str, default: u16) -> u16 { parse_u64_str(s, default as u64) as u16 }
const fn parse_u8_str (s: &str, default: u8)  -> u8  { parse_u64_str(s, default as u64) as u8  }

// ── 版本信息（从 build.rs 注入的 env 变量读取）────────────────────────

pub const FLS_CFG_AR_RELEASE_MAJOR_VERSION: u8    = env_u8!("FLS_CFG_AR_RELEASE_MAJOR_VERSION",    4);
pub const FLS_CFG_AR_RELEASE_MINOR_VERSION: u8    = env_u8!("FLS_CFG_AR_RELEASE_MINOR_VERSION",    4);
pub const FLS_CFG_AR_RELEASE_REVISION_VERSION: u8 = env_u8!("FLS_CFG_AR_RELEASE_REVISION_VERSION", 0);
pub const FLS_CFG_SW_MAJOR_VERSION: u8 = env_u8!("FLS_CFG_SW_MAJOR_VERSION", 1);
pub const FLS_CFG_SW_MINOR_VERSION: u8 = env_u8!("FLS_CFG_SW_MINOR_VERSION", 2);
pub const FLS_CFG_SW_PATCH_VERSION: u8 = env_u8!("FLS_CFG_SW_PATCH_VERSION", 0);
pub const FLS_CFG_VENDOR_ID: u16 = env_u16!("FLS_CFG_VENDOR_ID", 175);
pub const FLS_CFG_MODULE_ID: u16 = env_u16!("FLS_CFG_MODULE_ID", 92);

// ── 实例 ID / 配置数量 / 核心分配────────────────────────────────────

pub const FLS_INSTANCE_ID: u8    = env_u8!("FLS_INSTANCE_ID", 0);
pub const FLS_CONFIG_COUNT: usize = 1;
pub const FLS_CORE_ALLOCATION: u8 = 0;

// ── DFlash / PFlash 硬件参数────────────────────────────────────────

pub const FLS_DFLASH_BASE_ADDRESS: u32 = env_u32!("FLS_BASE_ADDRESS",  0x9400_0000);
pub const FLS_PFLASH_BASE_ADDRESS: u32 = 0x9040_0000;
pub const FLS_DFLASH_TOTAL_SIZE: u32   = env_u32!("FLS_TOTAL_SIZE",    0x0008_0000);
pub const FLS_PFLASH_TOTAL_SIZE: u32   = 0x0060_0000;
pub const FLS_DFLASH_SECTOR_SIZE: u32  = 0x0000_2000;
pub const FLS_PFLASH_SECTOR_SIZE: u32  = 0x0000_4000;
pub const FLS_DFLASH_PAGE_SIZE: u32    = 0x0000_0010;
pub const FLS_PFLASH_PAGE_SIZE: u32    = 0x0000_0020;
pub const FLS_DFLASH_ROW_SIZE: u32     = 0x0000_0200;
pub const FLS_PFLASH_ROW_SIZE: u32     = 0x0000_0400;
pub const FLS_DFLASH_END_ADDRESS: u32  = 0x9407_FFFF;
pub const FLS_PFLASH_END_ADDRESS: u32  = 0x909F_FFFF;

pub const FLS_PAGE_SIZE: u32   = FLS_DFLASH_PAGE_SIZE;
pub const FLS_SECTOR_SIZE: u32 = FLS_DFLASH_SECTOR_SIZE;
pub const FLS_TOTAL_SIZE: u32  = FLS_DFLASH_TOTAL_SIZE;

// ── 超时参数（来自 YAML FlsPublishedInformation）────────────────────

pub const FLS_ERASE_SECTOR_TIMEOUT_US: u64 = env_u64!("FLS_ERASE_SECTOR_TIMEOUT_US", 16_000);
pub const FLS_WRITE_PAGE_TIMEOUT_US: u64   = env_u64!("FLS_WRITE_PAGE_TIMEOUT_US",    1_500);
pub const FLS_ERASE_VALUE: u8              = env_u8! ("FLS_ERASE_VALUE",               0xFF);

// ── 硬件内部常量────────────────────────────────────────────────────

pub const FLS_FLASH_TYPE_MASK: u32   = 0x1000_0000;
pub const FLS_WORD_SIZE_TO_BYTE: u32 = 4;
pub const FLS_WORD_SIZE_MASK: u32    = FLS_WORD_SIZE_TO_BYTE - 1;
