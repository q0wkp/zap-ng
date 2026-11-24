// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed the Windows-specific log level and log directory; renamed the Warp and Zap names to ZapNG; added the limit on the total size of the log files.

use std::env;
use std::fs::{self, File};
use std::io::{IsTerminal, Write, copy};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::Result;
use chrono::Local;
use log::LevelFilter;
use zap_ng_core::channel::ChannelState;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::{LogConfig, LogDestination};

const MAX_FILES_IN_GUI_ROTATION: usize = 5;
const MAX_FILES_IN_CLI_ROTATION: usize = 10;
const CLI_LOG_SUBDIRECTORY: &str = "oz";
const TEMP_LOG_FILE_SUFFIX: &str = "old.temp";
/// The most files of one execution kept under a total size limit, however small the files.
const MAX_IN_SESSION_ROTATION: usize = 1024;

/// Runtime logging state, computed from `LogConfig` during initialization.
#[derive(Debug)]
struct LogState {
    /// Whether or not logs should be written to a file.
    use_logfile: bool,

    /// The directory that logs should be written to. This is set even if `use_logfile` is false,
    /// as we sometimes generate other log files.
    log_directory: PathBuf,

    /// The maximum number of backup log files to keep during rotation.
    max_rotation: usize,

    /// The disk space the rotated log files may take together, if limited.
    max_rotated_bytes: Option<u64>,
}

static LOG_STATE: OnceLock<LogState> = OnceLock::new();

/// Formats a log record to be output to the terminal.
fn format_for_terminal_output(
    buf: &mut env_logger::fmt::Formatter,
    record: &log::Record,
) -> std::io::Result<()> {
    let level = record.level();
    let mut level_style = buf.default_level_style(record.level());
    // Adjust colors to match what we're used to from simplelog.
    match &level {
        log::Level::Info => {
            level_style.set_color(env_logger::fmt::Color::Blue);
        }
        log::Level::Debug => {
            level_style.set_color(env_logger::fmt::Color::Green);
        }
        _ => {}
    }
    let level = level_style.value(format!("[{level}]"));

    let mut target_style = buf.style();
    let target = if cfg!(debug_assertions) {
        target_style.set_dimmed(true);
        target_style.value(format!("[{}] ", record.target()))
    } else {
        target_style.value(String::default())
    };

    let time = chrono::Local::now();
    writeln!(
        buf,
        "{} {level} {target}{}",
        time.format("%H:%M:%S%.3f"),
        record.args()
    )
}

/// Formats a log record to be output to a file.
fn format_for_file_output(
    buf: &mut env_logger::fmt::Formatter,
    record: &log::Record,
) -> std::io::Result<()> {
    let target = if cfg!(debug_assertions) {
        format!("[{}] ", record.target())
    } else {
        String::default()
    };

    writeln!(
        buf,
        "{} [{}] {}{}",
        buf.timestamp(),
        record.level(),
        target,
        record.args()
    )
}

/// Handles the crash recovery process being killed by removing the crash recovery process log file
/// (which is stored in a temp directory and only persisted if the crash recovery process actually
/// handled a crash in the parent process).
pub fn on_crash_recovery_process_killed() {
    let config = LOG_STATE.get().expect("Logging not initialized");
    if !config.use_logfile {
        return;
    }

    let _ = fs::remove_file(crash_recovery_process_log_file_path(&config.log_directory));
}

/// Handles the crash recovery process "recovering" from a parent crash by:
/// 1) Renaming the log file from the main process (which just panicked) to `zap-ng.log.old.temp`.
/// 2) Moving the crash recovery process log (which is located at `zap-ng.log.recovery`) to the usual
///    path zap-ng logs are located (log_directory/warp.log).
///    The temp log file (`zap-ng.log.old.temp`) will ultimately be rotated to `zap-ng.log.old.0` the next
///    time [`rotate_log_files`] is called (which will get called when the event loop starts and we
///    have access to the `AppContext`)
pub fn on_parent_process_crash() {
    let config = LOG_STATE.get().expect("Logging not initialized");
    if !config.use_logfile {
        return;
    }

    let main_log_path = main_process_log_file_path(&config.log_directory);
    let temp_path = temp_log_file_path(&config.log_directory);

    let _ = fs::rename(&main_log_path, temp_path);

    let _ = fs::rename(
        crash_recovery_process_log_file_path(&config.log_directory),
        main_log_path,
    );
}

/// Rotates the log and telemetry files, such that:
/// - Each file stores the logs of a single execution.
/// - The .old files store the previous executions, with larger suffixes indicating older executions.
pub async fn rotate_log_files() {
    let config = LOG_STATE.get().expect("Logging not initialized");
    if !config.use_logfile {
        return;
    }

    let max_rotation = config.max_rotation;

    if let Err(err) = rotate_files(&ChannelState::logfile_name(), max_rotation).await {
        log::error!("Failed to rotate log files: {err:?}");
    }

    if let Some(max_rotated_bytes) = config.max_rotated_bytes {
        prune_rotated_logs(
            &config.log_directory,
            &ChannelState::logfile_name(),
            max_rotated_bytes,
        );
    }
}

/// Deletes the oldest rotated log files, those of earlier executions included, until the rest
/// takes at most `max_rotated_bytes`. The active file is never deleted.
///
/// This runs while a log record is being written, so it must not log.
pub(crate) fn prune_rotated_logs(log_directory: &Path, logfile_name: &str, max_rotated_bytes: u64) {
    // Newest first.
    let Ok(files) = collect_log_paths_in(log_directory, logfile_name) else {
        return;
    };
    let active = log_directory.join(logfile_name);
    let mut kept_bytes = 0u64;
    for file in files.into_iter().filter(|file| *file != active) {
        let size = fs::metadata(&file)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        kept_bytes = kept_bytes.saturating_add(size);
        if kept_bytes > max_rotated_bytes {
            let _ = fs::remove_file(file);
        }
    }
}

pub async fn rotate_files(channel_file_name: &str, max_rotation: usize) -> Result<()> {
    let log_directory = match log_directory() {
        Ok(log_directory) => log_directory,
        Err(err) => {
            return Err(anyhow::anyhow!("Could not get log directory {err:?}"));
        }
    };

    // Delete the oldest log file (and any nested .in_session.M chunks that
    // belonged to that oldest startup-rotation slot).
    let largest_log_file_suffix = max_rotation.saturating_sub(1);
    let _ = fs::remove_file(
        log_directory.join(format!("{channel_file_name}.old.{largest_log_file_suffix}")),
    );
    remove_old_session_in_session_chunks(
        &log_directory,
        channel_file_name,
        largest_log_file_suffix,
    );

    // Rotate the .old.N startup-rotation slots, and along with each one any
    // nested `<name>.log.old.{N}.in_session.M` chunks left by the session
    // that produced the .old.N slot. Nested chunks shift with their parent
    // so they stay associated with the same logical session.
    for file_no in (0..largest_log_file_suffix).rev() {
        let old_file_path = log_directory.join(format!("{channel_file_name}.old.{file_no}"));
        let new_file_path = log_directory.join(format!("{channel_file_name}.old.{}", file_no + 1));
        let _ = fs::rename(old_file_path, new_file_path);

        shift_old_session_in_session_chunks(&log_directory, channel_file_name, file_no);
    }

    // Migrate the previous session's `<name>.log.in_session.M` files into
    // the `<name>.log.old.0.in_session.M` namespace, so the next session
    // opens with a clean `.in_session.*` window. The active log it produced
    // is renamed below from `.log.old.temp` to `.log.old.0`, so this naming
    // co-locates each old session's final state with its mid-session chunks.
    migrate_previous_session_in_session_chunks(&log_directory, channel_file_name);

    // Rename `zap-ng.log.old.temp` (the temporary file) to `zap-ng.log.old.0`.
    let temp_file_path = temp_log_file_path(&log_directory);

    let _ = fs::rename(
        temp_file_path,
        log_directory.join(format!("{channel_file_name}.old.0")),
    );

    Ok(())
}

/// Remove every `<channel_file_name>.old.{slot_index}.in_session.M` file.
/// Called when an entire `.old.{slot_index}` slot is being discarded so its
/// nested mid-session chunks are discarded alongside it.
fn remove_old_session_in_session_chunks(
    log_directory: &Path,
    channel_file_name: &str,
    slot_index: usize,
) {
    let prefix = format!("{channel_file_name}.old.{slot_index}.in_session.");
    let Ok(read_dir) = fs::read_dir(log_directory) else {
        return;
    };
    for entry in read_dir.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(rest) = name.strip_prefix(&prefix)
            && rest.parse::<usize>().is_ok()
        {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Rename `<channel_file_name>.old.{from}.in_session.M` files to
/// `<channel_file_name>.old.{from+1}.in_session.M`, shifting a previous
/// session's nested chunks one slot older alongside their parent `.old.N`.
fn shift_old_session_in_session_chunks(log_directory: &Path, channel_file_name: &str, from: usize) {
    let prefix = format!("{channel_file_name}.old.{from}.in_session.");
    let Ok(read_dir) = fs::read_dir(log_directory) else {
        return;
    };
    for entry in read_dir.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(rest) = name.strip_prefix(&prefix)
            && let Ok(chunk_index) = rest.parse::<usize>()
        {
            let new_path = log_directory.join(format!(
                "{channel_file_name}.old.{}.in_session.{chunk_index}",
                from + 1
            ));
            let _ = fs::rename(path, new_path);
        }
    }
}

/// Rename the previous session's `<channel_file_name>.in_session.M` files
/// into `<channel_file_name>.old.0.in_session.M`. Co-locates each old
/// session's mid-session chunks with the `.old.0` slot that holds its
/// final-state log, and frees the `.in_session.*` namespace for the new
/// session that just started.
fn migrate_previous_session_in_session_chunks(log_directory: &Path, channel_file_name: &str) {
    let prefix = format!("{channel_file_name}.in_session.");
    let Ok(read_dir) = fs::read_dir(log_directory) else {
        return;
    };
    for entry in read_dir.filter_map(Result::ok) {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(rest) = name.strip_prefix(&prefix)
            && let Ok(chunk_index) = rest.parse::<usize>()
        {
            let new_path = log_directory.join(format!(
                "{channel_file_name}.old.0.in_session.{chunk_index}"
            ));
            let _ = fs::rename(path, new_path);
        }
    }
}

/// Initializes the logger for the crash recovery process.
pub fn init_for_crash_recovery_process() -> Result<()> {
    init_internal(
        true,  /* is_from_crash_recovery_process */
        false, /* is_cli */
        None,  /* log_destination */
        None,  /* max_file_size_bytes — crash recovery uses its own short-lived log */
        None,  /* max_total_size_bytes */
    )
}

/// Initializes the global logger for the application.
/// If `config.log_destination` is `Some`, always use the specified destination regardless of
/// environment. If `config.is_cli` is true, logs are written to a separate "oz" subdirectory with
/// a higher rotation limit so that CLI invocations don't evict GUI application logs.
pub fn init(config: LogConfig) -> Result<()> {
    init_internal(
        false, /* is_from_crash_recovery_process */
        config.is_cli,
        config.log_destination,
        config.max_file_size_bytes,
        config.max_total_size_bytes,
    )
}

/// Return the path to the log file that is used within the crash recovery process.
/// We use a separate log file for the crash recovery process. If the crash
/// recovery process handles a crash, we'll move the crash recovery process log file to its usual
/// location at `log_directory/warp.log`.
fn crash_recovery_process_log_file_path(log_directory: impl AsRef<Path>) -> PathBuf {
    log_directory
        .as_ref()
        .join(format!("{}.recovery", ChannelState::logfile_name()))
}

/// Returns the path to the main process's log file.
fn main_process_log_file_path(log_directory: impl AsRef<Path>) -> PathBuf {
    log_directory.as_ref().join(&*ChannelState::logfile_name())
}

/// Returns the path to the current execution's main log file.
///
/// Note: logging must be initialized before calling this function, otherwise this will
/// return an error.
pub fn log_file_path() -> Result<PathBuf> {
    let dir = log_directory()?;
    Ok(main_process_log_file_path(&dir))
}

/// Collects paths to the current zap-ng instance's log file and any older
/// log files (up to 6 retained, all potentially useful for debugging).
///
/// Returned ordering is newest-first, grouped by session:
///
/// - The active `<name>.log` (current session's most recent writes).
/// - `<name>.log.in_session.N` files produced by mid-session size rotation
///   of the current session, sorted by index (`.in_session.0` is the most
///   recent rotation).
/// - For each previous-startup slot `K = 0..max_rotation`, in order:
///   `<name>.log.old.K` (that session's final-state log) immediately
///   followed by its `<name>.log.old.K.in_session.N` chunks, sorted by N.
fn current_and_rotated_log_paths() -> Result<Vec<PathBuf>> {
    let log_directory = log_directory()?;
    let logfile_name = ChannelState::logfile_name();
    collect_log_paths_in(&log_directory, &logfile_name)
}

/// Directory-scanning core of [`current_and_rotated_log_paths`], parameterized
/// for testability. See the parent docs for ordering semantics.
fn collect_log_paths_in(log_directory: &Path, logfile_name: &str) -> Result<Vec<PathBuf>> {
    let current_log_path = log_directory.join(logfile_name);
    let in_session_prefix = format!("{logfile_name}.in_session.");
    let old_prefix = format!("{logfile_name}.old.");

    // Current session's mid-session rotation slots: <name>.log.in_session.N.
    let mut current_in_session: Vec<(usize, PathBuf)> = Vec::new();
    // Previous-startup final logs: <name>.log.old.K.
    let mut old_logs: Vec<(usize, PathBuf)> = Vec::new();
    // Previous sessions' nested mid-session chunks: <name>.log.old.K.in_session.M.
    // Keyed by (K, M) so each K's chunks group together with their .old.K parent.
    let mut old_nested: Vec<(usize, usize, PathBuf)> = Vec::new();

    for entry in fs::read_dir(log_directory)?.filter_map(Result::ok) {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(suffix) = file_name.strip_prefix(&in_session_prefix) {
            if let Ok(index) = suffix.parse::<usize>() {
                current_in_session.push((index, path));
            }
        } else if let Some(suffix) = file_name.strip_prefix(&old_prefix) {
            // suffix can be either `K` (an old log) or `K.in_session.M`
            // (a previous session's nested mid-rotation chunk).
            if let Ok(index) = suffix.parse::<usize>() {
                old_logs.push((index, path));
            } else if let Some((slot_str, chunk_str)) = suffix.split_once(".in_session.")
                && let (Ok(slot), Ok(chunk)) =
                    (slot_str.parse::<usize>(), chunk_str.parse::<usize>())
            {
                old_nested.push((slot, chunk, path));
            }
        }
    }
    current_in_session.sort_by_key(|(index, _)| *index);
    old_logs.sort_by_key(|(index, _)| *index);
    old_nested.sort_by_key(|(slot, chunk, _)| (*slot, *chunk));

    let mut files = Vec::new();
    if current_log_path.is_file() {
        files.push(current_log_path);
    }
    files.extend(
        current_in_session
            .into_iter()
            .map(|(_, path)| path)
            .filter(|path| path.is_file()),
    );

    // Interleave each .old.K with its nested .old.K.in_session.M chunks so
    // a session's final state is immediately followed by that session's
    // mid-session chunks before the next-older session begins.
    let mut nested_iter = old_nested.into_iter().peekable();
    for (slot, old_path) in old_logs {
        if old_path.is_file() {
            files.push(old_path);
        }
        while let Some((nslot, _, _)) = nested_iter.peek() {
            if *nslot != slot {
                break;
            }
            let (_, _, npath) = nested_iter.next().expect("peek matched");
            if npath.is_file() {
                files.push(npath);
            }
        }
    }
    // Any nested chunks whose parent .old.K is missing on disk still get
    // included after their slot has been skipped above — they show up here
    // grouped by (slot, chunk) ordering since they were never paired.
    for (_, _, npath) in nested_iter {
        if npath.is_file() {
            files.push(npath);
        }
    }

    if files.is_empty() {
        return Err(anyhow::anyhow!(
            "No warp logs were found for {logfile_name}"
        ));
    }

    Ok(files)
}

/// 额外打包到日志 zip 的内容,由调用方收集后传入。
///
/// `zap_ng_logging` 本身只知道主日志文件;诊断摘要、其它子系统(如 MCP)的日志
/// 路径、自动更新日志等都由 `app` 层在收集后通过本结构体传入,避免本 crate
/// 反向依赖上层模块。
#[derive(Debug, Default)]
pub struct LogBundleExtras {
    /// 需要原样打包进 zip 的额外磁盘文件;不存在的文件会被静默跳过。
    pub extra_files: Vec<ExtraFile>,
    /// 直接以内存字符串形式写入 zip 的虚拟文件(如 `manifest.txt`)。
    pub inline_files: Vec<InlineFile>,
}

/// 额外打包的磁盘文件描述。
#[derive(Debug)]
pub struct ExtraFile {
    /// 真实磁盘路径。
    pub source_path: PathBuf,
    /// 在 zip 中保存为的相对路径(支持子目录,如 `mcp/<uuid>.log`)。
    pub entry_name: String,
}

/// 以内存内容写入 zip 的虚拟文件。
#[derive(Debug)]
pub struct InlineFile {
    /// 在 zip 中保存为的相对路径。
    pub entry_name: String,
    /// 文件内容(UTF-8)。
    pub contents: String,
}

/// 默认 zip 文件名(用于"导出到日志目录"流程,以及作为 save-file picker
/// 的默认文件名)。形如 `zap-ng-20260518-093000.zip`。
pub fn default_log_bundle_filename() -> String {
    let logfile_name = ChannelState::logfile_name();
    let logfile_stem = logfile_name.strip_suffix(".log").unwrap_or(&logfile_name);
    format!(
        "{logfile_stem}-{}.zip",
        Local::now().format("%Y%m%d-%H%M%S")
    )
}

/// 把调用方提供的 entry name 规范化为安全的 zip 内部相对路径,防御 path traversal:
/// - 反斜杠统一为 `/`;
/// - 拒绝绝对路径 / Windows 盘符;
/// - 剥离 `..` 父级组件以及连续的 `/` / `.`;
/// - 空串视为非法。
///
/// 返回 `None` 表示该 entry 应被跳过(调用方会 log::warn! 并 continue)。
fn sanitize_zip_entry_name(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    // 统一分隔符。
    let normalized = name.replace('\\', "/");

    // 检查 Windows 盘符,如 `C:/foo`。
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return None;
    }

    let mut parts: Vec<&str> = Vec::new();
    for segment in normalized.split('/') {
        match segment {
            "" | "." => continue, // 连续 `/` 或 `./`,丢弃。
            ".." => return None,  // 不允许跳出。
            other => parts.push(other),
        }
    }

    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

/// 实际把日志 + extras 写入指定 zip 输出路径的核心实现。
/// 公开的 `create_log_bundle_zip` 与 `write_log_bundle_zip_to` 都委托到这里。
fn write_log_bundle_zip_inner(zip_path: &Path, extras: &LogBundleExtras) -> Result<()> {
    let log_files = current_and_rotated_log_paths()?;

    let zip_file = File::create(zip_path)?;
    let mut zip_writer = ZipWriter::new(zip_file);
    let zip_options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // 主日志 + 轮转的旧日志,平铺到 zip 根目录。
    for log_file in log_files {
        let entry_name = log_file
            .file_name()
            .and_then(|file_name| file_name.to_str())
            .ok_or_else(|| anyhow::anyhow!("Invalid log file name: {}", log_file.display()))?;
        zip_writer.start_file(entry_name, zip_options)?;

        let mut source = File::open(&log_file)?;
        copy(&mut source, &mut zip_writer)?;
    }

    // 额外的磁盘文件:存在则打包,不存在/读取失败仅打印 warn,不影响主流程。
    for extra in &extras.extra_files {
        if !extra.source_path.is_file() {
            continue;
        }
        let source_display = extra.source_path.display();
        let Some(safe_entry) = sanitize_zip_entry_name(&extra.entry_name) else {
            let raw = &extra.entry_name;
            log::warn!("Skipping extra log file {source_display}: invalid zip entry name {raw:?}");
            continue;
        };
        match File::open(&extra.source_path) {
            Ok(mut source) => {
                if let Err(err) = zip_writer.start_file(&safe_entry, zip_options) {
                    log::warn!("Skipping extra log file {source_display} in bundle: {err}");
                    continue;
                }
                if let Err(err) = copy(&mut source, &mut zip_writer) {
                    log::warn!(
                        "Failed to write extra log file {source_display} into bundle: {err}"
                    );
                }
            }
            Err(err) => {
                log::warn!("Failed to open extra log file {source_display} for bundle: {err}");
            }
        }
    }

    // 内存内容 (`manifest.txt` 等):始终尝试写入。
    for inline in &extras.inline_files {
        let raw_name = &inline.entry_name;
        let Some(safe_entry) = sanitize_zip_entry_name(raw_name) else {
            log::warn!("Skipping inline entry: invalid zip entry name {raw_name:?}");
            continue;
        };
        if let Err(err) = zip_writer.start_file(&safe_entry, zip_options) {
            log::warn!("Failed to start inline entry {safe_entry} in bundle: {err}");
            continue;
        }
        if let Err(err) = zip_writer.write_all(inline.contents.as_bytes()) {
            log::warn!("Failed to write inline entry {safe_entry} into bundle: {err}");
        }
    }

    zip_writer.finish()?;
    Ok(())
}

/// Creates a timestamped zip archive containing the current log file
/// and any older logs for the active instance, written into the active
/// log directory. Returns the resulting zip path.
///
/// 用于"打包后在文件管理器中显示"的入口(Help 菜单 → View ZapNG Logs)。
///
/// `extras` 让调用方追加其它诊断产物(MCP 日志、自动更新日志、诊断摘要等);
/// 任何不存在或无法读取的额外文件都会被跳过并通过 `log::warn!` 记录,
/// 不会让整个导出失败。
pub fn create_log_bundle_zip(extras: LogBundleExtras) -> Result<PathBuf> {
    let log_directory = log_directory()?;
    let zip_path = log_directory.join(default_log_bundle_filename());
    if zip_path.exists() {
        let error_message = format!(
            "New log zip path conflicts with an existing zip: {}",
            zip_path.display()
        );
        return Err(anyhow::anyhow!("{error_message}"));
    }
    write_log_bundle_zip_inner(&zip_path, &extras)?;
    Ok(zip_path)
}

/// Writes a log bundle zip directly to `output_path` (overwriting if it
/// already exists, mirroring the save-file picker contract).
///
/// 用于"用户在保存对话框中选择路径"的入口(设置 → 关于 → 导出日志)。
/// 与 `create_log_bundle_zip` 共享相同的打包内容与失败容忍策略。
pub fn write_log_bundle_zip_to(
    output_path: impl AsRef<Path>,
    extras: LogBundleExtras,
) -> Result<()> {
    write_log_bundle_zip_inner(output_path.as_ref(), &extras)
}

fn temp_log_file_path(log_directory: impl AsRef<Path>) -> PathBuf {
    let channel_logfile_name = ChannelState::logfile_name();
    log_directory
        .as_ref()
        .join(format!("{channel_logfile_name}.{TEMP_LOG_FILE_SUFFIX}"))
}

fn init_internal(
    is_from_crash_recovery_process: bool,
    is_cli: bool,
    log_destination: Option<LogDestination>,
    max_file_size_bytes: Option<u64>,
    max_total_size_bytes: Option<u64>,
) -> Result<()> {
    /// Returns an empty file named `zap-ng.log` to log the current execution, and
    /// renames the previous execution's log to a temporary name.
    fn setup_log_files_for_current_execution(
        log_directory: &Path,
        is_from_crash_recovery_process: bool,
    ) -> Result<File> {
        fs::create_dir_all(log_directory)?;

        let main_log_path = if is_from_crash_recovery_process {
            // Use a temporary file for logs within the crash recovery process. We intentionally do
            // not rename the old main log file to `zap-ng.log.temp` like we do below because this
            // would result in us moving the log file of the parent process.
            crash_recovery_process_log_file_path(log_directory)
        } else {
            let main_log_path = main_process_log_file_path(log_directory);

            // Rename the old main log file to `zap-ng.log.temp`.
            // We rotate the log files later in the background to make fewer blocking calls.
            let _ = fs::rename(main_log_path.clone(), temp_log_file_path(log_directory));
            main_log_path
        };

        let main_log_file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(main_log_path)?;
        Ok(main_log_file)
    }

    let mut base_logger = env_logger::builder();

    base_logger.filter_level(LevelFilter::Info);

    // Only include `WARN` or higher logs for wgpu. By default, wgpu outputs logs at the `INFO`
    // level multiple times _per_ frame. See https://github.com/gfx-rs/wgpu/issues/3206.
    // Naga is overly noisy at `DEBUG`, so increase to `INFO`.
    base_logger
        .filter(Some("naga"), LevelFilter::Info)
        .filter(Some("wgpu_core"), LevelFilter::Warn)
        // Since we always pair an insertion with a deletion to avoid duplicate,
        // tantivy will log a lot of warnings for deleting a non-existing doc.
        .filter(Some("tantivy"), LevelFilter::Error)
        .filter(Some("wgpu_hal"), LevelFilter::Warn);
    base_logger.parse_default_env();

    let stdout_is_a_tty = std::io::stdout().is_terminal();
    let in_ci = env::var("CI").is_ok();
    let integration_test = env::var("WARP_INTEGRATION").is_ok();
    let use_logfile = match log_destination {
        Some(LogDestination::File) => true,
        Some(LogDestination::Stderr) => false,
        None => !stdout_is_a_tty && !in_ci && !integration_test,
    };

    let max_rotation = if is_cli {
        MAX_FILES_IN_CLI_ROTATION
    } else {
        MAX_FILES_IN_GUI_ROTATION
    };

    // The rotated files get what the total leaves once the active file is full.
    let max_file_size_bytes = max_file_size_bytes.filter(|size| *size > 0);
    let max_rotated_bytes = max_total_size_bytes
        .filter(|total| *total > 0)
        .map(|total| total.saturating_sub(max_file_size_bytes.unwrap_or(0)));
    // With a total, it alone decides how many of this execution's files stay: give the
    // writer as many slots as files of the configured size fit in it.
    let max_in_session_rotation = match (max_file_size_bytes, max_rotated_bytes) {
        (Some(file_size), Some(rotated)) => usize::try_from(rotated.div_ceil(file_size))
            .unwrap_or(MAX_IN_SESSION_ROTATION)
            .min(MAX_IN_SESSION_ROTATION),
        _ => max_rotation,
    };

    let mut log_directory = init_log_directory()?;
    if is_cli {
        log_directory = log_directory.join(CLI_LOG_SUBDIRECTORY);
    }
    if use_logfile {
        let file =
            setup_log_files_for_current_execution(&log_directory, is_from_crash_recovery_process)?;
        // Crash-recovery logs are short-lived (the file is renamed into place
        // by the parent on crash, and otherwise deleted on clean exit), so
        // skip in-session rotation for them — `max_file_size_bytes` only
        // applies to the main process's `zap-ng.log`.
        let target: Box<dyn std::io::Write + Send + 'static> = if is_from_crash_recovery_process {
            Box::new(file)
        } else {
            crate::rotation::wrap_for_rotation(
                file,
                &log_directory,
                &ChannelState::logfile_name(),
                max_file_size_bytes,
                max_in_session_rotation,
                max_rotated_bytes,
            )?
        };
        base_logger.target(env_logger::Target::Pipe(target));
        base_logger.format(format_for_file_output);
    } else {
        // Agent mode eval outputs are written to stdout but redirected to a file, so we don't want terminal styling.
        if cfg!(feature = "agent_mode_evals") {
            base_logger.write_style(env_logger::WriteStyle::Never);
        } else {
            base_logger.write_style(env_logger::WriteStyle::Always);
        }
        base_logger.format(format_for_terminal_output);
    }

    base_logger.init();

    // If we're logging to a file, initialize the `log_panics` crate, which
    // will install a panic hook that writes out panics using `log::error`.
    if use_logfile {
        log_panics::init();
    }

    LOG_STATE
        .set(LogState {
            use_logfile,
            log_directory,
            max_rotation,
            max_rotated_bytes,
        })
        .expect("Logging already initialized");
    // We can .expect here because .init would have already panicked if we initialized logging twice.

    Ok(())
}

pub fn log_directory() -> Result<std::path::PathBuf> {
    LOG_STATE
        .get()
        .map(|config| config.log_directory.clone())
        .ok_or_else(|| anyhow::anyhow!("Logging not initialized"))
}

fn init_log_directory() -> Result<std::path::PathBuf> {
    cfg_if::cfg_if! {
        if #[cfg(target_os = "macos")] {
            Ok(dirs::home_dir()
                .ok_or_else(|| {
                    anyhow::anyhow!("could not locate home directory in order to create a log file")
                })?
                .join("Library/Logs/"))
        } else if #[cfg(any(target_os = "linux", target_os = "freebsd"))] {
            Ok(zap_ng_core::paths::state_dir())
        } else {
            Err(anyhow::anyhow!("Have not configured file-based logging for the current platform!"))
        }
    }
}

/// Initializes the logger before running tests.
///
/// Additionally, we must not write anything to stdout in this function, as it
/// can interfere with test harnesses collecting the set of tests to run.  (This
/// is why we're not simply calling the init() function above.)
pub fn init_logging_for_unit_tests() {
    env_logger::builder()
        .is_test(true)
        .filter_level(LevelFilter::Info)
        .write_style(env_logger::WriteStyle::Always)
        .parse_default_env()
        .format(format_for_terminal_output)
        .init();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        File::create(&path).unwrap();
        path
    }

    #[test]
    fn collects_active_in_session_and_old_logs_in_expected_order() {
        let tmp = tempfile::tempdir().unwrap();
        let active = touch(tmp.path(), "zap-ng.log");
        let in_session_0 = touch(tmp.path(), "zap-ng.log.in_session.0");
        let in_session_1 = touch(tmp.path(), "zap-ng.log.in_session.1");
        let in_session_2 = touch(tmp.path(), "zap-ng.log.in_session.2");
        let old_0 = touch(tmp.path(), "zap-ng.log.old.0");
        let old_1 = touch(tmp.path(), "zap-ng.log.old.1");

        let paths = collect_log_paths_in(tmp.path(), "zap-ng.log").unwrap();

        assert_eq!(
            paths,
            vec![
                active,
                in_session_0,
                in_session_1,
                in_session_2,
                old_0,
                old_1
            ]
        );
    }

    #[test]
    fn includes_in_session_logs_even_when_no_active_or_old_logs_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let in_session_0 = touch(tmp.path(), "zap-ng.log.in_session.0");

        let paths = collect_log_paths_in(tmp.path(), "zap-ng.log").unwrap();

        assert_eq!(paths, vec![in_session_0]);
    }

    #[test]
    fn ignores_unrelated_files_and_malformed_suffixes() {
        let tmp = tempfile::tempdir().unwrap();
        let active = touch(tmp.path(), "zap-ng.log");
        touch(tmp.path(), "zap-ng.log.in_session.abc"); // not a number
        touch(tmp.path(), "zap-ng.log.in_session."); // empty suffix
        touch(tmp.path(), "zap-ng.log.old.xyz"); // not a number
        touch(tmp.path(), "other.log"); // unrelated
        touch(tmp.path(), "zap-ng.log.old.temp"); // matches old. prefix but non-numeric

        let paths = collect_log_paths_in(tmp.path(), "zap-ng.log").unwrap();

        assert_eq!(paths, vec![active]);
    }

    #[test]
    fn errors_when_directory_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let err = collect_log_paths_in(tmp.path(), "zap-ng.log").unwrap_err();
        assert!(err.to_string().contains("No warp logs were found"));
    }

    #[test]
    fn respects_channel_specific_logfile_name() {
        // Beta/preview channels use a different base name; make sure scanning
        // is gated on that name and doesn't pick up the wrong channel's files.
        let tmp = tempfile::tempdir().unwrap();
        let active = touch(tmp.path(), "zap-ng-preview.log");
        let in_session_0 = touch(tmp.path(), "zap-ng-preview.log.in_session.0");
        touch(tmp.path(), "zap-ng.log"); // different channel — must be ignored
        touch(tmp.path(), "zap-ng.log.in_session.0");

        let paths = collect_log_paths_in(tmp.path(), "zap-ng-preview.log").unwrap();

        assert_eq!(paths, vec![active, in_session_0]);
    }

    #[test]
    fn interleaves_old_logs_with_their_nested_in_session_chunks() {
        // Previous sessions' mid-rotation chunks are nested under their
        // parent .old.K slot; collection should output each .old.K
        // immediately followed by its .old.K.in_session.M chunks before
        // moving on to .old.{K+1}.
        let tmp = tempfile::tempdir().unwrap();
        let active = touch(tmp.path(), "zap-ng.log");
        let cur_in_session_0 = touch(tmp.path(), "zap-ng.log.in_session.0");
        let old_0 = touch(tmp.path(), "zap-ng.log.old.0");
        let old_0_chunk_0 = touch(tmp.path(), "zap-ng.log.old.0.in_session.0");
        let old_0_chunk_1 = touch(tmp.path(), "zap-ng.log.old.0.in_session.1");
        let old_1 = touch(tmp.path(), "zap-ng.log.old.1");
        let old_1_chunk_0 = touch(tmp.path(), "zap-ng.log.old.1.in_session.0");

        let paths = collect_log_paths_in(tmp.path(), "zap-ng.log").unwrap();

        assert_eq!(
            paths,
            vec![
                active,
                cur_in_session_0,
                old_0,
                old_0_chunk_0,
                old_0_chunk_1,
                old_1,
                old_1_chunk_0,
            ]
        );
    }

    #[test]
    fn nested_chunks_surface_even_when_parent_old_slot_is_missing() {
        // If a .old.K slot is missing from disk but its nested chunks
        // remain (e.g. truncated by manual cleanup), the chunks should
        // still be bundled rather than silently dropped.
        let tmp = tempfile::tempdir().unwrap();
        let active = touch(tmp.path(), "zap-ng.log");
        let orphan_chunk = touch(tmp.path(), "zap-ng.log.old.3.in_session.0");

        let paths = collect_log_paths_in(tmp.path(), "zap-ng.log").unwrap();

        assert_eq!(paths, vec![active, orphan_chunk]);
    }

    #[test]
    fn migrate_previous_session_renames_in_session_to_old_0_in_session() {
        // Mid-session chunks from the previous session belong with the
        // .old.0 slot that holds that session's final-state log.
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "zap-ng.log.in_session.0");
        touch(tmp.path(), "zap-ng.log.in_session.1");
        touch(tmp.path(), "zap-ng.log.in_session.2");

        migrate_previous_session_in_session_chunks(tmp.path(), "zap-ng.log");

        assert!(tmp.path().join("zap-ng.log.old.0.in_session.0").is_file());
        assert!(tmp.path().join("zap-ng.log.old.0.in_session.1").is_file());
        assert!(tmp.path().join("zap-ng.log.old.0.in_session.2").is_file());
        // Bare .in_session.* slots are free for the new session.
        assert!(!tmp.path().join("zap-ng.log.in_session.0").exists());
        assert!(!tmp.path().join("zap-ng.log.in_session.1").exists());
        assert!(!tmp.path().join("zap-ng.log.in_session.2").exists());
    }

    #[test]
    fn migrate_previous_session_is_a_noop_when_no_in_session_chunks_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let unrelated = touch(tmp.path(), "zap-ng.log");

        migrate_previous_session_in_session_chunks(tmp.path(), "zap-ng.log");

        // Active log untouched; no spurious .old.0.in_session.* files.
        assert!(unrelated.is_file());
        let any_nested = fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("zap-ng.log.old.0.in_session.")
            });
        assert!(!any_nested);
    }

    #[test]
    fn migrate_previous_session_ignores_malformed_in_session_filenames() {
        let tmp = tempfile::tempdir().unwrap();
        let real = touch(tmp.path(), "zap-ng.log.in_session.0");
        let bogus_a = touch(tmp.path(), "zap-ng.log.in_session.abc");
        let bogus_b = touch(tmp.path(), "zap-ng.log.in_session.");
        let unrelated = touch(tmp.path(), "zap-ng.log.in_session.0.weird"); // not a usize

        migrate_previous_session_in_session_chunks(tmp.path(), "zap-ng.log");

        assert!(!real.exists()); // moved
        assert!(tmp.path().join("zap-ng.log.old.0.in_session.0").is_file());
        // Malformed entries are left where they are.
        assert!(bogus_a.is_file());
        assert!(bogus_b.is_file());
        assert!(unrelated.is_file());
    }

    #[test]
    fn shift_nested_chunks_renames_old_n_in_session_to_old_n_plus_1() {
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "zap-ng.log.old.0.in_session.0");
        touch(tmp.path(), "zap-ng.log.old.0.in_session.1");

        shift_old_session_in_session_chunks(tmp.path(), "zap-ng.log", 0);

        assert!(tmp.path().join("zap-ng.log.old.1.in_session.0").is_file());
        assert!(tmp.path().join("zap-ng.log.old.1.in_session.1").is_file());
        assert!(!tmp.path().join("zap-ng.log.old.0.in_session.0").exists());
        assert!(!tmp.path().join("zap-ng.log.old.0.in_session.1").exists());
    }

    #[test]
    fn shift_nested_chunks_only_touches_the_requested_slot() {
        // Shifting slot 0 must not disturb slot 1's nested chunks.
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "zap-ng.log.old.0.in_session.0");
        let slot1_chunk = touch(tmp.path(), "zap-ng.log.old.1.in_session.0");

        shift_old_session_in_session_chunks(tmp.path(), "zap-ng.log", 0);

        assert!(tmp.path().join("zap-ng.log.old.1.in_session.0").is_file());
        assert_eq!(
            tmp.path().join("zap-ng.log.old.1.in_session.0"),
            slot1_chunk
        );
    }

    #[test]
    fn remove_nested_chunks_deletes_every_chunk_of_the_target_slot() {
        let tmp = tempfile::tempdir().unwrap();
        touch(tmp.path(), "zap-ng.log.old.4.in_session.0");
        touch(tmp.path(), "zap-ng.log.old.4.in_session.1");
        let survivor = touch(tmp.path(), "zap-ng.log.old.3.in_session.0");

        remove_old_session_in_session_chunks(tmp.path(), "zap-ng.log", 4);

        assert!(!tmp.path().join("zap-ng.log.old.4.in_session.0").exists());
        assert!(!tmp.path().join("zap-ng.log.old.4.in_session.1").exists());
        // Other slots' chunks are untouched.
        assert!(survivor.is_file());
    }

    fn write(dir: &Path, name: &str, len: usize) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, vec![b'x'; len]).unwrap();
        path
    }

    #[test]
    fn prune_deletes_the_oldest_files_beyond_the_total() {
        let tmp = tempfile::tempdir().unwrap();
        let active = write(tmp.path(), "zap-ng.log", 1000);
        let in_session_0 = write(tmp.path(), "zap-ng.log.in_session.0", 40);
        let in_session_1 = write(tmp.path(), "zap-ng.log.in_session.1", 40);
        let old_0 = write(tmp.path(), "zap-ng.log.old.0", 40);
        let old_0_chunk = write(tmp.path(), "zap-ng.log.old.0.in_session.0", 40);
        let old_1 = write(tmp.path(), "zap-ng.log.old.1", 40);

        prune_rotated_logs(tmp.path(), "zap-ng.log", 100);

        // The active file doesn't count and stays; the two newest rotated files fit.
        assert!(active.is_file());
        assert!(in_session_0.is_file());
        assert!(in_session_1.is_file());
        assert!(!old_0.exists());
        assert!(!old_0_chunk.exists());
        assert!(!old_1.exists());
    }

    #[test]
    fn prune_keeps_everything_within_the_total() {
        let tmp = tempfile::tempdir().unwrap();
        let in_session_0 = write(tmp.path(), "zap-ng.log.in_session.0", 40);
        let old_0 = write(tmp.path(), "zap-ng.log.old.0", 60);
        let other = write(tmp.path(), "zap-ng-preview.log.old.0", 500);

        prune_rotated_logs(tmp.path(), "zap-ng.log", 100);

        assert!(in_session_0.is_file());
        assert!(old_0.is_file());
        assert!(other.is_file());
    }

    #[test]
    fn prune_deletes_every_file_older_than_one_over_the_total() {
        let tmp = tempfile::tempdir().unwrap();
        let in_session_0 = write(tmp.path(), "zap-ng.log.in_session.0", 40);
        let old_0 = write(tmp.path(), "zap-ng.log.old.0", 500);
        let old_1 = write(tmp.path(), "zap-ng.log.old.1", 10);

        prune_rotated_logs(tmp.path(), "zap-ng.log", 100);

        // A small file older than a deleted one goes too: the kept files are a run of the newest.
        assert!(in_session_0.is_file());
        assert!(!old_0.exists());
        assert!(!old_1.exists());
    }
}
