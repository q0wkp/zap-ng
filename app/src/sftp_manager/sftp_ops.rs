// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; connected through the system's ssh, started for an SSH profile, in place of an SSH library.

//! SFTP 操作封装层
//!
//! 将 zap_ng_sftp 协议层 API 封装为 UI 层可直接使用的高级操作。
//! author: logic
//! date: 2026-05-26

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use command::blocking::Command;
use instant::Instant;
use zap_ng_sftp::SubsystemSftp as Sftp;
use zap_ng_sftp::types::OpenOptions;

use super::types::{FileEntry, FileEntryType};

/// SFTP 操作错误
#[derive(Debug)]
pub enum SftpOpsError {
    /// 连接错误
    Connection(String),
    /// 操作错误
    Operation(String),
    /// 本地 IO 错误
    LocalIo(String),
    /// 未找到凭据
    NoCredentials(String),
    /// 传输已取消
    Cancelled,
}

/// `Display` 保持稳定的英文形式,给 log / `anyhow` 链使用 —— 日志不随 UI 语言变化,
/// 便于跨 locale 检索。面向用户的文案走 [`SftpOpsError::localized`]。
impl std::fmt::Display for SftpOpsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SftpOpsError::Connection(msg) => write!(f, "Connection error: {msg}"),
            SftpOpsError::Operation(msg) => write!(f, "Operation error: {msg}"),
            SftpOpsError::LocalIo(msg) => write!(f, "Local IO error: {msg}"),
            SftpOpsError::NoCredentials(msg) => write!(f, "Credentials not found: {msg}"),
            SftpOpsError::Cancelled => write!(f, "Transfer cancelled"),
        }
    }
}

impl SftpOpsError {
    /// 按当前 UI locale 渲染错误文案。toast / 连接状态等用户可见位置一律用这个,
    /// 不要用 `to_string()`(那是英文 log 形式)。
    ///
    /// 内层 `msg` 由底层 `zap_ng_sftp` 协议层拼出,仍是英文;此处本地化的是错误类别前缀。
    pub fn localized(&self) -> String {
        match self {
            SftpOpsError::Connection(msg) => {
                crate::t!("sftp-ops-error-connection", detail = msg.clone())
            }
            SftpOpsError::Operation(msg) => {
                crate::t!("sftp-ops-error-operation", detail = msg.clone())
            }
            SftpOpsError::LocalIo(msg) => {
                crate::t!("sftp-ops-error-local-io", detail = msg.clone())
            }
            SftpOpsError::NoCredentials(msg) => {
                crate::t!("sftp-ops-error-no-credentials", detail = msg.clone())
            }
            SftpOpsError::Cancelled => crate::t!("sftp-ops-error-cancelled"),
        }
    }

    /// The reason alone, on one line, for a place that already says which operation failed:
    /// the server's or the system's words without the kind of error in front, and of what
    /// ssh said, its last line, which names why it gave up.
    pub fn reason(&self) -> String {
        let said = match self {
            SftpOpsError::Connection(msg) => msg.lines().rev().find(|line| !line.trim().is_empty()),
            SftpOpsError::Operation(msg)
            | SftpOpsError::LocalIo(msg)
            | SftpOpsError::NoCredentials(msg) => msg.lines().find(|line| !line.trim().is_empty()),
            SftpOpsError::Cancelled => None,
        };
        match said {
            Some(line) => line.trim().to_string(),
            None => self.localized(),
        }
    }
}

impl From<zap_ng_sftp::SftpError> for SftpOpsError {
    fn from(e: zap_ng_sftp::SftpError) -> Self {
        SftpOpsError::Operation(e.to_string())
    }
}

impl From<std::io::Error> for SftpOpsError {
    fn from(e: std::io::Error) -> Self {
        SftpOpsError::LocalIo(e.to_string())
    }
}

/// 进度回调类型
pub type ProgressCallback = Box<dyn Fn(u64, u64) + Send>;

/// What starts the ssh process that carries an SFTP session: the arguments of `ssh`, ending in
/// the request for the SFTP subsystem, and the variables to set for it, by which ssh puts its
/// questions to ZapNG's dialogs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SftpLaunch {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// How long ssh is given to end by itself once its session is no longer used.
const LEAVES_WITHIN: Duration = Duration::from_secs(2);

/// How long ssh's error output is waited for once ssh has ended.
const ERRORS_WITHIN: Duration = Duration::from_millis(500);

/// The ssh process that carries an SFTP session. ssh connects, checks the host key and logs in
/// as it does for a terminal session, asking through ZapNG's dialogs; the file transfer is
/// spoken over its input and output. Dropping it ends the process.
pub struct SshProcess {
    child: Arc<Mutex<Child>>,
    streams: Mutex<Option<(ChildStdout, ChildStdin)>>,
    /// What ssh has written to its error output so far.
    errors: Arc<Mutex<Vec<u8>>>,
    /// Set once the error output has been read to its end.
    errors_read: Arc<AtomicBool>,
}

impl SshProcess {
    /// Starts ssh. Returns as soon as the process runs: connecting and logging in go on
    /// until [`Self::open_sftp`] returns.
    pub fn spawn(launch: &SftpLaunch) -> Result<Arc<Self>, SftpOpsError> {
        let mut child = Command::new("ssh")
            .args(&launch.args)
            .envs(launch.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                SftpOpsError::Connection(format!("ssh could not be started: {error}"))
            })?;
        let streams = child.stdout.take().zip(child.stdin.take());
        let errors = Arc::new(Mutex::new(Vec::new()));
        let errors_read = Arc::new(AtomicBool::new(false));
        if let Some(mut stderr) = child.stderr.take() {
            let errors = errors.clone();
            let errors_read = errors_read.clone();
            let reader = std::thread::Builder::new()
                .name("sftp-ssh-errors".into())
                .spawn(move || {
                    let mut chunk = [0u8; 1024];
                    // Read to the end: ssh may go through the user's ControlMaster, which
                    // prints "bad ext data" into the user's terminal for what it can no
                    // longer hand over.
                    loop {
                        match stderr.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(count) => {
                                if let Ok(mut errors) = errors.lock() {
                                    errors.extend_from_slice(&chunk[..count]);
                                }
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                    errors_read.store(true, Ordering::SeqCst);
                });
            if let Err(error) = reader {
                log::warn!("sftp: ssh's errors are not read: {error}");
            }
        }
        Ok(Arc::new(Self {
            child: Arc::new(Mutex::new(child)),
            streams: Mutex::new(streams),
            errors,
            errors_read,
        }))
    }

    /// Waits until ssh has logged in and the server's SFTP subsystem answers, which takes as
    /// long as the user takes to answer ssh's questions. When ssh gives up instead, the
    /// error is what ssh said.
    pub fn open_sftp(&self) -> Result<Sftp, SftpOpsError> {
        let streams = self
            .streams
            .lock()
            .ok()
            .and_then(|mut streams| streams.take());
        let Some((output, input)) = streams else {
            return Err(SftpOpsError::Connection(
                "ssh's input and output are not available".into(),
            ));
        };
        match Sftp::start(output, input) {
            Ok(sftp) => Ok(sftp),
            Err(error) => {
                // ssh has ended, or what answers is not an SFTP server: either way this
                // process is of no use any more.
                self.end();
                let deadline = Instant::now() + ERRORS_WITHIN;
                while !self.errors_read.load(Ordering::SeqCst) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let said = self
                    .errors
                    .lock()
                    .map(|errors| String::from_utf8_lossy(&errors).into_owned())
                    .unwrap_or_default();
                Err(SftpOpsError::Connection(ssh_failure_message(
                    &said,
                    &error.to_string(),
                )))
            }
        }
    }

    /// Everything ssh has written to its error output so far, of which a failed connection's
    /// error keeps only the end.
    pub fn said(&self) -> String {
        self.errors
            .lock()
            .map(|errors| String::from_utf8_lossy(&errors).trim().to_string())
            .unwrap_or_default()
    }

    /// Ends the process at once, and with it the session and whatever waits on it: the
    /// questions ssh is still asking are withdrawn.
    pub fn end(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Lets a session that is no longer used end by itself, which ssh does once its input
    /// is closed, and ends the process only if it has not within [`LEAVES_WITHIN`]. Where
    /// the profile's sessions share this process's connection, ssh then keeps the connection
    /// for them in the background, which ending the process at once would cut.
    pub fn release(&self) {
        // The input still held here is closed; the one the SFTP client holds closes with it.
        if let Ok(mut streams) = self.streams.lock() {
            streams.take();
        }
        let child = self.child.clone();
        let waiter = std::thread::Builder::new()
            .name("sftp-ssh-exit".into())
            .spawn(move || {
                let deadline = Instant::now() + LEAVES_WITHIN;
                loop {
                    let Ok(mut child) = child.lock() else { return };
                    match child.try_wait() {
                        Ok(None) if Instant::now() < deadline => {}
                        Ok(None) | Err(_) => {
                            let _ = child.kill();
                            let _ = child.wait();
                            return;
                        }
                        Ok(Some(_)) => return,
                    }
                    drop(child);
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
        if waiter.is_err() {
            self.end();
        }
    }
}

impl Drop for SshProcess {
    fn drop(&mut self) {
        self.release();
    }
}

/// What to tell the user when ssh ended before the file transfer began: the last lines ssh
/// wrote, which name the reason (the lines before them are its warnings and banners), or
/// `fallback` when it wrote nothing.
pub(crate) fn ssh_failure_message(ssh_said: &str, fallback: &str) -> String {
    const LINES_KEPT: usize = 3;
    let lines: Vec<&str> = ssh_said
        .lines()
        .map(str::trim)
        // The frame of ssh's host key warning says nothing.
        .filter(|line| !line.is_empty() && !line.chars().all(|c| c == '@'))
        .collect();
    if lines.is_empty() {
        return fallback.to_string();
    }
    lines[lines.len().saturating_sub(LINES_KEPT)..].join("\n")
}

/// 列出远程目录内容，转换为 UI 层 FileEntry
pub fn list_dir(sftp: &Sftp, path: &Path) -> Result<Vec<FileEntry>, SftpOpsError> {
    let entries = sftp.read_dir(path)?;
    let result = entries
        .into_iter()
        .map(|entry| {
            let file_type = match entry.metadata.file_type {
                zap_ng_sftp::types::FileType::Dir => FileEntryType::Directory,
                zap_ng_sftp::types::FileType::File => FileEntryType::File,
                zap_ng_sftp::types::FileType::Symlink => FileEntryType::Symlink,
                zap_ng_sftp::types::FileType::Other => FileEntryType::Other,
            };
            let modified = entry.metadata.modified.map(|t| {
                let datetime: chrono::DateTime<chrono::Local> = t.into();
                datetime.format("%Y-%m-%d %H:%M").to_string()
            });
            let perms = &entry.metadata.permissions;
            let owner = bool_to_rwx(perms.owner_read, perms.owner_write, perms.owner_exec);
            let group = bool_to_rwx(perms.group_read, perms.group_write, perms.group_exec);
            let other = bool_to_rwx(perms.other_read, perms.other_write, perms.other_exec);
            let permissions = Some(format!("{owner}{group}{other}"));
            FileEntry {
                name: entry.name,
                path: entry.path,
                file_type,
                size: entry.metadata.size,
                modified,
                permissions,
            }
        })
        .collect();
    Ok(result)
}

/// 删除远程文件
pub fn delete_file(sftp: &Sftp, path: &Path) -> Result<(), SftpOpsError> {
    sftp.remove_file(path)?;
    Ok(())
}

/// 递归删除远程目录
pub fn delete_dir_recursive(sftp: &Sftp, path: &Path) -> Result<(), SftpOpsError> {
    let entries = sftp.read_dir(path)?;
    for entry in entries {
        match entry.metadata.file_type {
            zap_ng_sftp::types::FileType::Dir => {
                delete_dir_recursive(sftp, &entry.path)?;
            }
            zap_ng_sftp::types::FileType::File
            | zap_ng_sftp::types::FileType::Symlink
            | zap_ng_sftp::types::FileType::Other => {
                sftp.remove_file(&entry.path)?;
            }
        }
    }
    sftp.remove_dir(path)?;
    Ok(())
}

/// 创建远程目录
pub fn create_dir(sftp: &Sftp, path: &Path) -> Result<(), SftpOpsError> {
    sftp.create_dir(path)?;
    Ok(())
}

/// 重命名远程文件或目录
pub fn rename(sftp: &Sftp, old_path: &Path, new_path: &Path) -> Result<(), SftpOpsError> {
    let opts = zap_ng_sftp::types::RenameOptions {
        overwrite: false,
        atomic: false,
        native: false,
    };
    sftp.rename(old_path, new_path, opts)?;
    Ok(())
}

/// 流式上传本地文件到远程
///
/// 使用临时文件模式：先上传到 .sftp_partial 后缀的临时路径，
/// 完成后 rename 到目标路径，取消或失败时清理临时文件，
/// 避免截断已有远程文件导致数据丢失。
pub fn upload_file_streaming(
    sftp: &Sftp,
    local_path: &Path,
    remote_path: &Path,
    progress_cb: Option<&ProgressCallback>,
    cancel_flag: &AtomicBool,
) -> Result<(), SftpOpsError> {
    let mut local_file =
        fs::File::open(local_path).map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;
    let total_size = local_file.metadata().map(|m| m.len()).unwrap_or(0);

    // 使用临时路径上传，避免截断已有文件
    let remote_display = remote_path.display();
    let temp_remote_path = PathBuf::from(format!("{remote_display}.sftp_partial"));
    let mut remote_file = sftp.open(&temp_remote_path, OpenOptions::write())?;

    const CHUNK_SIZE: usize = 32 * 1024;
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut transferred: u64 = 0;

    let result = (|| -> Result<(), SftpOpsError> {
        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                return Err(SftpOpsError::Cancelled);
            }
            let n = std::io::Read::read(&mut local_file, &mut buf)
                .map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;
            if n == 0 {
                break;
            }
            remote_file.write_all(&buf[..n])?;
            transferred += n as u64;
            if let Some(cb) = progress_cb {
                cb(transferred, total_size);
            }
        }
        remote_file.flush()?;
        Ok(())
    })();

    match &result {
        Ok(()) => {
            // 上传成功：rename 临时文件到目标路径
            let rename_result = sftp.rename(
                &temp_remote_path,
                remote_path,
                zap_ng_sftp::types::RenameOptions {
                    overwrite: true,
                    atomic: false,
                    native: false,
                },
            );

            // 部分服务器不支持 OVERWRITE 标志，使用备份重命名策略避免数据丢失
            let rename_result = match rename_result {
                Ok(()) => Ok(()),
                Err(_) => {
                    let remote_display = remote_path.display();
                    let backup_path = PathBuf::from(format!("{remote_display}.sftp_backup"));
                    let backup_created = sftp
                        .rename(
                            remote_path,
                            &backup_path,
                            zap_ng_sftp::types::RenameOptions {
                                overwrite: false,
                                atomic: false,
                                native: false,
                            },
                        )
                        .is_ok();

                    match sftp.rename(
                        &temp_remote_path,
                        remote_path,
                        zap_ng_sftp::types::RenameOptions {
                            overwrite: false,
                            atomic: false,
                            native: false,
                        },
                    ) {
                        Ok(()) => {
                            if backup_created {
                                let _ = sftp.remove_file(&backup_path);
                            }
                            Ok(())
                        }
                        Err(e) => {
                            // 重命名失败：恢复备份
                            if backup_created {
                                let _ = sftp.rename(
                                    &backup_path,
                                    remote_path,
                                    zap_ng_sftp::types::RenameOptions {
                                        overwrite: false,
                                        atomic: false,
                                        native: false,
                                    },
                                );
                            }
                            Err(e)
                        }
                    }
                }
            };

            if let Err(e) = rename_result {
                // rename 失败时保留远程临时文件，避免数据丢失
                let temp_display = temp_remote_path.display();
                return Err(SftpOpsError::Operation(crate::t!(
                    "sftp-error-rename-remote-temp",
                    error = e.to_string(),
                    path = temp_display.to_string()
                )));
            }
        }
        Err(_) => {
            // 取消或失败：清理临时文件
            let _ = sftp.remove_file(&temp_remote_path);
        }
    }

    result
}

/// 流式下载远程文件到本地
///
/// 使用临时文件模式：先写入 .sftp_partial 后缀的临时文件，
/// 完成后 rename 到目标路径，取消或失败时清理临时文件，
/// 避免截断已有本地文件导致数据丢失。
pub fn download_file_streaming(
    sftp: &Sftp,
    remote_path: &Path,
    local_path: &Path,
    progress_cb: Option<&ProgressCallback>,
    cancel_flag: &AtomicBool,
) -> Result<(), SftpOpsError> {
    let mut remote_file = sftp.open(remote_path, OpenOptions::read())?;
    let metadata = remote_file.stat()?;
    let total_size = metadata.size;

    if let Some(parent) = local_path.parent() {
        fs::create_dir_all(parent).map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;
    }

    // 使用临时路径下载，避免截断已有文件
    let local_display = local_path.display();
    let temp_local_path = PathBuf::from(format!("{local_display}.sftp_partial"));
    let mut local_file =
        fs::File::create(&temp_local_path).map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;

    const CHUNK_SIZE: usize = 32 * 1024;
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut transferred: u64 = 0;

    let result = (|| -> Result<(), SftpOpsError> {
        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                return Err(SftpOpsError::Cancelled);
            }
            let n = remote_file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            local_file
                .write_all(&buf[..n])
                .map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;
            transferred += n as u64;
            if let Some(cb) = progress_cb {
                cb(transferred, total_size);
            }
        }
        local_file
            .flush()
            .map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;
        Ok(())
    })();

    match &result {
        Ok(()) => {
            // 下载成功：rename 临时文件到目标路径
            if let Err(e) = fs::rename(&temp_local_path, local_path) {
                // rename 失败时保留本地临时文件，避免数据丢失
                let temp_display = temp_local_path.display();
                return Err(SftpOpsError::LocalIo(crate::t!(
                    "sftp-error-rename-local-temp",
                    error = e.to_string(),
                    path = temp_display.to_string()
                )));
            }
        }
        Err(_) => {
            // 取消或失败：清理临时文件
            let _ = fs::remove_file(&temp_local_path);
        }
    }

    result
}

/// 递归上传本地目录到远程
pub fn upload_dir_recursive(
    sftp: &Sftp,
    local_dir: &Path,
    remote_dir: &Path,
    progress_cb: Option<&ProgressCallback>,
    cancel_flag: &AtomicBool,
) -> Result<(), SftpOpsError> {
    if cancel_flag.load(Ordering::SeqCst) {
        return Err(SftpOpsError::Cancelled);
    }

    sftp.create_dir(remote_dir)?;

    let entries = fs::read_dir(local_dir).map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;

    for entry in entries {
        if cancel_flag.load(Ordering::SeqCst) {
            return Err(SftpOpsError::Cancelled);
        }

        let entry = entry.map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;
        let file_name = entry.file_name();
        let remote_path = normalize_remote_path(&remote_dir.join(&file_name));

        let file_type = entry
            .file_type()
            .map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;

        if file_type.is_dir() {
            upload_dir_recursive(sftp, &entry.path(), &remote_path, progress_cb, cancel_flag)?;
        } else {
            upload_file_streaming(sftp, &entry.path(), &remote_path, progress_cb, cancel_flag)?;
        }
    }

    Ok(())
}

/// 递归下载远程目录到本地
pub fn download_dir_recursive(
    sftp: &Sftp,
    remote_dir: &Path,
    local_dir: &Path,
    progress_cb: Option<&ProgressCallback>,
    cancel_flag: &AtomicBool,
) -> Result<(), SftpOpsError> {
    if cancel_flag.load(Ordering::SeqCst) {
        return Err(SftpOpsError::Cancelled);
    }

    fs::create_dir_all(local_dir).map_err(|e| SftpOpsError::LocalIo(e.to_string()))?;

    let entries = sftp.read_dir(remote_dir)?;

    for entry in entries {
        if cancel_flag.load(Ordering::SeqCst) {
            return Err(SftpOpsError::Cancelled);
        }

        // 路径遍历防护：验证远程服务器返回的文件名安全性
        if entry.name.is_empty()
            || entry.name.starts_with('/')
            || entry.name.starts_with('\\')
            || entry.name.contains("..")
            || entry.name.contains('/')
            || entry.name.contains('\\')
        {
            continue;
        }

        let safe_remote_path = normalize_remote_path(&remote_dir.join(&entry.name));
        let local_path = local_dir.join(&entry.name);

        match entry.metadata.file_type {
            zap_ng_sftp::types::FileType::Dir => {
                download_dir_recursive(
                    sftp,
                    &safe_remote_path,
                    &local_path,
                    progress_cb,
                    cancel_flag,
                )?;
            }
            zap_ng_sftp::types::FileType::File
            | zap_ng_sftp::types::FileType::Symlink
            | zap_ng_sftp::types::FileType::Other => {
                download_file_streaming(
                    sftp,
                    &safe_remote_path,
                    &local_path,
                    progress_cb,
                    cancel_flag,
                )?;
            }
        }
    }

    Ok(())
}

/// 将读/写/执行布尔值转换为 rwx 权限字符串
pub(crate) fn bool_to_rwx(read: bool, write: bool, exec: bool) -> String {
    let mut s = String::with_capacity(3);
    s.push(if read { 'r' } else { '-' });
    s.push(if write { 'w' } else { '-' });
    s.push(if exec { 'x' } else { '-' });
    s
}

/// 规范化远程路径，将 Windows 反斜杠替换为正斜杠
///
/// 远程服务器（Linux）只接受正斜杠路径分隔符，
/// 在 Windows 上 PathBuf::join 会产生反斜杠，必须转换。
pub(crate) fn normalize_remote_path(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
#[path = "sftp_ops_tests.rs"]
mod tests;
