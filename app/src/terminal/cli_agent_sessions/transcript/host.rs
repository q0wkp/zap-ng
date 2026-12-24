use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use remote_server::client::{ClientError, RemoteServerClient};
use remote_server::proto::{ReadFileChunkSuccess, read_file_chunk_response, run_command_response};
use uuid::Uuid;
use warp_core::SessionId;

use super::{AgentHome, TranscriptTail};

/// The largest file read whole. The files read so are a few hundred bytes long.
const MAX_WHOLE_FILE_SIZE: u64 = 64 * 1024;

/// Goes to the agent's directory. Like the scripts below it runs under `sh`, but passes through
/// the user's login shell inside single quotes: it holds neither those nor backslashes, and takes
/// its values from the environment.
const ENTER_AGENT_HOME: &str = r#"
if [ -z "$WARP_AGENT_HOME" ]; then
  WARP_AGENT_HOME=$(printenv "$WARP_AGENT_HOME_VAR") || WARP_AGENT_HOME=$HOME/$WARP_AGENT_HOME_DIR
fi
cd "$WARP_AGENT_HOME" 2>/dev/null || exit 1
"#;

/// Prints the path of the newest file that matches a pattern.
const FIND_NEWEST_FILE: &str = r#"
file=$(ls -t $WARP_FILE_PATTERN 2>/dev/null | head -n 1)
[ -f "$file" ] && printf %s "$WARP_AGENT_HOME/$file"
"#;

/// Prints the end of a file, for a remote server that can't read part of one.
const READ_TAIL: &str = r#"tail -c "$WARP_TAIL_SIZE" "$WARP_FILE""#;

/// Prints the lines that hold a session's id. The files are one line each.
const READ_FILES_NAMING: &str = r#"grep -hF "$WARP_AGENT_SESSION_ID" $WARP_FILE_PATTERN"#;

/// The host an agent runs on, where its files are.
#[derive(Clone)]
pub enum TranscriptHost {
    Local,
    /// A host reached over SSH that runs the remote server.
    Remote {
        session_id: SessionId,
        client: Arc<RemoteServerClient>,
    },
}

impl TranscriptHost {
    /// The path of the most recently changed file under `home` that matches `pattern`.
    pub(super) async fn find_newest_file(
        &self,
        home: AgentHome,
        pattern: String,
    ) -> Option<String> {
        match self {
            Self::Local => {
                blocking::unblock(move || {
                    matching_files(&local_agent_home(&home)?, &pattern)
                        .into_iter()
                        .max_by_key(|path| fs::metadata(path).and_then(|m| m.modified()).ok())?
                        .into_os_string()
                        .into_string()
                        .ok()
                })
                .await
            }
            Self::Remote { session_id, client } => {
                let mut variables = agent_home_variables(home);
                variables.insert("WARP_FILE_PATTERN".to_owned(), pattern);
                let script = format!("{ENTER_AGENT_HOME}{FIND_NEWEST_FILE}");
                let output = run_script(client, *session_id, &script, variables).await?;
                String::from_utf8(output)
                    .ok()
                    .filter(|path| path.starts_with('/'))
            }
        }
    }

    pub(super) async fn read_tail(&self, path: String, size: u64) -> Option<TranscriptTail> {
        match self {
            Self::Local => {
                blocking::unblock(move || read_local_tail(Path::new(&path), size).ok()).await
            }
            Self::Remote { session_id, client } => {
                match read_remote_tail(client, &path, size).await {
                    Ok(tail) => return tail,
                    Err(ClientError::UnsupportedByOfficialServer) => {}
                    Err(_) => return None,
                }
                let variables = HashMap::from([
                    ("WARP_FILE".to_owned(), path),
                    ("WARP_TAIL_SIZE".to_owned(), size.to_string()),
                ]);
                let bytes = run_script(client, *session_id, READ_TAIL, variables).await?;
                Some(TranscriptTail {
                    is_whole_file: (bytes.len() as u64) < size,
                    bytes,
                })
            }
        }
    }

    /// The files under `home` that match `pattern` and hold `session_id`, one after another.
    pub(super) async fn read_files_naming(
        &self,
        home: AgentHome,
        pattern: &'static str,
        session_id: Uuid,
    ) -> Option<Vec<u8>> {
        match self {
            Self::Local => {
                blocking::unblock(move || {
                    let session_id = session_id.to_string();
                    let files = matching_files(&local_agent_home(&home)?, pattern)
                        .into_iter()
                        .filter_map(|path| read_local_tail(&path, MAX_WHOLE_FILE_SIZE).ok())
                        .filter(|file| file.is_whole_file)
                        .map(|file| file.bytes)
                        .filter(|bytes| {
                            memchr::memmem::find(bytes, session_id.as_bytes()).is_some()
                        })
                        .collect::<Vec<_>>();
                    Some(files.concat())
                })
                .await
            }
            Self::Remote {
                session_id: terminal_session_id,
                client,
            } => {
                let mut variables = agent_home_variables(home);
                variables.insert("WARP_FILE_PATTERN".to_owned(), pattern.to_owned());
                variables.insert("WARP_AGENT_SESSION_ID".to_owned(), session_id.to_string());
                let script = format!("{ENTER_AGENT_HOME}{READ_FILES_NAMING}");
                run_script(client, *terminal_session_id, &script, variables).await
            }
        }
    }
}

fn local_agent_home(home: &AgentHome) -> Option<PathBuf> {
    match home {
        AgentHome::Known(path) => Some(PathBuf::from(path)),
        AgentHome::Default { env_var, dir_name } => std::env::var_os(env_var)
            .map(PathBuf::from)
            .or_else(|| Some(dirs::home_dir()?.join(dir_name))),
    }
}

/// The files under `root` whose path matches `pattern`, each component of which may hold one `*`.
fn matching_files(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut paths = vec![root.to_owned()];
    for component in pattern.split('/') {
        paths = match component.split_once('*') {
            None => paths.into_iter().map(|path| path.join(component)).collect(),
            Some((prefix, suffix)) => paths
                .iter()
                .filter_map(|path| fs::read_dir(path).ok())
                .flatten()
                .flatten()
                .filter(|entry| {
                    entry.file_name().to_str().is_some_and(|name| {
                        name.strip_prefix(prefix)
                            .is_some_and(|rest| rest.ends_with(suffix))
                    })
                })
                .map(|entry| entry.path())
                .collect(),
        };
    }
    paths.retain(|path| path.is_file());
    paths
}

fn read_local_tail(path: &Path, size: u64) -> io::Result<TranscriptTail> {
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(size);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(size).read_to_end(&mut bytes)?;
    Ok(TranscriptTail {
        bytes,
        is_whole_file: start == 0,
    })
}

async fn read_remote_tail(
    client: &RemoteServerClient,
    path: &str,
    size: u64,
) -> Result<Option<TranscriptTail>, ClientError> {
    // No bytes are asked for, only the size that comes with them.
    let Some(ReadFileChunkSuccess {
        total_size: Some(total_size),
        ..
    }) = read_remote_chunk(client, path, 0, 0).await?
    else {
        return Ok(None);
    };
    let start = total_size.saturating_sub(size);
    let chunk = read_remote_chunk(client, path, start, size).await?;
    Ok(chunk.map(|chunk| TranscriptTail {
        bytes: chunk.bytes,
        is_whole_file: start == 0,
    }))
}

async fn read_remote_chunk(
    client: &RemoteServerClient,
    path: &str,
    offset: u64,
    max_bytes: u64,
) -> Result<Option<ReadFileChunkSuccess>, ClientError> {
    let response = client
        .read_file_chunk(path.to_owned(), offset, max_bytes)
        .await?;
    Ok(match response.result {
        Some(read_file_chunk_response::Result::Success(chunk)) => Some(chunk),
        Some(read_file_chunk_response::Result::Error(_)) | None => None,
    })
}

fn agent_home_variables(home: AgentHome) -> HashMap<String, String> {
    match home {
        AgentHome::Known(path) => HashMap::from([("WARP_AGENT_HOME".to_owned(), path)]),
        AgentHome::Default { env_var, dir_name } => HashMap::from([
            ("WARP_AGENT_HOME".to_owned(), String::new()),
            ("WARP_AGENT_HOME_VAR".to_owned(), env_var.to_owned()),
            ("WARP_AGENT_HOME_DIR".to_owned(), dir_name.to_owned()),
        ]),
    }
}

/// What `script` prints on the remote host, or `None` if it fails.
async fn run_script(
    client: &RemoteServerClient,
    session_id: SessionId,
    script: &str,
    variables: HashMap<String, String>,
) -> Option<Vec<u8>> {
    if client.is_disconnected() {
        return None;
    }
    let response = client
        .run_command(session_id, format!("sh -c '{script}'"), None, variables)
        .await
        .ok()?;
    match response.result? {
        run_command_response::Result::Success(output) => {
            (output.exit_code == Some(0)).then_some(output.stdout)
        }
        run_command_response::Result::Error(_) => None,
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
