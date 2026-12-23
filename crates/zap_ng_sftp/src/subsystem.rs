// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The SFTP protocol, version 3 (draft-ietf-secsh-filexfer-02), spoken over a pair of byte
//! streams: the input and output of an `ssh -s <host> sftp` process, which has done the
//! connecting and the authentication.
//!
//! One request is sent and its reply read at a time, so the clones of a [`SubsystemSftp`]
//! take turns on the streams.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use crate::error::SftpError;
use crate::types::{
    DirEntry, FilePermissions, FileType, Metadata, OpenOptions, RenameOptions, WriteMode,
};

/// The protocol version asked for: the one OpenSSH's server speaks.
const PROTOCOL_VERSION: u32 = 3;

const FXP_INIT: u8 = 1;
const FXP_VERSION: u8 = 2;
const FXP_OPEN: u8 = 3;
const FXP_CLOSE: u8 = 4;
const FXP_READ: u8 = 5;
const FXP_WRITE: u8 = 6;
const FXP_LSTAT: u8 = 7;
const FXP_FSTAT: u8 = 8;
const FXP_OPENDIR: u8 = 11;
const FXP_READDIR: u8 = 12;
const FXP_REMOVE: u8 = 13;
const FXP_MKDIR: u8 = 14;
const FXP_RMDIR: u8 = 15;
const FXP_REALPATH: u8 = 16;
const FXP_STAT: u8 = 17;
const FXP_RENAME: u8 = 18;
const FXP_STATUS: u8 = 101;
const FXP_HANDLE: u8 = 102;
const FXP_DATA: u8 = 103;
const FXP_NAME: u8 = 104;
const FXP_ATTRS: u8 = 105;
const FXP_EXTENDED: u8 = 200;

const FX_OK: u32 = 0;
const FX_EOF: u32 = 1;
const FX_NO_SUCH_FILE: u32 = 2;
const FX_PERMISSION_DENIED: u32 = 3;

const FXF_READ: u32 = 0x01;
const FXF_WRITE: u32 = 0x02;
const FXF_APPEND: u32 = 0x04;
const FXF_CREAT: u32 = 0x08;
const FXF_TRUNC: u32 = 0x10;

const ATTR_SIZE: u32 = 0x01;
const ATTR_UIDGID: u32 = 0x02;
const ATTR_PERMISSIONS: u32 = 0x04;
const ATTR_ACMODTIME: u32 = 0x08;
const ATTR_EXTENDED: u32 = 0x8000_0000;

/// The extension by which OpenSSH's server renames onto an existing file.
const POSIX_RENAME: &str = "posix-rename@openssh.com";

/// The most file data asked for or sent in one request: what every server accepts.
const DATA_CHUNK: usize = 32 * 1024;

/// A reply longer than this is not one: the streams are out of step.
const MAX_PACKET: usize = 16 * 1024 * 1024;

fn malformed() -> SftpError {
    SftpError::General("the server sent a reply that cannot be read".into())
}

fn closed(error: std::io::Error) -> SftpError {
    SftpError::ConnectionFailed(format!("the connection was closed: {error}"))
}

/// The bytes of a request, in the making.
#[derive(Default)]
struct Body(Vec<u8>);

impl Body {
    fn u32(mut self, value: u32) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }

    fn u64(mut self, value: u64) -> Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }

    fn string(mut self, bytes: &[u8]) -> Self {
        self.0
            .extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        self.0.extend_from_slice(bytes);
        self
    }

    fn path(self, path: &Path) -> Self {
        self.string(&path_bytes(path))
    }

    fn attrs(mut self, attrs: &Attrs) -> Self {
        attrs.encode(&mut self.0);
        self
    }
}

/// The bytes of a reply, being read.
struct Reply<'a>(&'a [u8]);

impl<'a> Reply<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], SftpError> {
        if self.0.len() < count {
            return Err(malformed());
        }
        let (head, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(head)
    }

    fn u32(&mut self) -> Result<u32, SftpError> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u64(&mut self) -> Result<u64, SftpError> {
        let high = self.u32()? as u64;
        let low = self.u32()? as u64;
        Ok(high << 32 | low)
    }

    fn string(&mut self) -> Result<&'a [u8], SftpError> {
        let length = self.u32()? as usize;
        self.take(length)
    }
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt as _;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().replace('\\', "/").into_bytes()
}

#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt as _;
    PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// A file's attributes as the protocol carries them: each only when the sender knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Attrs {
    size: Option<u64>,
    uid_gid: Option<(u32, u32)>,
    permissions: Option<u32>,
    /// When the file was last read and last written, in seconds since 1970.
    times: Option<(u32, u32)>,
}

impl Attrs {
    fn with_permissions(mode: u32) -> Self {
        Self {
            permissions: Some(mode),
            ..Default::default()
        }
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let mut flags = 0;
        if self.size.is_some() {
            flags |= ATTR_SIZE;
        }
        if self.uid_gid.is_some() {
            flags |= ATTR_UIDGID;
        }
        if self.permissions.is_some() {
            flags |= ATTR_PERMISSIONS;
        }
        if self.times.is_some() {
            flags |= ATTR_ACMODTIME;
        }
        out.extend_from_slice(&flags.to_be_bytes());
        if let Some(size) = self.size {
            out.extend_from_slice(&size.to_be_bytes());
        }
        if let Some((uid, gid)) = self.uid_gid {
            out.extend_from_slice(&uid.to_be_bytes());
            out.extend_from_slice(&gid.to_be_bytes());
        }
        if let Some(permissions) = self.permissions {
            out.extend_from_slice(&permissions.to_be_bytes());
        }
        if let Some((accessed, modified)) = self.times {
            out.extend_from_slice(&accessed.to_be_bytes());
            out.extend_from_slice(&modified.to_be_bytes());
        }
    }

    fn decode(reply: &mut Reply<'_>) -> Result<Self, SftpError> {
        let flags = reply.u32()?;
        let mut attrs = Self::default();
        if flags & ATTR_SIZE != 0 {
            attrs.size = Some(reply.u64()?);
        }
        if flags & ATTR_UIDGID != 0 {
            attrs.uid_gid = Some((reply.u32()?, reply.u32()?));
        }
        if flags & ATTR_PERMISSIONS != 0 {
            attrs.permissions = Some(reply.u32()?);
        }
        if flags & ATTR_ACMODTIME != 0 {
            attrs.times = Some((reply.u32()?, reply.u32()?));
        }
        if flags & ATTR_EXTENDED != 0 {
            // Pairs of a name and a value this client has no use for.
            for _ in 0..reply.u32()? {
                reply.string()?;
                reply.string()?;
            }
        }
        Ok(attrs)
    }

    fn metadata(&self) -> Metadata {
        let mode = self.permissions.unwrap_or(0);
        let (uid, gid) = self.uid_gid.unwrap_or((0, 0));
        let time = |seconds: u32| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds as u64);
        Metadata {
            file_type: FileType::from_mode(mode),
            permissions: FilePermissions::from_mode(mode),
            size: self.size.unwrap_or(0),
            uid,
            gid,
            accessed: self.times.map(|(accessed, _)| time(accessed)),
            modified: self.times.map(|(_, modified)| time(modified)),
        }
    }
}

/// The two streams and what the server said about itself.
struct Channel {
    input: Box<dyn Read + Send>,
    output: Box<dyn Write + Send>,
    next_id: u32,
    /// Whether the server renames onto an existing file when asked to.
    posix_rename: bool,
}

impl Channel {
    /// Writes one packet: its length, its type and its body.
    fn send(&mut self, kind: u8, body: &[u8]) -> Result<(), SftpError> {
        let mut packet = Vec::with_capacity(body.len() + 5);
        packet.extend_from_slice(&(body.len() as u32 + 1).to_be_bytes());
        packet.push(kind);
        packet.extend_from_slice(body);
        self.output.write_all(&packet).map_err(closed)?;
        self.output.flush().map_err(closed)
    }

    /// Reads one packet: its type and its body.
    fn receive(&mut self) -> Result<(u8, Vec<u8>), SftpError> {
        let mut length = [0u8; 4];
        self.input.read_exact(&mut length).map_err(closed)?;
        let length = u32::from_be_bytes(length) as usize;
        if length == 0 || length > MAX_PACKET {
            return Err(malformed());
        }
        let mut packet = vec![0u8; length];
        self.input.read_exact(&mut packet).map_err(closed)?;
        let kind = packet.remove(0);
        Ok((kind, packet))
    }

    /// Sends a request and returns its reply's type and what follows the request's number.
    fn request(&mut self, kind: u8, body: Body) -> Result<(u8, Vec<u8>), SftpError> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let mut numbered = Vec::with_capacity(body.0.len() + 4);
        numbered.extend_from_slice(&id.to_be_bytes());
        numbered.extend_from_slice(&body.0);
        self.send(kind, &numbered)?;
        let (reply_kind, mut reply) = self.receive()?;
        if Reply(&reply).u32()? != id {
            return Err(malformed());
        }
        reply.drain(..4);
        Ok((reply_kind, reply))
    }
}

/// The error a status other than success stands for; `what` names the file asked about.
fn status_error(reply: &[u8], what: &Path) -> SftpError {
    let mut reply = Reply(reply);
    let Ok(code) = reply.u32() else {
        return malformed();
    };
    let message = reply
        .string()
        .map(|message| String::from_utf8_lossy(message).into_owned())
        .unwrap_or_default();
    let what = what.display().to_string();
    match code {
        FX_NO_SUCH_FILE => SftpError::NoSuchFile(what),
        FX_PERMISSION_DENIED => SftpError::PermissionDenied(what),
        _ if message.is_empty() => SftpError::Status {
            message: format!("status {code}"),
            path: what,
        },
        _ => SftpError::Status {
            message,
            path: what,
        },
    }
}

/// Takes a reply that only says whether the request succeeded.
fn done((kind, reply): (u8, Vec<u8>), what: &Path) -> Result<(), SftpError> {
    if kind != FXP_STATUS {
        return Err(malformed());
    }
    if Reply(&reply).u32()? == FX_OK {
        Ok(())
    } else {
        Err(status_error(&reply, what))
    }
}

/// Takes a reply of the type `wanted`, or the error the server sent in its place.
fn expect((kind, reply): (u8, Vec<u8>), wanted: u8, what: &Path) -> Result<Vec<u8>, SftpError> {
    if kind == wanted {
        Ok(reply)
    } else if kind == FXP_STATUS {
        Err(status_error(&reply, what))
    } else {
        Err(malformed())
    }
}

/// An SFTP session over the input and output of the process that carries it.
#[derive(Clone)]
pub struct SubsystemSftp {
    channel: Arc<Mutex<Channel>>,
}

impl SubsystemSftp {
    /// Starts the protocol: `input` is what the server sends, `output` what it reads. Returns
    /// once the server has answered, which over ssh is once it has let the user in.
    pub fn start(
        input: impl Read + Send + 'static,
        output: impl Write + Send + 'static,
    ) -> Result<Self, SftpError> {
        let mut channel = Channel {
            input: Box::new(input),
            output: Box::new(output),
            next_id: 0,
            posix_rename: false,
        };
        channel.send(FXP_INIT, &PROTOCOL_VERSION.to_be_bytes())?;
        let (kind, reply) = channel.receive()?;
        if kind != FXP_VERSION {
            return Err(malformed());
        }
        let mut reply = Reply(&reply);
        reply.u32()?;
        // The rest names the server's extensions, each with its version.
        while !reply.0.is_empty() {
            let name = reply.string()?;
            reply.string()?;
            if name == POSIX_RENAME.as_bytes() {
                channel.posix_rename = true;
            }
        }
        Ok(Self {
            channel: Arc::new(Mutex::new(channel)),
        })
    }

    fn channel(&self) -> Result<MutexGuard<'_, Channel>, SftpError> {
        self.channel
            .lock()
            .map_err(|_| SftpError::ConnectionFailed("the connection is no longer usable".into()))
    }

    fn request(&self, kind: u8, body: Body) -> Result<(u8, Vec<u8>), SftpError> {
        self.channel()?.request(kind, body)
    }

    /// Opens the file at `path`.
    pub fn open(&self, path: &Path, options: OpenOptions) -> Result<SubsystemFile, SftpError> {
        let mut flags = 0;
        if options.read {
            flags |= FXF_READ;
        }
        if options.write.is_some() {
            flags |= FXF_WRITE;
        }
        if options.create {
            flags |= FXF_CREAT;
        }
        if options.create && options.truncate {
            flags |= FXF_TRUNC;
        }
        if options.write == Some(WriteMode::Append) {
            flags |= FXF_APPEND;
        }
        let attrs = if options.create {
            Attrs::with_permissions(options.mode.unwrap_or(0o644))
        } else {
            Attrs::default()
        };
        let reply = self.request(
            FXP_OPEN,
            Body::default().path(path).u32(flags).attrs(&attrs),
        )?;
        let reply = expect(reply, FXP_HANDLE, path)?;
        Ok(SubsystemFile {
            sftp: self.clone(),
            handle: Reply(&reply).string()?.to_vec(),
            path: path.to_path_buf(),
            offset: 0,
        })
    }

    /// Creates the directory `path`.
    pub fn create_dir(&self, path: &Path) -> Result<(), SftpError> {
        let body = Body::default()
            .path(path)
            .attrs(&Attrs::with_permissions(0o755));
        done(self.request(FXP_MKDIR, body)?, path)
    }

    /// Removes the directory `path`, which must be empty.
    pub fn remove_dir(&self, path: &Path) -> Result<(), SftpError> {
        done(self.request(FXP_RMDIR, Body::default().path(path))?, path)
    }

    /// Removes the file `path`.
    pub fn remove_file(&self, path: &Path) -> Result<(), SftpError> {
        done(self.request(FXP_REMOVE, Body::default().path(path))?, path)
    }

    /// Renames `src` to `dst`. Onto an existing `dst` only when `opts.overwrite` asks for it
    /// and the server can do it; otherwise an existing `dst` is an error.
    pub fn rename(&self, src: &Path, dst: &Path, opts: RenameOptions) -> Result<(), SftpError> {
        let mut channel = self.channel()?;
        let reply = if opts.overwrite && channel.posix_rename {
            let body = Body::default()
                .string(POSIX_RENAME.as_bytes())
                .path(src)
                .path(dst);
            channel.request(FXP_EXTENDED, body)?
        } else {
            channel.request(FXP_RENAME, Body::default().path(src).path(dst))?
        };
        done(reply, src)
    }

    fn attrs(&self, kind: u8, path: &Path) -> Result<Metadata, SftpError> {
        let reply = self.request(kind, Body::default().path(path))?;
        let reply = expect(reply, FXP_ATTRS, path)?;
        Ok(Attrs::decode(&mut Reply(&reply))?.metadata())
    }

    /// What `path` is, following a symbolic link.
    pub fn stat(&self, path: &Path) -> Result<Metadata, SftpError> {
        self.attrs(FXP_STAT, path)
    }

    /// What `path` is; a symbolic link is described itself.
    pub fn lstat(&self, path: &Path) -> Result<Metadata, SftpError> {
        self.attrs(FXP_LSTAT, path)
    }

    /// The entries of the directory `path` without `.` and `..`: the directories first, each
    /// part by name.
    pub fn read_dir(&self, path: &Path) -> Result<Vec<DirEntry>, SftpError> {
        let reply = self.request(FXP_OPENDIR, Body::default().path(path))?;
        let reply = expect(reply, FXP_HANDLE, path)?;
        let handle = Reply(&reply).string()?.to_vec();
        let listed = self.read_entries(&handle, path);
        // The handle is given back also when the listing failed.
        let closed = self
            .request(FXP_CLOSE, Body::default().string(&handle))
            .and_then(|reply| done(reply, path));
        let mut entries = listed?;
        closed?;
        entries.sort_by(|a, b| {
            let a_is_dir = a.metadata.file_type == FileType::Dir;
            let b_is_dir = b.metadata.file_type == FileType::Dir;
            b_is_dir
                .cmp(&a_is_dir)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }

    fn read_entries(&self, handle: &[u8], path: &Path) -> Result<Vec<DirEntry>, SftpError> {
        let mut entries = Vec::new();
        loop {
            let (kind, reply) = self.request(FXP_READDIR, Body::default().string(handle))?;
            if kind == FXP_STATUS && Reply(&reply).u32()? == FX_EOF {
                return Ok(entries);
            }
            let reply = expect((kind, reply), FXP_NAME, path)?;
            let mut reply = Reply(&reply);
            for _ in 0..reply.u32()? {
                let name = reply.string()?;
                // The line `ls -l` would print: not used.
                reply.string()?;
                let attrs = Attrs::decode(&mut reply)?;
                if name == b"." || name == b".." {
                    continue;
                }
                entries.push(DirEntry {
                    name: String::from_utf8_lossy(name).into_owned(),
                    path: path.join(path_from_bytes(name)),
                    metadata: attrs.metadata(),
                });
            }
        }
    }

    /// The absolute path `path` stands for on the server.
    pub fn realpath(&self, path: &Path) -> Result<PathBuf, SftpError> {
        let reply = self.request(FXP_REALPATH, Body::default().path(path))?;
        let reply = expect(reply, FXP_NAME, path)?;
        let mut reply = Reply(&reply);
        if reply.u32()? != 1 {
            return Err(malformed());
        }
        Ok(path_from_bytes(reply.string()?))
    }
}

/// An open file on the server. It is read and written from where the last read or write
/// ended, and closed when dropped.
pub struct SubsystemFile {
    sftp: SubsystemSftp,
    handle: Vec<u8>,
    path: PathBuf,
    offset: u64,
}

impl SubsystemFile {
    /// Reads up to `buf.len()` bytes; 0 at the end of the file.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, SftpError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let wanted = buf.len().min(DATA_CHUNK);
        let body = Body::default()
            .string(&self.handle)
            .u64(self.offset)
            .u32(wanted as u32);
        let (kind, reply) = self.sftp.request(FXP_READ, body)?;
        if kind == FXP_STATUS && Reply(&reply).u32()? == FX_EOF {
            return Ok(0);
        }
        let reply = expect((kind, reply), FXP_DATA, &self.path)?;
        let data = Reply(&reply).string()?;
        if data.len() > wanted {
            return Err(malformed());
        }
        buf[..data.len()].copy_from_slice(data);
        self.offset += data.len() as u64;
        Ok(data.len())
    }

    /// Reads the rest of the file into `buf`. Returns how many bytes that was.
    pub fn read_to_end(&mut self, buf: &mut Vec<u8>) -> Result<u64, SftpError> {
        let mut chunk = vec![0u8; DATA_CHUNK];
        let mut total = 0;
        loop {
            let count = self.read(&mut chunk)?;
            if count == 0 {
                return Ok(total);
            }
            buf.extend_from_slice(&chunk[..count]);
            total += count as u64;
        }
    }

    /// Writes all of `buf`.
    pub fn write_all(&mut self, buf: &[u8]) -> Result<(), SftpError> {
        for chunk in buf.chunks(DATA_CHUNK) {
            let body = Body::default()
                .string(&self.handle)
                .u64(self.offset)
                .string(chunk);
            done(self.sftp.request(FXP_WRITE, body)?, &self.path)?;
            self.offset += chunk.len() as u64;
        }
        Ok(())
    }

    /// Every write has reached the server by the time it returns: nothing is held back.
    pub fn flush(&mut self) -> Result<(), SftpError> {
        Ok(())
    }

    /// What the open file is.
    pub fn stat(&mut self) -> Result<Metadata, SftpError> {
        let reply = self
            .sftp
            .request(FXP_FSTAT, Body::default().string(&self.handle))?;
        let reply = expect(reply, FXP_ATTRS, &self.path)?;
        Ok(Attrs::decode(&mut Reply(&reply))?.metadata())
    }
}

impl Drop for SubsystemFile {
    fn drop(&mut self) {
        // A connection already gone has no handle left to give back.
        let _ = self
            .sftp
            .request(FXP_CLOSE, Body::default().string(&self.handle));
    }
}

#[cfg(test)]
#[path = "subsystem_tests.rs"]
mod tests;
