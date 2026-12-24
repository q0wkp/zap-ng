// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! How ssh's questions reach the running application. ssh starts the program named in
//! `SSH_ASKPASS` with the question as its argument and takes what it prints as the answer.
//! That program is ZapNG's own binary: started with [`SOCKET_ENV`] set, it sends the question
//! to the application over a Unix socket, waits for the answer and prints it.
//!
//! A notice, such as the request to touch a security key, has no answer: ssh ends the program
//! once the key was touched. The program therefore keeps its end of the connection open until
//! it exits, which tells the application that the notice, or a question whose ssh is gone, is
//! over.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

/// The socket the application listens on for questions.
pub const SOCKET_ENV: &str = "ZAP_NG_SSH_ASKPASS_SOCKET";
/// What tells the application which connection attempt a question belongs to.
pub const TOKEN_ENV: &str = "ZAP_NG_SSH_ASKPASS_TOKEN";
/// ssh's own variable: `confirm` for a yes-or-no question, [`NOTICE_KIND`] for a notice.
pub const PROMPT_KIND_ENV: &str = "SSH_ASKPASS_PROMPT";
/// The value of [`PROMPT_KIND_ENV`] for what ssh only tells the user.
pub const NOTICE_KIND: &str = "none";

/// A question as it travels to the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskpassRequest {
    pub token: String,
    /// The value of `SSH_ASKPASS_PROMPT`, empty when it is not set.
    pub kind: String,
    pub prompt: String,
}

/// The application's reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskpassReply {
    Answer(String),
    /// The user declined: ssh is told so by a failing exit status.
    Cancelled,
}

impl AskpassRequest {
    /// Three header lines, the last with the prompt's length in bytes, then the prompt.
    pub fn encode(&self) -> Vec<u8> {
        let clean = |text: &str| text.replace(['\n', '\r'], " ");
        format!(
            "{}\n{}\n{}\n{}",
            clean(&self.token),
            clean(&self.kind),
            self.prompt.len(),
            self.prompt
        )
        .into_bytes()
    }

    /// Reads one request, and nothing after it: the other end stays open. `None` when what
    /// comes is no whole request.
    pub fn read_from(stream: impl Read) -> Option<Self> {
        let mut stream = BufReader::new(stream);
        let mut header = || {
            let mut line = String::new();
            stream.read_line(&mut line).ok()?;
            line.strip_suffix('\n').map(str::to_string)
        };
        let (token, kind, length) = (header()?, header()?, header()?);
        let length: u64 = length.parse().ok()?;
        let mut prompt = Vec::new();
        stream.take(length).read_to_end(&mut prompt).ok()?;
        (prompt.len() as u64 == length).then(|| Self {
            token,
            kind,
            prompt: String::from_utf8_lossy(&prompt).into_owned(),
        })
    }
}

impl AskpassReply {
    /// One status line, then the answer to the end of the stream.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            AskpassReply::Answer(answer) => format!("ok\n{answer}").into_bytes(),
            AskpassReply::Cancelled => b"cancel\n".to_vec(),
        }
    }

    pub fn decode(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        match text.split_once('\n') {
            Some(("ok", answer)) => AskpassReply::Answer(answer.to_string()),
            _ => AskpassReply::Cancelled,
        }
    }
}

/// Sends `request` to the application at `socket` and waits for its reply.
pub fn ask(socket: &Path, request: &AskpassRequest) -> std::io::Result<AskpassReply> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(&request.encode())?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply)?;
    Ok(AskpassReply::decode(&reply))
}

/// Runs as ssh's askpass program when the environment says so: `Some` with the exit status
/// to end the process with, `None` when the process was not started as one.
pub fn run_if_askpass(
    args: impl IntoIterator<Item = String>,
    env: impl Fn(&str) -> Option<String>,
    out: &mut impl Write,
) -> Option<i32> {
    let socket = env(SOCKET_ENV)?;
    let request = AskpassRequest {
        token: env(TOKEN_ENV).unwrap_or_default(),
        kind: env(PROMPT_KIND_ENV).unwrap_or_default(),
        prompt: args.into_iter().nth(1).unwrap_or_default(),
    };
    match ask(Path::new(&socket), &request) {
        Ok(AskpassReply::Answer(answer)) => match writeln!(out, "{answer}") {
            Ok(()) => Some(0),
            Err(_) => Some(1),
        },
        Ok(AskpassReply::Cancelled) | Err(_) => Some(1),
    }
}

#[cfg(test)]
#[path = "askpass_tests.rs"]
mod tests;
