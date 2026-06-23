//! Fls 驱动类型定义
//!
//! 对应 C 代码：Fls_GeneralTypes.h / Fls.h

// ───────────────────────────────────────────────────────────────────
// 基础类型别名
// ───────────────────────────────────────────────────────────────────

/// 闪存地址类型（对应 C: `Fls_AddressType`）
pub type FlsAddress = u32;

/// 数据长度类型（对应 C: `Fls_LengthType`）
pub type FlsLength = u32;

/// 通知回调函数类型（对应 C: `Fls_NotifFunctionPtrType`）
pub type NotifyFn = fn();

// ───────────────────────────────────────────────────────────────────
// MemIf 类型（对应 C: MemIf_Types.h）
// ───────────────────────────────────────────────────────────────────

/// 驱动工作模式（对应 C: `MemIf_ModeType`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum MemIfMode {
    /// MEMIF_MODE_SLOW
    Slow,
    /// MEMIF_MODE_FAST
    Fast,
}

/// 驱动状态（对应 C: `MemIf_StatusType`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum MemIfStatus {
    /// MEMIF_UNINIT
    Uninit,
    /// MEMIF_IDLE
    Idle,
    /// MEMIF_BUSY
    Busy,
    /// MEMIF_BUSY_INTERNAL
    BusyInternal,
}

/// 工作结果（对应 C: `MemIf_JobResultType`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum JobResult {
    /// MEMIF_JOB_OK
    Ok,
    /// MEMIF_JOB_FAILED
    Failed,
    /// MEMIF_JOB_PENDING
    Pending,
    /// MEMIF_JOB_CANCELED
    Canceled,
    /// MEMIF_BLOCK_INCONSISTENT
    Inconsistent,
    /// MEMIF_BLOCK_INVALID
    Invalid,
}

// ───────────────────────────────────────────────────────────────────
// 标准返回值（对应 C: `Std_ReturnType`）
// ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum StdReturn {
    /// E_OK
    Ok,
    /// E_NOT_OK
    NotOk,
}

// ───────────────────────────────────────────────────────────────────
// 工作类型（对应 C: `Fls_JobType`）
// ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum FlsJob {
    /// FLS_JOB_UNINIT
    Uninit,
    /// FLS_JOB_NONE
    None,
    /// FLS_JOB_WRITE
    Write,
    /// FLS_JOB_ERASE
    Erase,
    /// FLS_JOB_READ
    Read,
    /// FLS_JOB_COMPARE
    Compare,
    /// FLS_JOB_BLANKCHECK
    BlankCheck,
    /// FLS_JOB_READSYNC
    ReadSync,
    /// FLS_JOB_CANCEL
    Cancel,
    /// FLS_JOB_COMPARESYNC
    CompareSync,
    /// FLS_JOB_BLANKCHECKSYNC
    BlankCheckSync,
}

// ───────────────────────────────────────────────────────────────────
// Flash 区域类型（对应 C: `Fls_OptFlashType`）
// ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashRegion {
    /// FLS_DFLASH_REGION
    DFlash = 0,
    /// FLS_PFLASH_REGION
    PFlash = 1,
}

// ───────────────────────────────────────────────────────────────────
// 工作启动标记（对应 C: `Fls_JobStartType`）
// ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Default)]
pub struct JobStarted {
    pub write: bool,
    pub erase: bool,
}

// ───────────────────────────────────────────────────────────────────
// 驱动内部状态（对应 C: `Fls_StateType`）
// ───────────────────────────────────────────────────────────────────

pub(crate) struct FlsState {
    /// 超时计数（对应 C: `TimeoutCount`）
    pub timeout_count: u64,
    /// 当前工作地址（对应 C: `JobAddress`）
    pub job_address: FlsAddress,
    /// 当前工作长度（对应 C: `JobLength`）
    pub job_length: FlsLength,
    /// 读操作目标缓冲区指针（对应 C: `ReadBufferPtr`）
    pub read_buffer_ptr: Option<*mut u8>,
    /// 比较操作参考数据指针（对应 C: `CompareBufferPtr`）
    pub compare_buffer_ptr: Option<*const u8>,
    /// 写操作源数据指针（对应 C: `WriteBufferPtr`）
    pub write_buffer_ptr: Option<*const u8>,
    /// 当前工作类型（对应 C: `JobType`）
    pub job_type: FlsJob,
    /// 工作结果（对应 C: `JobResult`）
    pub job_result: JobResult,
    /// 工作模式（对应 C: `Mode`）
    pub mode: MemIfMode,
    /// 工作启动标记（对应 C: `JobStarted`）
    pub job_started: JobStarted,
    /// 已处理字节数游标（对应 C: `CurVerifyLen`）
    pub cur_verify_len: FlsLength,
    /// 擦除完成标记，仅在 fls_use_interrupts 启用时有效（对应 C: `EraseFinish`）
    #[cfg_attr(not(fls_use_interrupts), allow(dead_code))]
    pub erase_finish: bool,
    /// 写完成标记，仅在 fls_use_interrupts 启用时有效（对应 C: `WriteFinish`）
    #[cfg_attr(not(fls_use_interrupts), allow(dead_code))]
    pub write_finish: bool,
    /// 取消标记，仅在 fls_use_interrupts 启用时有效（对应 C: `JobCanceling`）
    #[cfg_attr(not(fls_use_interrupts), allow(dead_code))]
    pub job_canceling: u8,
    /// 当前操作的 Flash 区域（对应 C: `CurFlashType`，暂由 HAL 隐式确定）
    #[allow(dead_code)]
    pub cur_flash_type: FlashRegion,
}

impl FlsState {
    #[allow(dead_code)]
    pub const fn uninit() -> Self {
        Self {
            timeout_count:      0,
            job_address:        0,
            job_length:         0,
            read_buffer_ptr:    None,
            compare_buffer_ptr: None,
            write_buffer_ptr:   None,
            job_type:           FlsJob::Uninit,
            job_result:         JobResult::Ok,
            mode:               MemIfMode::Slow,
            job_started:        JobStarted { write: false, erase: false },
            cur_verify_len:     0,
            erase_finish:       false,
            write_finish:       false,
            job_canceling:      0,
            cur_flash_type:     FlashRegion::DFlash,
        }
    }
}

// ───────────────────────────────────────────────────────────────────
// 扇区配置（对应 C: `Fls_SectorConfigType`）
// ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
pub struct SectorConfig {
    /// 扇区起始地址（对应 C: `FlsSectorStartAddress`）
    pub start_address: FlsAddress,
    /// 扇区大小（对应 C: `FlsSectorSize`）
    pub sector_size: u32,
    /// 页大小（对应 C: `FlsSectorPageSize`）
    pub page_size: u32,
    /// 扇区结束地址（对应 C: `FlsSectorEndAddress`）
    pub end_address: FlsAddress,
}

// ───────────────────────────────────────────────────────────────────
// 模块配置（对应 C: `Fls_ConfigType`）
// ───────────────────────────────────────────────────────────────────

pub struct FlsConfig {
    /// Fast 模式每周期最大读取字节数（对应 C: `FlsFastRead`）
    pub fast_read: u16,
    /// Slow 模式每周期最大读取字节数（对应 C: `FlsSlowRead`）
    pub slow_read: u16,
    /// Fast 模式每周期最大写入字节数（对应 C: `FlsFastWrite`）
    pub fast_write: u16,
    /// Slow 模式每周期最大写入字节数（对应 C: `FlsSlowWrite`）
    pub slow_write: u16,
    /// 工作完成回调（对应 C: `FlsJobEndNotificationPtr`）
    pub job_end_notification: Option<NotifyFn>,
    /// 工作错误回调（对应 C: `FlsJobErrorNotificationPtr`）
    pub job_error_notification: Option<NotifyFn>,
    /// 主函数调用周期（μs，对应 C: `FlsCallCycle`）
    pub call_cycle: u32,
    /// 默认工作模式（对应 C: `FlsDefaultMode`）
    pub default_mode: MemIfMode,
    /// 扇区配置表（对应 C: `FlsSectorConfigPtr`）
    pub sector_config: &'static [SectorConfig],
    /// 扇区数量（对应 C: `FlsNumberOfSectors`）
    pub number_of_sectors: u16,
}

// ───────────────────────────────────────────────────────────────────
// 版本信息（对应 C: `Std_VersionInfoType`）
// ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Default)]
pub struct VersionInfo {
    pub vendor_id: u16,
    pub module_id: u16,
    pub sw_major_version: u8,
    pub sw_minor_version: u8,
    pub sw_patch_version: u8,
}

// ───────────────────────────────────────────────────────────────────
// 同步操作返回值
// ───────────────────────────────────────────────────────────────────

/// Fls_ReadWordsSync 返回值（对应 C: FLS_READ_xxx 宏）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadSyncResult {
    /// FLS_READ_SUCCESS
    Success   = 0x00,
    /// FLS_READ_BUSY
    Busy      = 0x07,
    /// FLS_READ_ECC
    EccError  = 0x08,
    /// FLS_READ_PARAM_ERR
    ParamError = 0x09,
}

/// Fls_CompareWordsSync 返回值（对应 C: FLS_COMPARE_xxx 宏）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareSyncResult {
    /// FLS_COMPARE_EQUAL
    Equal      = 0x00,
    /// FLS_COMPARE_NOT_EQUAL
    NotEqual   = 0x01,
    /// FLS_COMPARE_BUSY
    Busy       = 0x07,
    /// FLS_COMPARE_ECC
    EccError   = 0x08,
    /// FLS_COMPARE_PARAM_ERR
    ParamError = 0x09,
}

/// Fls_BlankCheckSync 返回值（对应 C: FLS_BLANKCHECK_xxx 宏）
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum BlankCheckSyncResult {
    /// FLS_BLANKCHECK_EMPTY
    Empty      = 0x00,
    /// FLS_BLANKCHECK_DIRTY
    Dirty      = 0x01,
    /// FLS_BLANKCHECK_OVERTIME
    Overtime   = 0x06,
    /// FLS_BLANKCHECK_BUSY
    Busy       = 0x07,
    /// FLS_BLANKCHECK_PARAM_ERR
    ParamError = 0x09,
}

// ───────────────────────────────────────────────────────────────────
// DET 错误码（对应 C: FLS_E_xxx 宏）
// ───────────────────────────────────────────────────────────────────

pub mod det_errors {
    pub const FLS_E_ERASE_FAILED: u8           = 0x01;
    pub const FLS_E_WRITE_FAILED: u8           = 0x02;
    pub const FLS_E_READ_FAILED: u8            = 0x03;
    pub const FLS_E_COMPARE_FAILED: u8         = 0x04;
    pub const FLS_E_UNEXPECTED_FLASH_ID: u8    = 0x05;
    pub const FLS_E_BLANKCHECK_FAILED: u8      = 0x20;
    pub const FLS_E_VERIFY_ERASE_FAILED: u8    = 0x07;
    pub const FLS_E_VERIFY_WRITE_FAILED: u8    = 0x08;
    pub const FLS_E_TIMEOUT: u8                = 0x09;
    pub const FLS_E_REG_CHECK_FAILED: u8       = 0xF0;
    pub const FLS_E_PARAM_CONFIG: u8           = 0x01;
    pub const FLS_E_PARAM_ADDRESS: u8          = 0x02;
    pub const FLS_E_PARAM_LENGTH: u8           = 0x03;
    pub const FLS_E_PARAM_DATA: u8             = 0x04;
    pub const FLS_E_UNINIT: u8                 = 0x05;
    pub const FLS_E_BUSY: u8                   = 0x06;
    pub const FLS_E_PARAM_POINTER: u8          = 0x0A;
    pub const FLS_E_INTC_TRIGGER_EXCEPTION: u8 = 0xE1;
    pub const FLS_E_INIT_FAILED: u8            = 0xE2;
    pub const FLS_E_CORE_NOT_CONFIGURED: u8    = 0xE0;
}

// ───────────────────────────────────────────────────────────────────
// API Service ID（对应 C: FLS_SID_xxx 宏）
// ───────────────────────────────────────────────────────────────────

pub mod service_id {
    pub const FLS_SID_INIT: u8            = 0x00;
    pub const FLS_SID_ERASE: u8           = 0x01;
    pub const FLS_SID_WRITE: u8           = 0x02;
    pub const FLS_SID_CANCEL: u8          = 0x03;
    pub const FLS_SID_GETSTATUS: u8       = 0x04;
    pub const FLS_SID_GETJOBRESULT: u8    = 0x05;
    pub const FLS_SID_MAIN: u8            = 0x06;
    pub const FLS_SID_READ: u8            = 0x07;
    pub const FLS_SID_COMPARE: u8         = 0x08;
    pub const FLS_SID_SETMODE: u8         = 0x09;
    pub const FLS_SID_BLANKCHECK: u8      = 0x0A;
    pub const FLS_SID_GETVERSIONINFO: u8  = 0x10;
    pub const FLS_SID_INTERRUPT: u8       = 0xE1;
    pub const FLS_SID_READSYNC: u8        = 0xE2;
    pub const FLS_SID_COMPARESYNC: u8     = 0xE3;
    pub const FLS_SID_BLANKCHECKSYNC: u8  = 0xE4;
}
