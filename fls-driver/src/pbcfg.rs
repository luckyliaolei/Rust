//! Fls Post-Build 配置
//!
//! 此模块内容由过程宏 `fls_pbcfg!` 在编译期从 Fls.yaml 自动生成。
//!
//! 生成逻辑对应 EB 模板：
//!   `Mcal/EbPlugins/eclipse/plugins/Fls_THA6_AS440/generate_PB/src/Fls_PBcfg.c`
//!
//! 生成内容包括：
//! - `FLS_SECTOR_LIST` — 扇区配置表（对应 C: `Fls_SectorList[]`）
//! - `FLS_CONFIG_SET`  — 模块配置数组（对应 C: `Fls_ConfigSet[]`）
//! - `FLS_VERSION_INFO` — 版本信息（对应 `CommonPublishedInformation`）

fls_macros::fls_pbcfg!(
    "../config/Fls.yaml"
);
