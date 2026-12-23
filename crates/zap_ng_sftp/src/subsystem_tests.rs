// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::io::Cursor;
use std::process::Stdio;

use command::blocking::Command;

use super::*;

/// What the client wrote, shared with the test.
#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl Write for Written {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A packet as the draft lays it out: length, type, body.
fn packet(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut packet = (body.len() as u32 + 1).to_be_bytes().to_vec();
    packet.push(kind);
    packet.extend_from_slice(body);
    packet
}

fn string(text: &[u8]) -> Vec<u8> {
    let mut bytes = (text.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(text);
    bytes
}

/// The server's greeting: version 3 and the extensions named.
fn version(extensions: &[&str]) -> Vec<u8> {
    let mut body = 3u32.to_be_bytes().to_vec();
    for extension in extensions {
        body.extend(string(extension.as_bytes()));
        body.extend(string(b"1"));
    }
    packet(FXP_VERSION, &body)
}

fn status(id: u32, code: u32, message: &str) -> Vec<u8> {
    let mut body = id.to_be_bytes().to_vec();
    body.extend(code.to_be_bytes());
    body.extend(string(message.as_bytes()));
    body.extend(string(b"en"));
    packet(FXP_STATUS, &body)
}

/// A client whose server sends `replies` after its greeting, and what the client writes.
fn scripted(extensions: &[&str], replies: &[Vec<u8>]) -> (SubsystemSftp, Written) {
    let mut input = version(extensions);
    for reply in replies {
        input.extend_from_slice(reply);
    }
    let written = Written::default();
    let sftp = SubsystemSftp::start(Cursor::new(input), written.clone()).expect("a greeting");
    (sftp, written)
}

/// What the client wrote after its own greeting.
fn requests(written: &Written) -> Vec<u8> {
    let bytes = written.0.lock().unwrap();
    // The greeting: a packet of 5 bytes, type 1, version 3.
    assert_eq!(&bytes[..9], [0, 0, 0, 5, 1, 0, 0, 0, 3]);
    bytes[9..].to_vec()
}

#[test]
fn attributes_are_laid_out_as_the_draft_says() {
    let attrs = Attrs {
        size: Some(0x1_0000_0002),
        uid_gid: Some((501, 20)),
        permissions: Some(0o100644),
        times: Some((1_700_000_000, 1_700_000_001)),
    };
    let mut bytes = Vec::new();
    attrs.encode(&mut bytes);
    let expected: Vec<u8> = [
        &[0, 0, 0, 0x0f][..],             // size, uid and gid, permissions, times
        &[0, 0, 0, 1, 0, 0, 0, 2],        // size
        &[0, 0, 0x01, 0xf5, 0, 0, 0, 20], // uid 501, gid 20
        &[0, 0, 0x81, 0xa4],              // 0o100644
        &[0x65, 0x53, 0xf1, 0x00],        // 1_700_000_000
        &[0x65, 0x53, 0xf1, 0x01],
    ]
    .concat();
    assert_eq!(bytes, expected);
    assert_eq!(Attrs::decode(&mut Reply(&bytes)).unwrap(), attrs);

    let metadata = attrs.metadata();
    assert_eq!(metadata.file_type, FileType::File);
    assert!(metadata.permissions.owner_write && !metadata.permissions.group_write);
    assert_eq!(metadata.size, 0x1_0000_0002);
    assert_eq!((metadata.uid, metadata.gid), (501, 20));
    assert_eq!(
        metadata.modified,
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_001))
    );
}

#[test]
fn extended_attributes_are_skipped() {
    let mut bytes = (ATTR_PERMISSIONS | ATTR_EXTENDED).to_be_bytes().to_vec();
    bytes.extend(0o040755u32.to_be_bytes());
    bytes.extend(1u32.to_be_bytes());
    bytes.extend(string(b"name@example.com"));
    bytes.extend(string(b"value"));
    bytes.extend(b"rest");
    let mut reply = Reply(&bytes);
    let attrs = Attrs::decode(&mut reply).unwrap();
    assert_eq!(attrs, Attrs::with_permissions(0o040755));
    assert_eq!(attrs.metadata().file_type, FileType::Dir);
    assert_eq!(reply.0, b"rest");
}

#[test]
fn a_request_carries_its_number_and_its_path() {
    let (sftp, written) = scripted(&[], &[status(0, FX_OK, ""), status(1, FX_OK, "")]);
    sftp.remove_file(Path::new("/a")).unwrap();
    sftp.create_dir(Path::new("/d")).unwrap();
    let mut expected = packet(FXP_REMOVE, &[&[0, 0, 0, 0][..], &string(b"/a")].concat());
    expected.extend(packet(
        FXP_MKDIR,
        &[
            &[0, 0, 0, 1][..],
            &string(b"/d"),
            &[0, 0, 0, 4],       // permissions only
            &[0, 0, 0x01, 0xed], // 0o755
        ]
        .concat(),
    ));
    assert_eq!(requests(&written), expected);
}

#[test]
fn a_refusal_names_the_file_and_the_reason() {
    let (sftp, _) = scripted(
        &[],
        &[
            status(0, FX_NO_SUCH_FILE, "No such file"),
            status(1, FX_PERMISSION_DENIED, "Permission denied"),
            status(2, 4, "Directory not empty"),
        ],
    );
    assert!(matches!(
        sftp.stat(Path::new("/gone")),
        Err(SftpError::NoSuchFile(path)) if path == "/gone"
    ));
    assert!(matches!(
        sftp.remove_file(Path::new("/etc/shadow")),
        Err(SftpError::PermissionDenied(path)) if path == "/etc/shadow"
    ));
    assert!(matches!(
        sftp.remove_dir(Path::new("/full")),
        Err(SftpError::Status { message, path })
            if message == "Directory not empty" && path == "/full"
    ));
}

/// A status reads with the server's own words first, so that a line cut short still gives the
/// reason; a status without words gives its number.
#[test]
fn a_status_reads_with_the_servers_message_first() {
    let (sftp, _) = scripted(&[], &[status(0, 4, "Failure"), status(1, 4, "")]);
    let failed = sftp.create_dir(Path::new("/srv/full/new")).unwrap_err();
    assert_eq!(failed.to_string(), "Failure: /srv/full/new");
    let failed = sftp.remove_file(Path::new("/srv/a")).unwrap_err();
    assert_eq!(failed.to_string(), "status 4: /srv/a");
}

#[test]
fn renaming_onto_a_file_uses_the_servers_extension_when_it_has_one() {
    let (sftp, written) = scripted(
        &[POSIX_RENAME],
        &[status(0, FX_OK, ""), status(1, FX_OK, "")],
    );
    let over = RenameOptions {
        overwrite: true,
        ..Default::default()
    };
    sftp.rename(Path::new("/a"), Path::new("/b"), over).unwrap();
    sftp.rename(Path::new("/a"), Path::new("/b"), RenameOptions::default())
        .unwrap();
    let mut expected = packet(
        FXP_EXTENDED,
        &[
            &[0, 0, 0, 0][..],
            &string(POSIX_RENAME.as_bytes()),
            &string(b"/a"),
            &string(b"/b"),
        ]
        .concat(),
    );
    expected.extend(packet(
        FXP_RENAME,
        &[&[0, 0, 0, 1][..], &string(b"/a"), &string(b"/b")].concat(),
    ));
    assert_eq!(requests(&written), expected);

    // A server without the extension is asked for the plain rename.
    let (sftp, written) = scripted(&[], &[status(0, 4, "Failure")]);
    let over = RenameOptions {
        overwrite: true,
        ..Default::default()
    };
    assert!(sftp.rename(Path::new("/a"), Path::new("/b"), over).is_err());
    assert_eq!(requests(&written)[4], FXP_RENAME);
}

#[test]
fn a_connection_that_ends_or_falls_out_of_step_is_an_error() {
    // The process ended before it greeted: ssh could not connect or log in.
    assert!(matches!(
        SubsystemSftp::start(Cursor::new(Vec::new()), Written::default()),
        Err(SftpError::ConnectionFailed(_))
    ));
    // It ended in the middle of a session.
    let (sftp, _) = scripted(&[], &[]);
    assert!(matches!(
        sftp.realpath(Path::new(".")),
        Err(SftpError::ConnectionFailed(_))
    ));
    // A reply to another request than the one sent.
    let (sftp, _) = scripted(&[], &[status(7, FX_OK, "")]);
    assert!(matches!(
        sftp.remove_file(Path::new("/a")),
        Err(SftpError::General(_))
    ));
}

/// Where the systems this program runs on keep OpenSSH's SFTP server.
const SFTP_SERVERS: [&str; 5] = [
    "/usr/libexec/sftp-server",
    "/usr/lib/openssh/sftp-server",
    "/usr/libexec/openssh/sftp-server",
    "/usr/lib/ssh/sftp-server",
    "/usr/lib/sftp-server",
];

/// A session with OpenSSH's own SFTP server on this machine, as ssh would start it on a
/// remote one; `None` where it is not installed.
fn local_server() -> Option<(SubsystemSftp, std::process::Child)> {
    let program = SFTP_SERVERS.iter().find(|path| Path::new(path).is_file())?;
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the SFTP server starts");
    let sftp = SubsystemSftp::start(child.stdout.take().unwrap(), child.stdin.take().unwrap())
        .expect("the SFTP server greets");
    Some((sftp, child))
}

#[test]
fn files_and_directories_round_trip_through_opensshs_server() {
    let Some((sftp, mut child)) = local_server() else {
        eprintln!("no sftp-server on this machine: not checked against OpenSSH");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let root_path = std::fs::canonicalize(root.path()).unwrap();
    assert_eq!(sftp.realpath(&root_path.join(".")).unwrap(), root_path);

    let dir = root_path.join("dir");
    sftp.create_dir(&dir).unwrap();
    assert_eq!(sftp.stat(&dir).unwrap().file_type, FileType::Dir);

    // Larger than one request carries, so that reads and writes continue where they ended.
    let content: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    let file_path = dir.join("b.bin");
    let mut file = sftp.open(&file_path, OpenOptions::write()).unwrap();
    file.write_all(&content).unwrap();
    file.flush().unwrap();
    assert_eq!(file.stat().unwrap().size, content.len() as u64);
    drop(file);
    assert_eq!(std::fs::read(&file_path).unwrap(), content);

    std::fs::write(dir.join("a.txt"), b"hello").unwrap();
    std::fs::create_dir(dir.join("zsub")).unwrap();
    let entries = sftp.read_dir(&dir).unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["zsub", "a.txt", "b.bin"]);
    assert_eq!(entries[1].path, dir.join("a.txt"));
    assert_eq!(entries[1].metadata.size, 5);
    assert_eq!(entries[2].metadata.file_type, FileType::File);
    assert!(entries[2].metadata.modified.is_some());

    let mut file = sftp.open(&file_path, OpenOptions::read()).unwrap();
    let mut read = Vec::new();
    assert_eq!(file.read_to_end(&mut read).unwrap(), content.len() as u64);
    assert_eq!(read, content);
    let mut tail = [0u8; 16];
    assert_eq!(file.read(&mut tail).unwrap(), 0);
    drop(file);

    // Onto an existing file only when asked to.
    let plain = sftp.rename(&dir.join("a.txt"), &file_path, RenameOptions::default());
    assert!(plain.is_err());
    let over = RenameOptions {
        overwrite: true,
        ..Default::default()
    };
    sftp.rename(&dir.join("a.txt"), &file_path, over).unwrap();
    assert_eq!(std::fs::read(&file_path).unwrap(), b"hello");

    assert!(matches!(
        sftp.stat(&dir.join("gone")),
        Err(SftpError::NoSuchFile(_))
    ));
    assert!(sftp.remove_dir(&dir).is_err());
    sftp.remove_file(&file_path).unwrap();
    sftp.remove_dir(&dir.join("zsub")).unwrap();
    sftp.remove_dir(&dir).unwrap();
    assert!(!dir.exists());

    drop(sftp);
    let _ = child.kill();
    let _ = child.wait();
}
