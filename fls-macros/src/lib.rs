//! fls-macros：从 Fls.yaml 生成 pbcfg.rs 内容的过程宏
//!
//! # 使用方法
//!
//! ```rust
//! // 在 pbcfg.rs 中：
//! fls_macros::fls_pbcfg!("../../DemoWorkspace/EbProject/THA6206_LFBGA292_AS440/config/Fls.yaml");
//! ```
//!
//! 宏在编译期读取指定 YAML 文件，按照 EB 模板 `Fls_PBcfg.c` 的生成逻辑，
//! 展开为等价的 Rust 静态变量定义。
//!
//! # 生成逻辑（对应 EB 模板各步骤）
//!
//! ## 扇区表（对应模板 `Fls_SectorList[]`）
//! - 遍历 `FlsConfigSet.FlsSectorList.FlsSector`，按 `FlsSectorStartaddress` 升序排列
//! - 每项计算 `end_address = sector_size * number_of_sectors + start_address - 1`
//! - 生成 `FLS_SECTOR_LIST: [SectorConfig; N]`
//!
//! ## 配置结构体（对应模板 `Fls_ConfigSet[]`）
//! - 读取 `FlsMaxReadFastMode`、`FlsMaxReadNormalMode`、`FlsMaxWriteFastMode`、`FlsMaxWriteNormalMode`
//! - 处理通知函数：空/NULL/NULL_PTR → `None`；否则生成 `Some(函数名)`，并声明 `extern fn`
//! - `FlsCallCycle`（单位秒）× 1_000_000 转为 μs 整数（对应模板 `$CallCycle * 1000 * 1000`）
//! - `FlsDefaultMode`：`MEMIF_MODE_FAST` → `MemIfMode::Fast`，`MEMIF_MODE_SLOW` → `MemIfMode::Slow`
//! - 生成 `FLS_CONFIG_SET: [FlsConfig; FLS_CONFIG_COUNT]`

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use serde::Deserialize;
use std::path::PathBuf;
use syn::{parse_macro_input, LitStr};

// ───────────────────────────────────────────────────────────────────
// YAML 数据模型（对应 Fls.yaml 结构）
// ───────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct FlsYaml {
    #[serde(rename = "FlsGeneral")]
    #[allow(dead_code)]
    fls_general: FlsGeneral,
    #[serde(rename = "FlsConfigSet")]
    fls_config_set: FlsConfigSet,
    #[serde(rename = "CommonPublishedInformation")]
    common_published_information: CommonPublishedInformation,
}

#[derive(Debug, Deserialize)]
struct FlsGeneral {
    #[serde(rename = "FlsTimeoutSupervisionEnabled")]
    #[allow(dead_code)]
    fls_timeout_supervision_enabled: bool,
}

#[derive(Debug, Deserialize)]
struct FlsConfigSet {
    #[serde(rename = "FlsMaxReadFastMode")]
    fls_max_read_fast_mode: u64,
    #[serde(rename = "FlsMaxReadNormalMode")]
    fls_max_read_normal_mode: u64,
    #[serde(rename = "FlsMaxWriteFastMode")]
    fls_max_write_fast_mode: u64,
    #[serde(rename = "FlsMaxWriteNormalMode")]
    fls_max_write_normal_mode: u64,
    /// 单位：秒（如 0.01）。对应模板 `$CallCycle * 1000 * 1000` → μs
    #[serde(rename = "FlsCallCycle")]
    fls_call_cycle: f64,
    #[serde(rename = "FlsDefaultMode")]
    fls_default_mode: String,
    #[serde(rename = "FlsJobEndNotification")]
    fls_job_end_notification: Option<String>,
    #[serde(rename = "FlsJobErrorNotification")]
    fls_job_error_notification: Option<String>,
    #[serde(rename = "FlsSectorList")]
    fls_sector_list: FlsSectorList,
}

#[derive(Debug, Deserialize)]
struct FlsSectorList {
    #[serde(rename = "FlsSector")]
    fls_sector: Vec<FlsSector>,
}

#[derive(Debug, Deserialize)]
struct FlsSector {
    name: String,
    #[serde(rename = "FlsNumberOfSectors")]
    fls_number_of_sectors: u64,
    #[serde(rename = "FlsPageSize")]
    fls_page_size: u64,
    #[serde(rename = "FlsSectorSize")]
    fls_sector_size: u64,
    #[serde(rename = "FlsSectorStartaddress")]
    fls_sector_start_address: u64,
}

#[derive(Debug, Deserialize)]
struct CommonPublishedInformation {
    #[serde(rename = "VendorId")]
    vendor_id: u16,
    #[serde(rename = "ModuleId")]
    module_id: u16,
    #[serde(rename = "SwMajorVersion")]
    sw_major_version: u8,
    #[serde(rename = "SwMinorVersion")]
    sw_minor_version: u8,
    #[serde(rename = "SwPatchVersion")]
    sw_patch_version: u8,
}

// ───────────────────────────────────────────────────────────────────
// 通知函数名规范化（对应 EB 模板的空/NULL 处理逻辑）
// ───────────────────────────────────────────────────────────────────

fn normalize_notification(raw: &Option<String>) -> Option<String> {
    match raw {
        None => None,
        Some(s) => {
            let s = s.trim().trim_matches('"');
            if s.is_empty() || s == "NULL" || s == "NULL_PTR" {
                None
            } else {
                Some(s.to_owned())
            }
        }
    }
}

// ───────────────────────────────────────────────────────────────────
// 过程宏入口
// ───────────────────────────────────────────────────────────────────

/// 从 Fls.yaml 配置文件生成 `FLS_SECTOR_LIST` 和 `FLS_CONFIG_SET` 静态变量。
///
/// # 参数
/// 传入相对于调用 crate 根目录（`CARGO_MANIFEST_DIR`）的 YAML 文件路径。
///
/// # 示例
/// ```rust,ignore
/// fls_macros::fls_pbcfg!(
///     "../../DemoWorkspace/EbProject/THA6206_LFBGA292_AS440/config/Fls.yaml"
/// );
/// ```
#[proc_macro]
pub fn fls_pbcfg(input: TokenStream) -> TokenStream {
    let yaml_path_lit = parse_macro_input!(input as LitStr);
    let yaml_path_str = yaml_path_lit.value();

    // 解析 YAML 文件路径（相对于 CARGO_MANIFEST_DIR）
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .expect("CARGO_MANIFEST_DIR not set");
    let yaml_path: PathBuf = PathBuf::from(&manifest_dir).join(&yaml_path_str);

    let yaml_content = match std::fs::read_to_string(&yaml_path) {
        Ok(s) => s,
        Err(e) => {
            return syn::Error::new(
                yaml_path_lit.span(),
                format!("Cannot read Fls.yaml at {}: {}", yaml_path.display(), e),
            )
            .to_compile_error()
            .into();
        }
    };

    let config: FlsYaml = match serde_yaml::from_str(&yaml_content) {
        Ok(c) => c,
        Err(e) => {
            return syn::Error::new(
                yaml_path_lit.span(),
                format!("Failed to parse Fls.yaml: {}", e),
            )
            .to_compile_error()
            .into();
        }
    };

    // 生成代码
    match generate(&config, &yaml_path_str) {
        Ok(ts) => ts.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

// ───────────────────────────────────────────────────────────────────
// 代码生成
// ───────────────────────────────────────────────────────────────────

fn generate(config: &FlsYaml, _yaml_path: &str) -> syn::Result<TokenStream2> {
    let cs = &config.fls_config_set;
    let cpi = &config.common_published_information;

    // ── 1. 扇区表 ────────────────────────────────────────────────────
    // 按 FlsSectorStartaddress 升序排列（对应模板 node:order(..., 'FlsSectorStartaddress')）
    let mut sectors = cs.fls_sector_list.fls_sector.clone();
    sectors.sort_by_key(|s| s.fls_sector_start_address);

    let sector_count = sectors.len();
    let sector_items: Vec<TokenStream2> = sectors
        .iter()
        .map(|s| {
            let _name       = &s.name;
            let start_addr  = s.fls_sector_start_address as u32;
            let sector_size = s.fls_sector_size as u32;
            let page_size   = s.fls_page_size as u32;
            // end_address = sector_size * number_of_sectors + start_address - 1
            // 对应模板：num:i(num:i(./FlsSectorSize) * num:i(./FlsNumberOfSectors)
            //           + num:i(./FlsSectorStartaddress) - num:i('1'))
            let end_addr: u32 = (s.fls_sector_size as u32)
                .wrapping_mul(s.fls_number_of_sectors as u32)
                .wrapping_add(s.fls_sector_start_address as u32)
                .wrapping_sub(1);
            quote! {
                // configuration of (#name)
                SectorConfig {
                    start_address: #start_addr,
                    sector_size:   #sector_size,
                    page_size:     #page_size,
                    end_address:   #end_addr,
                }
            }
        })
        .collect();

    // ── 2. 通知函数（对应模板通知检查和 extern 声明逻辑）─────────────
    let end_notify   = normalize_notification(&cs.fls_job_end_notification);
    let error_notify = normalize_notification(&cs.fls_job_error_notification);

    // 生成 extern fn 声明（对应模板 `extern void XXX(void);`）
    let extern_decls: TokenStream2 = {
        let mut decls = TokenStream2::new();
        if let Some(ref name) = end_notify {
            let ident = syn::Ident::new(name, proc_macro2::Span::call_site());
            decls.extend(quote! {
                extern "C" { fn #ident(); }
            });
        }
        if let Some(ref name) = error_notify {
            let ident = syn::Ident::new(name, proc_macro2::Span::call_site());
            // 避免重复声明（若两个通知是同一函数）
            if error_notify != end_notify {
                decls.extend(quote! {
                    extern "C" { fn #ident(); }
                });
            }
        }
        decls
    };

    // 生成 Option<NotifyFn> 字面量
    let end_notify_expr: TokenStream2 = match &end_notify {
        None => quote! { None },
        Some(name) => {
            let ident = syn::Ident::new(name, proc_macro2::Span::call_site());
            // SAFETY: FFI 回调在嵌入式单核环境下安全
            quote! { Some(|| unsafe { #ident() }) }
        }
    };
    let error_notify_expr: TokenStream2 = match &error_notify {
        None => quote! { None },
        Some(name) => {
            let ident = syn::Ident::new(name, proc_macro2::Span::call_site());
            quote! { Some(|| unsafe { #ident() }) }
        }
    };

    // ── 3. 读写参数 ───────────────────────────────────────────────────
    let fast_read  = cs.fls_max_read_fast_mode   as u16;
    let slow_read  = cs.fls_max_read_normal_mode  as u16;
    let fast_write = cs.fls_max_write_fast_mode   as u16;
    let slow_write = cs.fls_max_write_normal_mode as u16;

    // ── 4. FlsCallCycle（秒 → μs 整数，对应模板 * 1000 * 1000）────────
    let call_cycle_us = (cs.fls_call_cycle * 1_000_000.0).round() as u32;

    // ── 5. 默认模式 ───────────────────────────────────────────────────
    let default_mode: TokenStream2 = match cs.fls_default_mode.as_str() {
        "MEMIF_MODE_FAST" => quote! { MemIfMode::Fast },
        "MEMIF_MODE_SLOW" => quote! { MemIfMode::Slow },
        other => {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                format!("Unknown FlsDefaultMode: {}", other),
            ))
        }
    };

    // ── 6. CommonPublishedInformation ─────────────────────────────────
    let vendor_id         = cpi.vendor_id;
    let module_id         = cpi.module_id;
    let sw_major          = cpi.sw_major_version;
    let sw_minor          = cpi.sw_minor_version;
    let sw_patch          = cpi.sw_patch_version;

    // ── 7. 组装最终 TokenStream ───────────────────────────────────────
    let sector_count_lit = sector_count;
    let ts = quote! {
        // 此文件由过程宏 fls_pbcfg! 从以下 YAML 自动生成，请勿手动修改：
        //   #yaml_path
        //
        // 生成逻辑对应 EB 模板：
        //   Mcal/EbPlugins/.../Fls_THA6_AS440/generate_PB/src/Fls_PBcfg.c

        use crate::cfg::FLS_CONFIG_COUNT;
        use crate::types::{FlsConfig, MemIfMode, NotifyFn, SectorConfig, VersionInfo};

        // ── 通知函数 extern 声明（对应模板 extern void XXX(void)）──────
        #extern_decls

        // ── FLS_SECTOR_LIST ────────────────────────────────────────────
        // 对应模板：static const Fls_SectorConfigType Fls_SectorList[N]
        // 按 FlsSectorStartaddress 升序排列
        // end_address = FlsSectorSize * FlsNumberOfSectors + FlsSectorStartaddress - 1
        pub static FLS_SECTOR_LIST: [SectorConfig; #sector_count_lit] = [
            #(#sector_items),*
        ];

        // ── FLS_CONFIG_SET ─────────────────────────────────────────────
        // 对应模板：const Fls_ConfigType Fls_ConfigSet[FLS_CONFIG_COUNT]
        pub static FLS_CONFIG_SET: [FlsConfig; FLS_CONFIG_COUNT] = [FlsConfig {
            // Fast Mode : Maximum number of bytes to Read in one cycle
            fast_read:  #fast_read,
            // Slow Mode : Maximum number of bytes to Read in one cycle
            slow_read:  #slow_read,
            // Fast Mode : Maximum number of bytes to Write in one cycle
            fast_write: #fast_write,
            // Slow Mode : Maximum number of bytes to Write in one cycle
            slow_write: #slow_write,
            // Job End Notification
            job_end_notification:   #end_notify_expr,
            // Job Error Notification
            job_error_notification: #error_notify_expr,
            // FlsCallCycle (μs)：对应模板 FlsCallCycle * 1000 * 1000
            call_cycle:    #call_cycle_us,
            // Default mode of FLS driver
            default_mode:  #default_mode,
            // Pointer of FlsSector configuration
            sector_config: &FLS_SECTOR_LIST,
            // Number of FlsSector
            number_of_sectors: #sector_count_lit as u16,
        }];

        // ── 版本信息（CommonPublishedInformation）────────────────────
        pub const FLS_VERSION_INFO: VersionInfo = VersionInfo {
            vendor_id:         #vendor_id,
            module_id:         #module_id,
            sw_major_version:  #sw_major,
            sw_minor_version:  #sw_minor,
            sw_patch_version:  #sw_patch,
        };
    };

    Ok(ts)
}

// ───────────────────────────────────────────────────────────────────
// FlsSector 需要 Clone 用于 sort
// ───────────────────────────────────────────────────────────────────

impl Clone for FlsSector {
    fn clone(&self) -> Self {
        Self {
            name:                    self.name.clone(),
            fls_number_of_sectors:   self.fls_number_of_sectors,
            fls_page_size:           self.fls_page_size,
            fls_sector_size:         self.fls_sector_size,
            fls_sector_start_address: self.fls_sector_start_address,
        }
    }
}
