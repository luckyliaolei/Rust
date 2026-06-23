//! Flash 驱动演示入口
//!
//! 所有 API 调用处均标注对应的 C 条件编译开关。
//! cfg 标志由 build.rs 从 Fls.yaml 动态生成，不再使用 Cargo features。

#![no_std]
#![no_main]

use defmt::info;
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_stm32::flash::Flash;
use embassy_stm32::{init, Config};
use embassy_time::{Duration, Timer};
use panic_probe as _;

use fls_driver::driver::FlsDriver;
use fls_driver::pbcfg::{FLS_CONFIG_SET, FLS_VERSION_INFO};
use fls_driver::types::{JobResult, MemIfMode};

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = init(Config::default());
    info!("=== Fls Driver Demo (THA6206_LFBGA292) ===");

    // ── init ───────────────────────────────────────────────────────
    // 对应 C: Fls_Init(&Fls_ConfigSet[0])
    let flash = Flash::new_blocking(p.FLASH);
    let mut fls = FlsDriver::init(flash, &FLS_CONFIG_SET[0]);

    // ── get_status（#if FLS_GET_STATUS_API == STD_ON）────────────────
    #[cfg(fls_get_status_api)]
    info!("status = {:?}", fls.get_status());

    // ── get_version_info（#if FLS_VERSION_INFO_API == STD_ON）────────
    let ver = FLS_VERSION_INFO;
    info!(
        "version: vendor={} module={} sw={}.{}.{}",
        ver.vendor_id, ver.module_id,
        ver.sw_major_version, ver.sw_minor_version, ver.sw_patch_version
    );

    // ── set_mode（#if FLS_SET_MODE_API == STD_ON）────────────────────
    #[cfg(fls_set_mode_api)]
    fls.set_mode(MemIfMode::Fast);

    // ── erase ──────────────────────────────────────────────────────
    let erase_addr: u32 = 0x0000_0000;
    let erase_len: u32  = 8192;
    let ret = fls.erase(erase_addr, erase_len);
    info!("erase request: addr=0x{:08x} len={} ret={:?}", erase_addr, erase_len, ret);

    loop {
        fls.main_function().await;
        #[cfg(fls_get_job_result_api)]
        match fls.get_job_result() {
            JobResult::Pending => {}
            r => { info!("erase result: {:?}", r); break; }
        }
        Timer::after(Duration::from_micros(10)).await;
    }

    // ── write ──────────────────────────────────────────────────────
    let write_buf: [u8; 16] = [
        0xDE, 0xAD, 0xBE, 0xEF, 0x12, 0x34, 0x56, 0x78,
        0x9A, 0xBC, 0xDE, 0xF0, 0x11, 0x22, 0x33, 0x44,
    ];
    let ret = fls.write(erase_addr, &write_buf, write_buf.len() as u32);
    info!("write request: ret={:?}", ret);

    loop {
        fls.main_function().await;
        #[cfg(fls_get_job_result_api)]
        match fls.get_job_result() {
            JobResult::Pending => {}
            r => { info!("write result: {:?}", r); break; }
        }
        Timer::after(Duration::from_micros(10)).await;
    }

    // ── read ───────────────────────────────────────────────────────
    let mut read_buf = [0u8; 16];
    let read_len = read_buf.len() as u32;
    let ret = fls.read(erase_addr, &mut read_buf, read_len);
    info!("read request: ret={:?}", ret);

    loop {
        fls.main_function().await;
        #[cfg(fls_get_job_result_api)]
        match fls.get_job_result() {
            JobResult::Pending => {}
            r => { info!("read result: {:?} data={:02x}", r, read_buf); break; }
        }
        Timer::after(Duration::from_micros(10)).await;
    }

    // ── compare（#if FLS_COMPARE_API == STD_ON）──────────────────────
    #[cfg(fls_compare_api)]
    {
        let ret = fls.compare(erase_addr, &write_buf, write_buf.len() as u32);
        info!("compare request: ret={:?}", ret);
        loop {
            fls.main_function().await;
            #[cfg(fls_get_job_result_api)]
            match fls.get_job_result() {
                JobResult::Pending => {}
                r => { info!("compare result: {:?}", r); break; }
            }
            Timer::after(Duration::from_micros(10)).await;
        }
    }

    // ── blank_check（#if FLS_BLANK_CHECK_API == STD_ON）──────────────
    #[cfg(fls_blank_check_api)]
    {
        let ret = fls.blank_check(8192, 8192);
        info!("blank_check request: ret={:?}", ret);
        loop {
            fls.main_function().await;
            #[cfg(fls_get_job_result_api)]
            match fls.get_job_result() {
                JobResult::Pending => {}
                r => { info!("blank_check result: {:?}", r); break; }
            }
            Timer::after(Duration::from_micros(10)).await;
        }
        let bc = fls.blank_check_sync(8192, 8192);
        info!("blank_check_sync result: {:?}", bc);
    }

    // ── cancel（#if FLS_CANCEL_API == STD_ON）────────────────────────
    #[cfg(fls_cancel_api)]
    {
        fls.erase(0, 8192);
        fls.cancel();
        #[cfg(fls_get_job_result_api)]
        info!("cancel: job_result={:?}", fls.get_job_result());
    }

    info!("=== demo finished ===");
    loop {
        Timer::after(Duration::from_secs(1)).await;
    }
}
