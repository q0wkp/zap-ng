// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::os::unix::net::UnixListener;

use super::*;

/// Answers one question arriving at a new socket with what `reply` makes of it.
fn serve_once(
    reply: impl FnOnce(AskpassRequest) -> AskpassReply + Send + 'static,
) -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::thread::JoinHandle<()>,
) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("askpass.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = AskpassRequest::read_from(&stream).unwrap();
        stream.write_all(&reply(request).encode()).unwrap();
    });
    (directory, path, server)
}

#[test]
fn a_request_reads_back_with_a_prompt_of_several_lines() {
    let request = AskpassRequest {
        token: "t1".into(),
        kind: "confirm".into(),
        prompt: "line one\nline two? ".into(),
    };
    let bytes = request.encode();
    assert_eq!(AskpassRequest::read_from(&bytes[..]), Some(request));
    // Cut off anywhere, it is none.
    for end in 0..bytes.len() {
        assert_eq!(AskpassRequest::read_from(&bytes[..end]), None, "{end}");
    }
}

#[test]
fn a_reply_reads_back_and_anything_else_is_a_refusal() {
    for reply in [
        AskpassReply::Answer("p@ss\nword".into()),
        AskpassReply::Answer(String::new()),
        AskpassReply::Cancelled,
    ] {
        assert_eq!(AskpassReply::decode(&reply.encode()), reply);
    }
    assert_eq!(AskpassReply::decode(b""), AskpassReply::Cancelled);
}

#[test]
fn the_answer_is_printed_and_the_question_carries_token_and_kind() {
    let (_directory, path, server) = serve_once(|request| {
        assert_eq!(request.token, "tok");
        assert_eq!(request.kind, "confirm");
        assert_eq!(request.prompt, "Trust it?");
        AskpassReply::Answer("yes".into())
    });
    let socket = path.to_string_lossy().to_string();
    let env = move |name: &str| match name {
        SOCKET_ENV => Some(socket.clone()),
        TOKEN_ENV => Some("tok".into()),
        PROMPT_KIND_ENV => Some("confirm".into()),
        _ => None,
    };
    let mut out = Vec::new();
    let status = run_if_askpass(
        ["zap-ng".to_string(), "Trust it?".to_string()],
        env,
        &mut out,
    );
    server.join().unwrap();
    assert_eq!(status, Some(0));
    assert_eq!(out, b"yes\n");
}

#[test]
fn a_refusal_fails_and_prints_nothing() {
    let (_directory, path, server) = serve_once(|_| AskpassReply::Cancelled);
    let socket = path.to_string_lossy().to_string();
    let env = move |name: &str| (name == SOCKET_ENV).then(|| socket.clone());
    let mut out = Vec::new();
    let status = run_if_askpass(
        ["zap-ng".to_string(), "Password:".to_string()],
        env,
        &mut out,
    );
    server.join().unwrap();
    assert_eq!(status, Some(1));
    assert!(out.is_empty());
}

#[test]
fn an_application_that_is_gone_fails_the_question() {
    let directory = tempfile::tempdir().unwrap();
    let socket = directory
        .path()
        .join("none.sock")
        .to_string_lossy()
        .to_string();
    let env = move |name: &str| (name == SOCKET_ENV).then(|| socket.clone());
    assert_eq!(
        run_if_askpass(["zap-ng".to_string()], env, &mut Vec::new()),
        Some(1)
    );
}

#[test]
fn a_process_not_started_by_ssh_is_left_alone() {
    assert_eq!(
        run_if_askpass(["zap-ng".to_string()], |_| None, &mut Vec::new()),
        None
    );
}
