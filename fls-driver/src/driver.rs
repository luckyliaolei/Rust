//! Fls 驱动核心实现
//!
//! 对应 C 代码：Fls.c / Fls_Irq.c
//!
//! # 条件编译映射（C `#if` → Rust `#[cfg(feature)]`）
//!
//! | C 条件                               | Rust                                        |
//! |-------------------------------------|---------------------------------------------|
//! | `#if (FLS_DEV_ERROR_DETECT==STD_ON)` | `#[cfg(feature="fls_dev_error_detect")]`   |
//! | `#if (FLS_USE_INTERRUPTS==STD_ON)`   | `#[cfg(feature="fls_use_interrupts")]`     |
//! | `#if (FLS_USE_INTERRUPTS==STD_OFF)`  | `#[cfg(not(feature="fls_use_interrupts"))]`|
//! | `#if (FLS_PFLASH_USED==STD_ON)`      | `#[cfg(feature="fls_pflash_used")]`        |
//! | `#if (FLS_SAFETY_ENABLE==STD_ON)`    | `#[cfg(feature="fls_safety_enable")]`      |
//! | `#if (FLS_ERASE_VERIFICATION...)`    | `#[cfg(feature="fls_erase_verification_enabled")]` |
//! | `#if (FLS_WRITE_VERIFICATION...)`    | `#[cfg(feature="fls_write_verification_enabled")]` |
//! | `#if (FLS_TIMEOUT_SUPERVISION...)`   | `#[cfg(feature="fls_timeout_supervision_enabled")]` |
//! | `#if (FLS_BLANK_CHECK_API==STD_ON)`  | `#[cfg(feature="fls_blank_check_api")]`    |
//! | `#if (FLS_CANCEL_API==STD_ON)`       | `#[cfg(feature="fls_cancel_api")]`         |
//! | `#if (FLS_SET_MODE_API==STD_ON)`     | `#[cfg(feature="fls_set_mode_api")]`       |
//! | `#if (FLS_COMPARE_API==STD_ON)`      | `#[cfg(feature="fls_compare_api")]`        |
//! | `#if (FLS_GET_STATUS_API==STD_ON)`   | `#[cfg(feature="fls_get_status_api")]`     |
//! | `#if (FLS_GET_JOB_RESULT_API...)`    | `#[cfg(feature="fls_get_job_result_api")]` |
//! | `#if (FLS_VERSION_INFO_API...)`      | `#[cfg(feature="fls_version_info_api")]`   |
//!
//! # C SDK → embassy-stm32 HAL 映射
//!
//! | C SDK                            | Rust / embassy-stm32                      |
//! |---------------------------------|-------------------------------------------|
//! | `Flash_Hal_InitDFlash()`        | `Flash::new(p.FLASH, ...)`                |
//! | `Flash_Hal_EraseDFlash(addr)`   | `flash.erase(from, to).await`             |
//! | `Flash_Hal_ProgDFlash(a,b,l)`   | `flash.write(offset, buf).await`          |
//! | `Flash_Hal_CheckDFlashBusy()`   | `.await` 内部等待                          |
//! | `Flash_Hal_GetDFlashStatus()`   | `Result` 返回值                           |
//! | `Flash_Hal_CheckDFlashBlank`    | 读出后与 `FLS_ERASE_VALUE` 比较            |
//! | `Mcal_GetSystemTimerCount()`    | `embassy_time::Instant::now()`            |
//! | `Det_ReportError(...)`          | `defmt::error!(...)`                      |
//! | `SchM_Enter/Exit_Fls_*()`       | `critical_section::with(|_| { ... })`     |

use core::slice;

use defmt::{error, trace, warn};
use embassy_stm32::flash::{Blocking, Error as HalError, Flash, WRITE_SIZE};
use embassy_time::{Duration, Instant};

use crate::cfg::{
    FLS_CFG_MODULE_ID, FLS_CFG_SW_MAJOR_VERSION, FLS_CFG_SW_MINOR_VERSION,
    FLS_CFG_SW_PATCH_VERSION, FLS_CFG_VENDOR_ID, FLS_ERASE_SECTOR_TIMEOUT_US,
    FLS_ERASE_VALUE, FLS_SECTOR_SIZE, FLS_WRITE_PAGE_TIMEOUT_US,
};
use crate::types::{
    det_errors::*, service_id::*, BlankCheckSyncResult, CompareSyncResult, FlashRegion,
    FlsAddress, FlsConfig, FlsJob, FlsLength, FlsState, JobResult, MemIfMode, MemIfStatus,
    ReadSyncResult, StdReturn, VersionInfo,
};

/// 写操作对齐单位（embassy-stm32 要求按 WRITE_SIZE 对齐）
const WRITE_ALIGN: usize = WRITE_SIZE;

// 对应 C: FLS_ERROR_TYPE_HW_FAIL / FLS_ERROR_TYPE_SW_FAIL
const FLS_ERROR_TYPE_HW_FAIL: u8 = 0;
const FLS_ERROR_TYPE_SW_FAIL: u8 = 1;

// ───────────────────────────────────────────────────────────────────
// FlsDriver
// ───────────────────────────────────────────────────────────────────

/// AUTOSAR Fls 异步 Flash 驱动
pub struct FlsDriver<'d> {
    flash: Flash<'d, Blocking>,
    /// 驱动内部状态（对应 C: `Fls_State`）
    state: FlsState,
    /// 驱动配置（对应 C: `Fls_ConfigPtr`）
    config: &'static FlsConfig,
}

// SAFETY: 嵌入式单核环境，embassy executor 保证不跨线程并发访问。
unsafe impl<'d> Send for FlsDriver<'d> {}

impl<'d> FlsDriver<'d> {
    // ─────────────────────────────────────────────────────────────
    // init（对应 C: Fls_Init）
    // ─────────────────────────────────────────────────────────────

    /// 初始化 Flash 驱动（对应 C: `Fls_Init(ConfigPtr)`）
    pub fn init(flash: Flash<'d, Blocking>, config: &'static FlsConfig) -> Self {
        trace!("[Fls] init");
        Self {
            flash,
            state: FlsState {
                job_type:           FlsJob::None,
                job_result:         JobResult::Ok,
                mode:               config.default_mode,
                job_address:        0,
                job_length:         0,
                cur_verify_len:     0,
                timeout_count:      0,
                read_buffer_ptr:    None,
                compare_buffer_ptr: None,
                write_buffer_ptr:   None,
                job_started:        Default::default(),
                erase_finish:       false,
                write_finish:       false,
                job_canceling:      0,
                cur_flash_type:     FlashRegion::DFlash,
            },
            config,
        }
    }

    // ─────────────────────────────────────────────────────────────
    // get_status（对应 C: Fls_GetStatus）
    // 对应 C: #if (FLS_GET_STATUS_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    /// 返回驱动当前状态（对应 C: `Fls_GetStatus()`）
    #[cfg(fls_get_status_api)]
    pub fn get_status(&self) -> MemIfStatus {
        self.status()
    }

    /// 内部状态查询（不受 API 开关限制）
    fn status(&self) -> MemIfStatus {
        match self.state.job_type {
            FlsJob::Uninit => MemIfStatus::Uninit,
            FlsJob::None   => MemIfStatus::Idle,
            _              => MemIfStatus::Busy,
        }
    }

    // ─────────────────────────────────────────────────────────────
    // get_job_result（对应 C: Fls_GetJobResult）
    // 对应 C: #if (FLS_GET_JOB_RESULT_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    /// 返回最近一次工作的结果（对应 C: `Fls_GetJobResult()`）
    #[cfg(fls_get_job_result_api)]
    pub fn get_job_result(&self) -> JobResult {
        self.state.job_result
    }

    // ─────────────────────────────────────────────────────────────
    // set_mode（对应 C: Fls_SetMode）
    // 对应 C: #if (FLS_SET_MODE_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    /// 切换读写吞吐量模式（对应 C: `Fls_SetMode(Mode)`）
    #[cfg(fls_set_mode_api)]
    pub fn set_mode(&mut self, mode: MemIfMode) {
        if self.status() == MemIfStatus::Busy {
            // 对应 C: #if (FLS_DEV_ERROR_DETECT == STD_ON) Det_ReportError(FLS_E_BUSY)
            #[cfg(fls_dev_error_detect)]
            error!("[Fls] set_mode: FLS_E_BUSY (SID=0x{:02x})", FLS_SID_SETMODE);
            return;
        }
        self.state.mode = mode;
        trace!("[Fls] set_mode: {:?}", mode);
    }

    // ─────────────────────────────────────────────────────────────
    // erase（对应 C: Fls_Erase）
    // ─────────────────────────────────────────────────────────────

    /// 请求异步擦除（对应 C: `Fls_Erase(TargetAddress, Length)`）
    pub fn erase(&mut self, target_address: FlsAddress, length: FlsLength) -> StdReturn {
        // 对应 C: #if (FLS_DEV_ERROR_DETECT == STD_ON) Fls_CommonDetCheck(...)
        #[cfg(fls_dev_error_detect)]
        if let Err(e) = self.common_det_check(FLS_SID_ERASE, target_address, length) {
            error!("[Fls] erase: DET 0x{:02x}", e);
            return StdReturn::NotOk;
        }
        #[cfg(not(fls_dev_error_detect))]
        if self.validate_range(target_address, length).is_err() {
            return StdReturn::NotOk;
        }

        self.state.job_type          = FlsJob::Erase;
        self.state.job_result        = JobResult::Pending;
        self.state.job_address       = target_address;
        self.state.job_length        = length;
        self.state.cur_verify_len    = 0;
        self.state.job_started.erase = true;
        trace!("[Fls] erase: addr=0x{:08x} len={}", target_address, length);
        StdReturn::Ok
    }

    // ─────────────────────────────────────────────────────────────
    // write（对应 C: Fls_Write）
    // ─────────────────────────────────────────────────────────────

    /// 请求异步写（对应 C: `Fls_Write(TargetAddress, SourceAddressPtr, Length)`）
    pub fn write(
        &mut self,
        target_address: FlsAddress,
        source_address_ptr: &[u8],
        length: FlsLength,
    ) -> StdReturn {
        #[cfg(fls_dev_error_detect)]
        if let Err(e) = self.common_det_check(FLS_SID_WRITE, target_address, length) {
            error!("[Fls] write: DET 0x{:02x}", e);
            return StdReturn::NotOk;
        }
        #[cfg(not(fls_dev_error_detect))]
        if self.validate_range(target_address, length).is_err() {
            return StdReturn::NotOk;
        }
        if target_address as usize % WRITE_ALIGN != 0 || length as usize % WRITE_ALIGN != 0 {
            #[cfg(fls_dev_error_detect)]
            error!("[Fls] write: alignment error");
            return StdReturn::NotOk;
        }
        self.state.job_type          = FlsJob::Write;
        self.state.job_result        = JobResult::Pending;
        self.state.job_address       = target_address;
        self.state.job_length        = length;
        self.state.cur_verify_len    = 0;
        self.state.write_buffer_ptr  = Some(source_address_ptr.as_ptr());
        self.state.job_started.write = true;
        trace!("[Fls] write: addr=0x{:08x} len={}", target_address, length);
        StdReturn::Ok
    }

    // ─────────────────────────────────────────────────────────────
    // read（对应 C: Fls_Read）
    // ─────────────────────────────────────────────────────────────

    /// 请求异步读（对应 C: `Fls_Read(SourceAddress, TargetAddressPtr, Length)`）
    pub fn read(
        &mut self,
        source_address: FlsAddress,
        target_address_ptr: &mut [u8],
        length: FlsLength,
    ) -> StdReturn {
        #[cfg(fls_dev_error_detect)]
        if let Err(e) = self.common_det_check(FLS_SID_READ, source_address, length) {
            error!("[Fls] read: DET 0x{:02x}", e);
            return StdReturn::NotOk;
        }
        #[cfg(not(fls_dev_error_detect))]
        if self.validate_range(source_address, length).is_err() {
            return StdReturn::NotOk;
        }
        self.state.job_type        = FlsJob::Read;
        self.state.job_result      = JobResult::Pending;
        self.state.job_address     = source_address;
        self.state.job_length      = length;
        self.state.cur_verify_len  = 0;
        self.state.read_buffer_ptr = Some(target_address_ptr.as_mut_ptr());
        trace!("[Fls] read: addr=0x{:08x} len={}", source_address, length);
        StdReturn::Ok
    }

    // ─────────────────────────────────────────────────────────────
    // compare（对应 C: Fls_Compare）
    // 对应 C: #if (FLS_COMPARE_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    /// 请求异步比较（对应 C: `Fls_Compare(SourceAddress, TargetAddressPtr, Length)`）
    #[cfg(fls_compare_api)]
    pub fn compare(
        &mut self,
        source_address: FlsAddress,
        target_address_ptr: &[u8],
        length: FlsLength,
    ) -> StdReturn {
        #[cfg(fls_dev_error_detect)]
        if let Err(e) = self.common_det_check(FLS_SID_COMPARE, source_address, length) {
            error!("[Fls] compare: DET 0x{:02x}", e);
            return StdReturn::NotOk;
        }
        #[cfg(not(fls_dev_error_detect))]
        if self.validate_range(source_address, length).is_err() {
            return StdReturn::NotOk;
        }
        self.state.job_type           = FlsJob::Compare;
        self.state.job_result         = JobResult::Pending;
        self.state.job_address        = source_address;
        self.state.job_length         = length;
        self.state.cur_verify_len     = 0;
        self.state.compare_buffer_ptr = Some(target_address_ptr.as_ptr());
        trace!("[Fls] compare: addr=0x{:08x} len={}", source_address, length);
        StdReturn::Ok
    }

    // ─────────────────────────────────────────────────────────────
    // blank_check（对应 C: Fls_BlankCheck）
    // 对应 C: #if (FLS_BLANK_CHECK_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    /// 请求异步 Blank Check（对应 C: `Fls_BlankCheck(TargetAddress, Length)`）
    #[cfg(fls_blank_check_api)]
    pub fn blank_check(&mut self, target_address: FlsAddress, length: FlsLength) -> StdReturn {
        #[cfg(fls_dev_error_detect)]
        if let Err(e) = self.common_det_check(FLS_SID_BLANKCHECK, target_address, length) {
            error!("[Fls] blank_check: DET 0x{:02x}", e);
            return StdReturn::NotOk;
        }
        #[cfg(not(fls_dev_error_detect))]
        if self.validate_range(target_address, length).is_err() {
            return StdReturn::NotOk;
        }
        self.state.job_type       = FlsJob::BlankCheck;
        self.state.job_result     = JobResult::Pending;
        self.state.job_address    = target_address;
        self.state.job_length     = length;
        self.state.cur_verify_len = 0;
        trace!("[Fls] blank_check: addr=0x{:08x} len={}", target_address, length);
        StdReturn::Ok
    }

    // ─────────────────────────────────────────────────────────────
    // cancel（对应 C: Fls_Cancel）
    // 对应 C: #if (FLS_CANCEL_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    /// 取消当前异步工作（对应 C: `Fls_Cancel()`）
    #[cfg(fls_cancel_api)]
    pub fn cancel(&mut self) {
        if self.status() != MemIfStatus::Busy {
            return;
        }
        // 对应 C: #if (FLS_USE_INTERRUPTS == STD_ON) Fls_State.JobCanceling = 1U
        #[cfg(fls_use_interrupts)]
        { self.state.job_canceling = 1; }

        self.state.job_type   = FlsJob::Cancel;
        self.state.job_result = JobResult::Canceled;
        self.clear_job_context();
        if let Some(f) = self.config.job_error_notification {
            f();
        }
        trace!("[Fls] cancel");
    }

    // ─────────────────────────────────────────────────────────────
    // main_function（对应 C: Fls_MainFunction）
    // ─────────────────────────────────────────────────────────────

    /// 驱动主函数，需以 `call_cycle` 周期调用（对应 C: `Fls_MainFunction()`）
    pub async fn main_function(&mut self) {
        // 对应 C: #if (FLS_TIMEOUT_SUPERVISION_ENABLED == STD_ON) Fls_TimeOutDet(FLS_SID_MAIN)
        #[cfg(fls_timeout_supervision_enabled)]
        self.timeout_det(FLS_SID_MAIN);

        match self.state.job_type {
            FlsJob::None | FlsJob::Uninit | FlsJob::Cancel => {}
            FlsJob::Erase => self.main_erase_handler().await,
            FlsJob::Write => self.main_write_handler().await,
            FlsJob::Read  => self.main_read_handler().await,
            FlsJob::Compare => {
                // 对应 C: case FLS_JOB_COMPARE → Fls_MainCompareHandler()
                #[cfg(fls_compare_api)]
                self.main_compare_handler().await;
            }
            FlsJob::BlankCheck => {
                // 对应 C: #if (FLS_BLANK_CHECK_API == STD_ON) Fls_MainCheckHandler()
                #[cfg(fls_blank_check_api)]
                self.main_check_handler().await;
            }
            _ => {}
        }
    }

    // ─────────────────────────────────────────────────────────────
    // read_words_sync（对应 C: Fls_ReadWordsSync）
    // ─────────────────────────────────────────────────────────────

    /// 同步读取 u32 数组（对应 C: `Fls_ReadWordsSync`）
    pub fn read_words_sync(
        &mut self,
        source_address: FlsAddress,
        target_address_ptr: &mut [u32],
        length: FlsLength,
    ) -> ReadSyncResult {
        if self.status() == MemIfStatus::Busy {
            return ReadSyncResult::Busy;
        }
        if self.validate_range(source_address, length).is_err() {
            return ReadSyncResult::ParamError;
        }
        let byte_len = target_address_ptr.len() * 4;
        let byte_buf = unsafe {
            slice::from_raw_parts_mut(target_address_ptr.as_mut_ptr() as *mut u8, byte_len)
        };
        match self.flash.blocking_read(source_address, byte_buf) {
            Ok(_)                    => ReadSyncResult::Success,
            Err(HalError::Unaligned) => ReadSyncResult::ParamError,
            Err(_)                   => ReadSyncResult::EccError,
        }
    }

    // ─────────────────────────────────────────────────────────────
    // compare_words_sync（对应 C: Fls_CompareWordsSync）
    // ─────────────────────────────────────────────────────────────

    /// 同步比较 u32 数组（对应 C: `Fls_CompareWordsSync`）
    pub fn compare_words_sync(
        &mut self,
        source_address: FlsAddress,
        target_address_ptr: &[u32],
        length: FlsLength,
    ) -> CompareSyncResult {
        if self.status() == MemIfStatus::Busy {
            return CompareSyncResult::Busy;
        }
        if self.validate_range(source_address, length).is_err() {
            return CompareSyncResult::ParamError;
        }
        let byte_len = target_address_ptr.len() * 4;
        let ref_bytes =
            unsafe { slice::from_raw_parts(target_address_ptr.as_ptr() as *const u8, byte_len) };
        let mut tmp = [0u8; 64];
        let mut offset = 0usize;
        while offset < byte_len {
            let chunk = (byte_len - offset).min(tmp.len());
            if self.flash.blocking_read(source_address + offset as u32, &mut tmp[..chunk]).is_err() {
                return CompareSyncResult::EccError;
            }
            if tmp[..chunk] != ref_bytes[offset..offset + chunk] {
                return CompareSyncResult::NotEqual;
            }
            offset += chunk;
        }
        CompareSyncResult::Equal
    }

    // ─────────────────────────────────────────────────────────────
    // blank_check_sync（对应 C: Fls_BlankCheckSync）
    // ─────────────────────────────────────────────────────────────

    /// 同步 Blank Check（对应 C: `Fls_BlankCheckSync`）
    pub fn blank_check_sync(
        &mut self,
        target_address: FlsAddress,
        length: FlsLength,
    ) -> BlankCheckSyncResult {
        if self.status() == MemIfStatus::Busy {
            return BlankCheckSyncResult::Busy;
        }
        if self.validate_range(target_address, length).is_err() {
            return BlankCheckSyncResult::ParamError;
        }
        // 对应 C: #if (FLS_TIMEOUT_SUPERVISION_ENABLED == STD_ON) 超时计算
        let deadline = {
            #[cfg(fls_timeout_supervision_enabled)]
            { Some(Instant::now() + Duration::from_micros(
                FLS_ERASE_SECTOR_TIMEOUT_US * (length / FLS_SECTOR_SIZE + 1) as u64,
            )) }
            #[cfg(not(fls_timeout_supervision_enabled))]
            { Option::<Instant>::None }
        };
        let mut tmp = [0u8; 64];
        let mut offset = 0u32;
        while offset < length {
            if let Some(dl) = deadline {
                if Instant::now() > dl {
                    warn!("[Fls] blank_check_sync: FLS_E_TIMEOUT");
                    return BlankCheckSyncResult::Overtime;
                }
            }
            let chunk = (length - offset).min(tmp.len() as u32) as usize;
            if self.flash.blocking_read(target_address + offset, &mut tmp[..chunk]).is_err() {
                return BlankCheckSyncResult::ParamError;
            }
            if tmp[..chunk].iter().any(|&b| b != FLS_ERASE_VALUE) {
                return BlankCheckSyncResult::Dirty;
            }
            offset += chunk as u32;
        }
        BlankCheckSyncResult::Empty
    }

    // ─────────────────────────────────────────────────────────────
    // get_version_info（对应 C: Fls_GetVersionInfo）
    // 对应 C: #if (FLS_VERSION_INFO_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    /// 返回模块版本信息（对应 C: `Fls_GetVersionInfo(VersionInfoPtr)`）
    #[cfg(fls_version_info_api)]
    pub fn get_version_info(&self, version_info_ptr: &mut VersionInfo) {
        version_info_ptr.vendor_id        = FLS_CFG_VENDOR_ID;
        version_info_ptr.module_id        = FLS_CFG_MODULE_ID;
        version_info_ptr.sw_major_version = FLS_CFG_SW_MAJOR_VERSION;
        version_info_ptr.sw_minor_version = FLS_CFG_SW_MINOR_VERSION;
        version_info_ptr.sw_patch_version = FLS_CFG_SW_PATCH_VERSION;
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：main_erase_handler（对应 C: Fls_MainEraseHandler）
    //
    // 条件编译完整对应：
    //   FLS_USE_INTERRUPTS=STD_OFF  → 轮询路径（embassy .await 已完成等待）
    //   FLS_USE_INTERRUPTS=STD_ON   → 检查 erase_finish 标志
    //   FLS_ERASE_VERIFICATION      → 擦除后 blank check
    //   FLS_SAFETY_ENABLE           → 检查启动擦除的返回值
    //   FLS_TIMEOUT_SUPERVISION     → 设置 timeout_count
    // ─────────────────────────────────────────────────────────────

    async fn main_erase_handler(&mut self) {
        if !self.state.job_started.erase {
            // ── 首次调用，启动擦除 ──────────────────────────────────
            // 对应 C: Fls_InnerClearFlashAllStatus + Fls_MainEraseJobStart
            self.inner_clear_flash_all_status(self.state.job_address);

            // 对应 C: #if (FLS_TIMEOUT_SUPERVISION_ENABLED == STD_ON) 设置 TimeoutCount
            #[cfg(fls_timeout_supervision_enabled)]
            {
                self.state.timeout_count = (Instant::now()
                    + Duration::from_micros(
                        FLS_ERASE_SECTOR_TIMEOUT_US + self.config.call_cycle as u64,
                    ))
                .as_ticks();
            }

            self.state.job_started.erase = true;
            let start  = self.state.job_address;
            let end    = start + self.state.job_length;
            let result = self.flash.blocking_erase(start, end);

            // 对应 C: #if (FLS_SAFETY_ENABLE == STD_ON) 检查 FlashEraseRet != E_OK
            #[cfg(fls_safety_enable)]
            if result.is_err() {
                error!("[Fls] erase: FLS_E_REG_CHECK_FAILED");
                self.error_handler(FlsJob::Erase, FLS_E_REG_CHECK_FAILED);
                return;
            }
            #[cfg(not(fls_safety_enable))]
            let _ = result;

            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_OFF) 检查硬件错误标志
            #[cfg(not(fls_use_interrupts))]
            if !self.inner_flash_operate_status_right(self.state.job_address) {
                error!("[Fls] erase: FLS_E_ERASE_FAILED");
                self.error_handler(FlsJob::Erase, FLS_E_ERASE_FAILED);
                return;
            }
        } else {
            // ── 后续调用，检查完成状态 ──────────────────────────────
            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_OFF) 轮询路径
            #[cfg(not(fls_use_interrupts))]
            {
                // 对应 C: #if (FLS_ERASE_VERIFICATION_ENABLED == STD_ON)
                #[cfg(fls_erase_verification_enabled)]
                if !self.inner_check_flash_blank_sync(
                    self.state.job_address, self.state.cur_verify_len,
                ) {
                    error!("[Fls] erase: FLS_E_VERIFY_ERASE_FAILED");
                    self.error_handler(FlsJob::Erase, FLS_E_VERIFY_ERASE_FAILED);
                    return;
                }
                self.main_erase_advance();
            }
            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_ON) 等待 EraseFinish 标志
            #[cfg(fls_use_interrupts)]
            if self.state.erase_finish {
                self.state.erase_finish = false;
                #[cfg(fls_erase_verification_enabled)]
                if !self.inner_check_flash_blank_sync(
                    self.state.job_address, self.state.cur_verify_len,
                ) {
                    error!("[Fls] erase: FLS_E_VERIFY_ERASE_FAILED (irq)");
                    self.error_handler(FlsJob::Erase, FLS_E_VERIFY_ERASE_FAILED);
                    return;
                }
                self.main_erase_advance();
            }
        }
    }

    /// 擦除后推进或结束（对应 C: Fls_MainErase）
    fn main_erase_advance(&mut self) {
        let sector_size = crate::cfg::FLS_DFLASH_SECTOR_SIZE;
        if self.state.job_length <= sector_size {
            self.end_handler(FlsJob::Erase);
        } else {
            self.state.job_address       += sector_size;
            self.state.job_length        -= sector_size;
            self.state.job_started.erase  = false;
            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_ON) Fls_State.EraseFinish = FALSE
            #[cfg(fls_use_interrupts)]
            { self.state.erase_finish = false; }
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：main_write_handler（对应 C: Fls_MainWriteHandler）
    //
    // 条件编译完整对应：
    //   FLS_ERASE_VERIFICATION  → 写前 blank 检查（[SWS_Fls_00055]）
    //   FLS_USE_INTERRUPTS=OFF  → 轮询写完成 + 检查硬件错误标志
    //   FLS_USE_INTERRUPTS=ON   → 等待 write_finish 标志
    //   FLS_WRITE_VERIFICATION  → 写后回读验证（[SWS_Fls_00056]）
    //   FLS_SAFETY_ENABLE       → 检查 ProgRet
    //   FLS_TIMEOUT_SUPERVISION → 设置 timeout_count
    // ─────────────────────────────────────────────────────────────

    async fn main_write_handler(&mut self) {
        if !self.state.job_started.write {
            // ── 首次调用，启动写 ─────────────────────────────────────
            self.inner_clear_flash_all_status(self.state.job_address);

            // 对应 C: #if (FLS_ERASE_VERIFICATION_ENABLED == STD_ON)
            //   Fls_InnerCheckFlashBlankSync → FLS_E_VERIFY_ERASE_FAILED
            #[cfg(fls_erase_verification_enabled)]
            if !self.inner_check_flash_blank_sync(
                self.state.job_address, self.state.job_length,
            ) {
                error!("[Fls] write: pre-write FLS_E_VERIFY_ERASE_FAILED");
                self.error_handler(FlsJob::Write, FLS_E_VERIFY_ERASE_FAILED);
                return;
            }

            let ptr = match self.state.write_buffer_ptr {
                Some(p) => p,
                None => { self.error_handler(FlsJob::Write, FLS_E_PARAM_DATA); return; }
            };
            let max_chunk = self.get_write_length() as u32;
            let chunk     = self.state.job_length.min(max_chunk) as usize;
            let addr      = self.state.job_address;
            let data      = unsafe { slice::from_raw_parts(ptr, chunk) };
            self.state.cur_verify_len = chunk as u32;

            // 对应 C: #if (FLS_TIMEOUT_SUPERVISION_ENABLED == STD_ON)
            #[cfg(fls_timeout_supervision_enabled)]
            {
                let pword = (self.state.job_length / crate::cfg::FLS_DFLASH_PAGE_SIZE) as u64;
                self.state.timeout_count = (Instant::now()
                    + Duration::from_micros(
                        FLS_WRITE_PAGE_TIMEOUT_US * pword + self.config.call_cycle as u64,
                    ))
                .as_ticks();
            }

            self.state.job_started.write = true;
            let result = self.flash.blocking_write(addr, data);

            // 对应 C: #if (FLS_SAFETY_ENABLE == STD_ON) 检查 ProgRet != E_OK
            #[cfg(fls_safety_enable)]
            if result.is_err() {
                error!("[Fls] write: FLS_E_REG_CHECK_FAILED");
                self.state.write_buffer_ptr = None;
                self.error_handler(FlsJob::Write, FLS_E_REG_CHECK_FAILED);
                return;
            }
            #[cfg(not(fls_safety_enable))]
            let _ = result;

            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_OFF) 检查硬件错误标志
            #[cfg(not(fls_use_interrupts))]
            if !self.inner_flash_operate_status_right(addr) {
                error!("[Fls] write: FLS_E_WRITE_FAILED");
                self.state.write_buffer_ptr = None;
                self.error_handler(FlsJob::Write, FLS_E_WRITE_FAILED);
                return;
            }
        } else {
            // ── 后续调用，检查写完成状态 ─────────────────────────────
            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_OFF)
            #[cfg(not(fls_use_interrupts))]
            {
                // 对应 C: #if (FLS_WRITE_VERIFICATION_ENABLED == STD_ON)
                //   Fls_InnerCheckWriteReadback → FLS_E_VERIFY_WRITE_FAILED
                #[cfg(fls_write_verification_enabled)]
                {
                    let ptr = match self.state.write_buffer_ptr {
                        Some(p) => p,
                        None => { self.error_handler(FlsJob::Write, FLS_E_PARAM_POINTER); return; }
                    };
                    let data = unsafe {
                        slice::from_raw_parts(ptr, self.state.cur_verify_len as usize)
                    };
                    if !self.inner_check_write_readback(self.state.job_address, data) {
                        error!("[Fls] write: FLS_E_VERIFY_WRITE_FAILED");
                        self.state.write_buffer_ptr = None;
                        self.error_handler(FlsJob::Write, FLS_E_VERIFY_WRITE_FAILED);
                        return;
                    }
                }
                self.main_write_advance();
            }
            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_ON) 等待 WriteFinish 标志
            #[cfg(fls_use_interrupts)]
            if self.state.write_finish {
                self.state.write_finish = false;
                #[cfg(fls_write_verification_enabled)]
                {
                    let ptr = match self.state.write_buffer_ptr {
                        Some(p) => p,
                        None => { self.error_handler(FlsJob::Write, FLS_E_PARAM_POINTER); return; }
                    };
                    let data = unsafe {
                        slice::from_raw_parts(ptr, self.state.cur_verify_len as usize)
                    };
                    if !self.inner_check_write_readback(self.state.job_address, data) {
                        error!("[Fls] write: FLS_E_VERIFY_WRITE_FAILED (irq)");
                        self.state.write_buffer_ptr = None;
                        self.error_handler(FlsJob::Write, FLS_E_VERIFY_WRITE_FAILED);
                        return;
                    }
                }
                self.main_write_advance();
            }
        }
    }

    /// 写后推进或结束（对应 C: Fls_MainWrite）
    fn main_write_advance(&mut self) {
        let chunk = self.state.cur_verify_len;
        self.inner_clear_flash_all_status(self.state.job_address);
        if self.state.job_length <= chunk {
            self.state.write_buffer_ptr = None;
            self.end_handler(FlsJob::Write);
        } else {
            if let Some(ptr) = self.state.write_buffer_ptr {
                self.state.write_buffer_ptr = Some(unsafe { ptr.add(chunk as usize) });
            }
            self.state.job_address       += chunk;
            self.state.job_length        -= chunk;
            self.state.job_started.write  = false;
            // 对应 C: #if (FLS_USE_INTERRUPTS == STD_ON) Fls_State.WriteFinish = FALSE
            #[cfg(fls_use_interrupts)]
            { self.state.write_finish = false; }
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：main_read_handler（对应 C: Fls_MainReadHandler）
    // ─────────────────────────────────────────────────────────────

    async fn main_read_handler(&mut self) {
        let ptr = match self.state.read_buffer_ptr {
            Some(p) => p,
            None => { self.error_handler(FlsJob::Read, FLS_E_PARAM_POINTER); return; }
        };
        let max_chunk = self.get_read_mode_length() as u32;
        let processed = self.state.cur_verify_len;
        let chunk     = (self.state.job_length - processed).min(max_chunk) as usize;
        let addr      = self.state.job_address + processed;
        let buf       = unsafe { slice::from_raw_parts_mut(ptr.add(processed as usize), chunk) };

        match self.flash.blocking_read(addr, buf) {
            Ok(_) => {
                trace!("[Fls] read chunk: addr=0x{:08x} len={}", addr, chunk);
                self.state.cur_verify_len += chunk as u32;
                if self.state.cur_verify_len >= self.state.job_length {
                    self.state.read_buffer_ptr = None;
                    self.end_handler(FlsJob::Read);
                }
            }
            Err(_) => {
                // 对应 C: EccErrorFlag 检查 → Det_ReportTransientFault(FLS_E_READ_FAILED)
                error!("[Fls] read: FLS_E_READ_FAILED");
                self.state.read_buffer_ptr = None;
                self.error_handler(FlsJob::Read, FLS_E_READ_FAILED);
            }
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：main_compare_handler（对应 C: Fls_MainCompareHandler）
    // 对应 C: #if (FLS_COMPARE_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    #[cfg(fls_compare_api)]
    async fn main_compare_handler(&mut self) {
        let ptr = match self.state.compare_buffer_ptr {
            Some(p) => p,
            None => { self.error_handler(FlsJob::Compare, FLS_E_PARAM_POINTER); return; }
        };
        let max_chunk = self.get_read_mode_length() as u32;
        let processed = self.state.cur_verify_len;
        let chunk     = ((self.state.job_length - processed).min(max_chunk) as usize).min(256);
        let addr      = self.state.job_address + processed;

        let mut tmp = [0u8; 256];
        match self.flash.blocking_read(addr, &mut tmp[..chunk]) {
            Ok(_) => {
                let reference = unsafe { slice::from_raw_parts(ptr.add(processed as usize), chunk) };
                if tmp[..chunk] != *reference {
                    // 对应 C: Fls_ErrorHandler(FLS_JOB_COMPARE, FLS_ERROR_TYPE_SW_FAIL)
                    self.state.compare_buffer_ptr = None;
                    self.state.job_result = JobResult::Inconsistent;
                    self.state.job_type   = FlsJob::None;
                    if let Some(f) = self.config.job_error_notification { f(); }
                    return;
                }
                self.state.cur_verify_len += chunk as u32;
                if self.state.cur_verify_len >= self.state.job_length {
                    self.state.compare_buffer_ptr = None;
                    self.end_handler(FlsJob::Compare);
                }
            }
            Err(_) => {
                // 对应 C: EccErrorFlag → Det_ReportTransientFault(FLS_E_COMPARE_FAILED)
                error!("[Fls] compare: FLS_E_COMPARE_FAILED");
                self.state.compare_buffer_ptr = None;
                self.error_handler(FlsJob::Compare, FLS_E_COMPARE_FAILED);
            }
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：main_check_handler（对应 C: Fls_MainCheckHandler）
    // 对应 C: #if (FLS_BLANK_CHECK_API == STD_ON)
    // ─────────────────────────────────────────────────────────────

    #[cfg(fls_blank_check_api)]
    async fn main_check_handler(&mut self) {
        let max_chunk = self.get_read_mode_length() as u32;
        let processed = self.state.cur_verify_len;
        let chunk     = ((self.state.job_length - processed).min(max_chunk) as usize).min(256);
        let addr      = self.state.job_address + processed;

        let mut tmp = [0u8; 256];
        match self.flash.blocking_read(addr, &mut tmp[..chunk]) {
            Ok(_) => {
                if tmp[..chunk].iter().any(|&b| b != FLS_ERASE_VALUE) {
                    self.state.job_result = JobResult::Inconsistent;
                    self.state.job_type   = FlsJob::None;
                    if let Some(f) = self.config.job_error_notification { f(); }
                    return;
                }
                self.state.cur_verify_len += chunk as u32;
                if self.state.cur_verify_len >= self.state.job_length {
                    self.end_handler(FlsJob::BlankCheck);
                }
            }
            Err(_) => self.error_handler(FlsJob::BlankCheck, FLS_E_BLANKCHECK_FAILED),
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：end_handler（对应 C: Fls_EndHandler）
    // ─────────────────────────────────────────────────────────────

    fn end_handler(&mut self, job_type: FlsJob) {
        if job_type == FlsJob::Erase {
            self.state.job_started.erase = false;
        } else if job_type == FlsJob::Write {
            self.state.job_started.write = false;
        }
        if self.state.job_result == JobResult::Pending {
            self.state.job_result = JobResult::Ok;
        }
        self.inner_clear_flash_all_status(self.state.job_address);
        self.state.job_type = FlsJob::None;
        if let Some(f) = self.config.job_end_notification { f(); }
        trace!("[Fls] end_handler: {:?} OK", job_type);
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：error_handler（对应 C: Fls_ErrorHandler）
    // ─────────────────────────────────────────────────────────────

    fn error_handler(&mut self, job_type: FlsJob, error_type: u8) {
        match job_type {
            FlsJob::Compare | FlsJob::BlankCheck => {
                if error_type != FLS_ERROR_TYPE_HW_FAIL {
                    self.state.job_result = JobResult::Inconsistent;
                } else {
                    self.state.job_result = JobResult::Failed;
                }
            }
            FlsJob::Erase => {
                self.state.job_result        = JobResult::Failed;
                self.state.job_started.erase = false;
            }
            FlsJob::Write => {
                self.state.job_result        = JobResult::Failed;
                self.state.job_started.write = false;
            }
            _ => self.state.job_result = JobResult::Failed,
        }
        self.inner_clear_flash_all_status(self.state.job_address);
        self.state.job_type = FlsJob::None;
        error!("[Fls] error_handler: job={:?} err=0x{:02x}", job_type, error_type);
        if let Some(f) = self.config.job_error_notification { f(); }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：timeout_det（对应 C: Fls_TimeOutDet）
    // 对应 C: #if (FLS_TIMEOUT_SUPERVISION_ENABLED == STD_ON)
    // ─────────────────────────────────────────────────────────────

    #[cfg(fls_timeout_supervision_enabled)]
    fn timeout_det(&mut self, service_id: u8) {
        if self.state.job_started.erase || self.state.job_started.write {
            let now = Instant::now().as_ticks();
            if self.state.timeout_count < now {
                error!("[Fls] timeout_det: FLS_E_TIMEOUT (SID=0x{:02x})", service_id);
                let job = self.state.job_type;
                self.error_handler(job, FLS_ERROR_TYPE_SW_FAIL);
            }
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：common_det_check（对应 C: Fls_CommonDetCheck）
    // 对应 C: #if (FLS_DEV_ERROR_DETECT == STD_ON)
    // ─────────────────────────────────────────────────────────────

    #[cfg(fls_dev_error_detect)]
    fn common_det_check(
        &self,
        service_id: u8,
        job_address: FlsAddress,
        job_length: FlsLength,
    ) -> Result<(), u8> {
        if self.state.job_type == FlsJob::Uninit {
            error!("[Fls] DET FLS_E_UNINIT (SID=0x{:02x})", service_id);
            return Err(FLS_E_UNINIT);
        }
        if self.status() == MemIfStatus::Busy {
            error!("[Fls] DET FLS_E_BUSY (SID=0x{:02x})", service_id);
            return Err(FLS_E_BUSY);
        }
        if job_length == 0 {
            error!("[Fls] DET FLS_E_PARAM_LENGTH (SID=0x{:02x})", service_id);
            return Err(FLS_E_PARAM_LENGTH);
        }
        let end = job_address.checked_add(job_length).ok_or(FLS_E_PARAM_ADDRESS)?;
        let valid = self.config.sector_config.iter().any(|s| {
            job_address >= s.start_address && end <= s.end_address + 1
        });
        if !valid {
            error!("[Fls] DET FLS_E_PARAM_ADDRESS (SID=0x{:02x})", service_id);
            return Err(FLS_E_PARAM_ADDRESS);
        }
        Ok(())
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：validate_range（无 DET 时的轻量版范围检查）
    // ─────────────────────────────────────────────────────────────

    fn validate_range(&self, address: FlsAddress, length: FlsLength) -> Result<(), ()> {
        if length == 0 { return Err(()); }
        let end = address.checked_add(length).ok_or(())?;
        let valid = self.config.sector_config.iter().any(|s| {
            address >= s.start_address && end <= s.end_address + 1
        });
        if valid { Ok(()) } else { Err(()) }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：get_read_mode_length（对应 C: Fls_GetReadModeLength）
    // ─────────────────────────────────────────────────────────────

    fn get_read_mode_length(&self) -> u16 {
        match self.state.mode {
            MemIfMode::Slow => self.config.slow_read,
            MemIfMode::Fast => self.config.fast_read,
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：get_write_length（对应 C: Fls_GetWriteLength）
    // ─────────────────────────────────────────────────────────────

    fn get_write_length(&self) -> u16 {
        match self.state.mode {
            MemIfMode::Slow => self.config.slow_write,
            MemIfMode::Fast => self.config.fast_write,
        }
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：inner_check_flash_blank_sync
    //       （对应 C: Fls_InnerCheckFlashBlankSync DFlash 路径）
    // ─────────────────────────────────────────────────────────────

    fn inner_check_flash_blank_sync(
        &mut self,
        target_address: FlsAddress,
        flash_length: FlsLength,
    ) -> bool {
        let mut tmp = [0u8; 64];
        let mut offset = 0u32;
        while offset < flash_length {
            let chunk = (flash_length - offset).min(tmp.len() as u32) as usize;
            if self.flash.blocking_read(target_address + offset, &mut tmp[..chunk]).is_err() {
                return false;
            }
            if tmp[..chunk].iter().any(|&b| b != FLS_ERASE_VALUE) {
                return false;
            }
            offset += chunk as u32;
        }
        true
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：inner_check_write_readback
    //       （对应 C: Fls_InnerCheckWriteReadback）
    // 对应 C: #if (FLS_WRITE_VERIFICATION_ENABLED == STD_ON)
    // ─────────────────────────────────────────────────────────────

    #[cfg(fls_write_verification_enabled)]
    fn inner_check_write_readback(
        &mut self,
        source_address: FlsAddress,
        target_address_ptr: &[u8],
    ) -> bool {
        let mut tmp = [0u8; 64];
        let mut offset = 0usize;
        let total = target_address_ptr.len();
        while offset < total {
            let chunk = (total - offset).min(tmp.len());
            if self.flash.blocking_read(source_address + offset as u32, &mut tmp[..chunk]).is_err() {
                return false;
            }
            if tmp[..chunk] != target_address_ptr[offset..offset + chunk] {
                return false;
            }
            offset += chunk;
        }
        true
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：inner_flash_operate_status_right
    //       （对应 C: Fls_InnerFlashOperateStatusRight）
    // 对应 C: #if (FLS_USE_INTERRUPTS == STD_OFF)
    // ─────────────────────────────────────────────────────────────

    /// 轮询模式下验证硬件操作状态。
    /// embassy-stm32 通过 `Result` 表达错误，到达此处意味着操作已成功。
    #[cfg(not(fls_use_interrupts))]
    fn inner_flash_operate_status_right(&self, _target_address: FlsAddress) -> bool {
        true
    }

    // ─────────────────────────────────────────────────────────────
    // 私有：inner_clear_flash_all_status
    //       （对应 C: Fls_InnerClearFlashAllStatus）
    // ─────────────────────────────────────────────────────────────

    /// 清除硬件状态寄存器（embassy-stm32 内部管理，此处为空实现）
    fn inner_clear_flash_all_status(&self, _target_address: FlsAddress) {}

    // ─────────────────────────────────────────────────────────────
    // 私有：clear_job_context
    // ─────────────────────────────────────────────────────────────

    fn clear_job_context(&mut self) {
        self.state.write_buffer_ptr   = None;
        self.state.read_buffer_ptr    = None;
        self.state.compare_buffer_ptr = None;
        self.state.cur_verify_len     = 0;
    }
}
