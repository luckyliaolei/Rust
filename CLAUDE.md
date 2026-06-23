# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 项目概述

本项目是将 THA6xxx MCU 的 AUTOSAR MCAL `Fls`（Flash Driver）模块从 C 移植到 Rust 的 embassy 异步驱动，目标芯片为 **STM32H743VI**（Cortex-M7，`thumbv7em-none-eabihf`），使用 **embassy-stm32** Flash HAL 替代原 C 代码中的 `Flash_Hal_xxx` SDK 调用。

## 构建命令

```bash
# 编译（默认 dev profile，交叉编译到 thumbv7em-none-eabihf）
cargo build

# 编译 release（尺寸优化）
cargo build --release

# 代码检查
cargo clippy

# 格式化
cargo fmt

# 检查但不生成产物（最快的语法检查方式）
cargo check
```

> 工具链固定为 **nightly**，由 `rust-toolchain.toml` 自动选择，无需手动指定。
> 目标三元组由 `.cargo/config.toml` 自动指定，无需 `--target` 参数。

## 刷写与调试

本项目使用 `defmt` + RTT 进行日志输出，需配合 probe-rs 工具链使用：

```bash
# 安装 probe-rs
cargo install probe-rs-tools

# 刷写并监控 RTT 日志
cargo run                   # 若 .cargo/config.toml 中配置了 runner
# 或直接
probe-rs run --chip STM32H743VI target/thumbv7em-none-eabihf/debug/fls-driver
```

## 代码架构

```
src/
├── lib.rs      # crate 根，re-export driver / types 两个模块
├── types.rs    # 所有公开类型（枚举、配置结构、状态结构）
├── driver.rs   # FlsDriver 核心实现（所有 async 操作）
└── main.rs     # embassy 演示入口（Fls_Init → Erase → Write → Read 调用序列）
```

### 核心设计

**`FlsDriver<'d>`**（`driver.rs`）持有 embassy-stm32 `Flash<'d>` 外设句柄和内部状态 `FlsState`，将 AUTOSAR Fls 的两阶段异步模型（请求 API + `Fls_MainFunction` 轮询）映射为 Rust 的 `async fn main_function()`：

- **请求阶段**：`erase()` / `write()` / `read()` / `compare()` / `blank_check()` — 同步函数，只设置状态机，不阻塞
- **执行阶段**：`main_function().await` — 按 Mode（Slow/Fast）决定的 chunk 大小分批推进，每次 `.await` 让出调度器

**C SDK → Rust HAL 映射**（见 `driver.rs` 模块文档注释）：

| C | Rust |
|---|------|
| `Flash_Hal_EraseDFlash(addr)` | `flash.erase(from, to).await` |
| `Flash_Hal_ProgDFlash(addr, buf, len)` | `flash.write(offset, buf).await` |
| `Flash_Hal_CheckDFlashBusy()` | `.await` 内部等待，无需手动轮询 |
| `Flash_Hal_CheckDFlashBlankSync()` | 读回后逐字节与 `0xFF` 比较 |
| `Mcal_GetSystemTimerCount()` | `embassy_time::Instant::now()` |
| `Det_ReportError()` | `defmt::error!()` |
| `SchM_Enter/Exit_Fls_*()` | `critical_section::with()` |

### 写对齐约束

embassy-stm32 Flash HAL 要求写地址和长度均按 `WRITE_SIZE`（8 字节）对齐。`write()` 在请求阶段会检查并返回 `FlsError::InvalidAddress` / `InvalidLength`，调用方须保证缓冲区满足此约束。

### 静态配置

`FlsConfig` 必须为 `'static`（`main.rs` 中用 `static FLS_CONFIG`），`sectors` 字段指向 `&'static [SectorConfig]`，扇区参数来自 `Fls.xdm` 配置文件（起始地址、扇区大小、页大小）。

### 适配其他 STM32 型号

修改 `Cargo.toml` 中 `embassy-stm32` 的 feature 为目标型号（如 `stm32f429zi`），`WRITE_SIZE` 和 Flash 分区结构会自动调整，`SectorConfig` 中的 `page_size` / `sector_size` 需同步更新。
