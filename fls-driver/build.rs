//! build.rs — 从 Fls.yaml 动态生成 rustc-cfg 条件编译标志
//!
//! 对应 EB 模板：
//!   Mcal/EbPlugins/eclipse/plugins/Fls_THA6_AS440/generate_PB/include/Fls_Cfg.h
//!
//! 生成逻辑（完全对应模板中每个 [!IF "FlsGeneral/FlsXxx = 'true'"] 条件）：
//!
//! | YAML 字段                          | C 宏                            | rustc-cfg 标志                    |
//! |-----------------------------------|---------------------------------|-----------------------------------|
//! | FlsGeneral.FlsDevErrorDetect      | FLS_DEV_ERROR_DETECT            | fls_dev_error_detect              |
//! | FlsGeneral.FlsUseInterrupts       | FLS_USE_INTERRUPTS              | fls_use_interrupts                |
//! | FlsGeneral.FlsSafetyErrorDetect   | FLS_SAFETY_ENABLE               | fls_safety_enable                 |
//! | FlsGeneral.FlsBlankCheckApi       | FLS_BLANK_CHECK_API             | fls_blank_check_api               |
//! | FlsGeneral.FlsCancelApi           | FLS_CANCEL_API                  | fls_cancel_api                    |
//! | FlsGeneral.FlsSetModeApi          | FLS_SET_MODE_API                | fls_set_mode_api                  |
//! | FlsGeneral.FlsCompareApi          | FLS_COMPARE_API                 | fls_compare_api                   |
//! | FlsGeneral.FlsGetJobResultApi     | FLS_GET_JOB_RESULT_API          | fls_get_job_result_api            |
//! | FlsGeneral.FlsGetStatusApi        | FLS_GET_STATUS_API              | fls_get_status_api                |
//! | FlsGeneral.FlsVersionInfoApi      | FLS_VERSION_INFO_API            | fls_version_info_api              |
//! | FlsGeneral.FlsWriteVerification.. | FLS_ERASE_VERIFICATION_ENABLED  | fls_erase_verification_enabled    |
//! | FlsGeneral.FlsEraseVerification.. | FLS_WRITE_VERIFICATION_ENABLED  | fls_write_verification_enabled    |
//! | FlsGeneral.FlsTimeoutSupervision..| FLS_TIMEOUT_SUPERVISION_ENABLED | fls_timeout_supervision_enabled   |
//! | FlsGeneral.FlsDflashECCTrigger..  | FLS_DF_ECC_TRIGGER_BUS_ERROR_.. | fls_df_ecc_trigger_bus_error_mask |
//! | (扇区地址范围判断)                 | FLS_PFLASH_USED                 | fls_pflash_used                   |
//!
//! 注意：模板中 FLS_ERASE_VERIFICATION_ENABLED 读的是 FlsWriteVerificationEnabled（交叉），
//!       FLS_WRITE_VERIFICATION_ENABLED 读的是 FlsEraseVerificationEnabled，与字段名相反，
//!       此处保持与 C 模板一致的映射关系。

use std::path::PathBuf;

// ── YAML 路径（相对于 fls-driver/）────────────────────────────────────
const FLS_YAML: &str =
    "../../DemoWorkspace/EbProject/THA6206_LFBGA292_AS440/config/Fls.yaml";

// PFlash 虚拟地址范围（对应 EB ecu:get('Fls.PFlashVirtualBaseAddress/EndAddress')）
// 用于判断 FLS_PFLASH_USED：若有扇区起始地址落在此范围内，则 PFlash 被使用
const PFLASH_VIRTUAL_BASE: u64 = 0x9040_0000;
const PFLASH_VIRTUAL_END: u64  = 0x909F_FFFF;

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let yaml_path = PathBuf::from(&manifest_dir).join(FLS_YAML);

    // 告知 cargo：当 YAML 文件变化时重新运行 build.rs
    println!("cargo:rerun-if-changed={}", yaml_path.display());
    println!("cargo:rerun-if-changed=build.rs");

    let content = std::fs::read_to_string(&yaml_path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", yaml_path.display(), e));

    let yaml: serde_yaml::Value = serde_yaml::from_str(&content)
        .unwrap_or_else(|e| panic!("Cannot parse {}: {}", yaml_path.display(), e));

    let general = &yaml["FlsGeneral"];
    let config_set = &yaml["FlsConfigSet"];
    let published = &yaml["FlsPublishedInformation"];
    let common = &yaml["CommonPublishedInformation"];

    // ── 布尔开关（对应模板 [!IF "FlsGeneral/FlsXxx = 'true'"]）──────────

    // 对应：#define FLS_DEV_ERROR_DETECT [!IF "FlsGeneral/FlsDevErrorDetect = 'true'"]
    emit_bool_cfg(general, "FlsDevErrorDetect",           "fls_dev_error_detect");

    // 对应：#define FLS_USE_INTERRUPTS [!IF "FlsGeneral/FlsUseInterrupts = 'true'"]
    emit_bool_cfg(general, "FlsUseInterrupts",            "fls_use_interrupts");

    // 对应：#define FLS_SAFETY_ENABLE [!IF "FlsGeneral/FlsSafetyErrorDetect = 'true'"]
    emit_bool_cfg(general, "FlsSafetyErrorDetect",        "fls_safety_enable");

    // 对应：#define FLS_BLANK_CHECK_API [!IF "FlsGeneral/FlsBlankCheckApi = 'true'"]
    emit_bool_cfg(general, "FlsBlankCheckApi",            "fls_blank_check_api");

    // 对应：#define FLS_CANCEL_API [!IF "FlsGeneral/FlsCancelApi = 'true'"]
    emit_bool_cfg(general, "FlsCancelApi",                "fls_cancel_api");

    // 对应：#define FLS_SET_MODE_API [!IF "FlsGeneral/FlsSetModeApi = 'true'"]
    emit_bool_cfg(general, "FlsSetModeApi",               "fls_set_mode_api");

    // 对应：#define FLS_COMPARE_API [!IF "FlsGeneral/FlsCompareApi = 'true'"]
    emit_bool_cfg(general, "FlsCompareApi",               "fls_compare_api");

    // 对应：#define FLS_GET_JOB_RESULT_API [!IF "FlsGeneral/FlsGetJobResultApi = 'true'"]
    emit_bool_cfg(general, "FlsGetJobResultApi",          "fls_get_job_result_api");

    // 对应：#define FLS_GET_STATUS_API [!IF "FlsGeneral/FlsGetStatusApi = 'true'"]
    emit_bool_cfg(general, "FlsGetStatusApi",             "fls_get_status_api");

    // 对应：#define FLS_VERSION_INFO_API [!IF "FlsGeneral/FlsVersionInfoApi = 'true'"]
    emit_bool_cfg(general, "FlsVersionInfoApi",           "fls_version_info_api");

    // 对应：#define FLS_DF_ECC_TRIGGER_BUS_ERROR_MASK_ENABLE
    //       [!IF "FlsGeneral/FlsDflashECCTriggerBusErrorMaskEnable = 'true'"]
    emit_bool_cfg(general, "FlsDflashECCTriggerBusErrorMaskEnable",
                  "fls_df_ecc_trigger_bus_error_mask");

    // 对应模板（注意字段名与宏名交叉映射）：
    //   #define FLS_ERASE_VERIFICATION_ENABLED [!IF "FlsGeneral/FlsWriteVerificationEnabled"]
    //   #define FLS_WRITE_VERIFICATION_ENABLED [!IF "FlsGeneral/FlsEraseVerificationEnabled"]
    emit_bool_cfg(general, "FlsWriteVerificationEnabled", "fls_erase_verification_enabled");
    emit_bool_cfg(general, "FlsEraseVerificationEnabled", "fls_write_verification_enabled");

    // 对应：#define FLS_TIMEOUT_SUPERVISION_ENABLED
    //       [!IF "FlsGeneral/FlsTimeoutSupervisionEnabled"]
    emit_bool_cfg(general, "FlsTimeoutSupervisionEnabled","fls_timeout_supervision_enabled");

    // ── FLS_PFLASH_USED（扇区地址范围判断）────────────────────────────
    // 对应模板：
    //   [!LOOP "FlsSectorList/FlsSector/*"]
    //     [!IF "./FlsSectorStartaddress >= Fls.PFlashVirtualBaseAddress
    //           and < Fls.PFlashVirtualEndAddress"]
    //       Fls_IsPFlashUsed = true
    //   [!ENDLOOP]
    let pflash_used = detect_pflash_used(config_set);
    if pflash_used {
        println!("cargo:rustc-cfg=fls_pflash_used");
    }

    // ── 数值常量 → rustc-cfg env 变量（供 cfg.rs 用）─────────────────
    // 对应模板各 #define FLS_xxx_TOTAL_SIZE / BASE_ADDRESS / SECTOR_SIZE 等
    // 通过 cargo:rustc-env= 传递，在 cfg.rs 中用 env!() 读取
    emit_u32_env("FLS_BASE_ADDRESS",
        general["FlsBaseAddress"].as_u64().unwrap_or(0x9400_0000));
    emit_u32_env("FLS_TOTAL_SIZE",
        general["FlsTotalSize"].as_u64().unwrap_or(0x0008_0000));

    // 对应：FLS_ERASE_SECTOR_TIMEOUT_US = FlsPublishedInformation/FlsEraseTime
    emit_u64_env("FLS_ERASE_SECTOR_TIMEOUT_US",
        published["FlsEraseTime"].as_f64().unwrap_or(16000.0) as u64);

    // 对应：FLS_WRITE_PAGE_TIMEOUT_US = FlsPublishedInformation/FlsWriteTime
    emit_u64_env("FLS_WRITE_PAGE_TIMEOUT_US",
        published["FlsWriteTime"].as_f64().unwrap_or(1500.0) as u64);

    // 对应：FLS_ERASE_VALUE = FlsPublishedInformation/FlsErasedValue
    emit_u32_env("FLS_ERASE_VALUE",
        published["FlsErasedValue"].as_u64().unwrap_or(0xFF));

    // 对应：CommonPublishedInformation 版本字段
    emit_u32_env("FLS_CFG_VENDOR_ID",
        common["VendorId"].as_u64().unwrap_or(175));
    emit_u32_env("FLS_CFG_MODULE_ID",
        common["ModuleId"].as_u64().unwrap_or(92));
    emit_u32_env("FLS_CFG_SW_MAJOR_VERSION",
        common["SwMajorVersion"].as_u64().unwrap_or(1));
    emit_u32_env("FLS_CFG_SW_MINOR_VERSION",
        common["SwMinorVersion"].as_u64().unwrap_or(2));
    emit_u32_env("FLS_CFG_SW_PATCH_VERSION",
        common["SwPatchVersion"].as_u64().unwrap_or(0));
    emit_u32_env("FLS_CFG_AR_RELEASE_MAJOR_VERSION",
        common["ArReleaseMajorVersion"].as_u64().unwrap_or(4));
    emit_u32_env("FLS_CFG_AR_RELEASE_MINOR_VERSION",
        common["ArReleaseMinorVersion"].as_u64().unwrap_or(4));
    emit_u32_env("FLS_CFG_AR_RELEASE_REVISION_VERSION",
        common["ArReleaseRevisionVersion"].as_u64().unwrap_or(0));

    // FlsGeneral/FlsDriverIndex → FLS_INSTANCE_ID
    emit_u32_env("FLS_INSTANCE_ID",
        general["FlsDriverIndex"].as_u64().unwrap_or(0));

    // ── rustc-check-cfg：声明所有合法的自定义 cfg 名称 ──────────────────
    // Rust nightly 要求通过 check-cfg 声明，以消除 unexpected_cfg 警告
    for name in &[
        "fls_dev_error_detect",
        "fls_use_interrupts",
        "fls_safety_enable",
        "fls_blank_check_api",
        "fls_cancel_api",
        "fls_set_mode_api",
        "fls_compare_api",
        "fls_get_job_result_api",
        "fls_get_status_api",
        "fls_version_info_api",
        "fls_df_ecc_trigger_bus_error_mask",
        "fls_erase_verification_enabled",
        "fls_write_verification_enabled",
        "fls_timeout_supervision_enabled",
        "fls_pflash_used",
    ] {
        println!("cargo::rustc-check-cfg=cfg({})", name);
    }
}

// ── 辅助函数 ──────────────────────────────────────────────────────────

/// 读取 YAML 布尔字段，若为 true 则发出 cargo:rustc-cfg=<flag_name>。
/// 对应 EB 模板：[!IF "FlsGeneral/FlsXxx = 'true'"] STD_ON [!ELSE!] STD_OFF [!ENDIF!]
fn emit_bool_cfg(node: &serde_yaml::Value, yaml_key: &str, cfg_name: &str) {
    let enabled = node[yaml_key].as_bool().unwrap_or(false);
    if enabled {
        println!("cargo:rustc-cfg={}", cfg_name);
    }
}

/// 发出 cargo:rustc-env=KEY=VALUE（u32 数值）
fn emit_u32_env(key: &str, val: u64) {
    println!("cargo:rustc-env={}={}", key, val);
}

/// 发出 cargo:rustc-env=KEY=VALUE（u64 数值）
fn emit_u64_env(key: &str, val: u64) {
    println!("cargo:rustc-env={}={}", key, val);
}

/// 判断是否有扇区落入 PFlash 虚拟地址范围。
/// 对应 EB 模板：
///   [!LOOP "FlsSectorList/FlsSector/*"]
///     [!IF "./FlsSectorStartaddress >= PFlashVirtualBaseAddress
///           and < PFlashVirtualEndAddress"]
///       Fls_IsPFlashUsed = true
///   [!ENDLOOP]
fn detect_pflash_used(config_set: &serde_yaml::Value) -> bool {
    let sectors = &config_set["FlsSectorList"]["FlsSector"];
    if let Some(arr) = sectors.as_sequence() {
        for s in arr {
            if let Some(addr) = s["FlsSectorStartaddress"].as_u64() {
                if addr >= PFLASH_VIRTUAL_BASE && addr < PFLASH_VIRTUAL_END {
                    return true;
                }
            }
        }
    }
    false
}
