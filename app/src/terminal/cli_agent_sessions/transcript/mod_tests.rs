use std::fs;
use std::path::Path;

use tempfile::TempDir;
use uuid::Uuid;

use super::{
    AgentActivity, AgentHome, InterruptVerdict, TAIL_SIZES, TranscriptHost, TranscriptProbe,
    TranscriptTail, TurnState, judge, transcript_format,
};
use crate::terminal::CLIAgent;

const SESSION_ID: &str = "01890000-0000-7000-8000-000000000001";
const ANSWER: &str = r#"{"type":"assistant","message":{"content":[]}}"#;
const INTERRUPTION: &str =
    r#"{"type":"user","message":{"content":"[Request interrupted by user for tool use]"}}"#;

pub(super) fn tail_of(lines: &[&str]) -> TranscriptTail {
    TranscriptTail {
        bytes: lines.join("\n").into_bytes(),
        is_whole_file: true,
    }
}

fn claude_transcript(home: &Path) -> std::path::PathBuf {
    let directory = home.join("projects/-work");
    fs::create_dir_all(&directory).unwrap();
    directory.join(format!("{SESSION_ID}.jsonl"))
}

fn verdict_of(agent: CLIAgent, transcript: &Path) -> InterruptVerdict {
    let probe = TranscriptProbe::new(
        agent,
        SESSION_ID,
        Some(transcript.to_str().unwrap()),
        TranscriptHost::Local,
    )
    .expect("the agent's transcripts are understood");
    futures::executor::block_on(probe.verdict())
}

#[test]
fn judgement_combines_transcript_and_activity() {
    use AgentActivity::*;
    use InterruptVerdict::{TurnGoesOn, Unclear};
    use TurnState::*;

    const INTERRUPTED: InterruptVerdict = InterruptVerdict::Interrupted;
    for (turn, none, working, background, idle) in [
        (
            Some(Interrupted),
            INTERRUPTED,
            INTERRUPTED,
            INTERRUPTED,
            INTERRUPTED,
        ),
        (
            Some(Running),
            TurnGoesOn,
            TurnGoesOn,
            INTERRUPTED,
            INTERRUPTED,
        ),
        (
            Some(Unanswered),
            Unclear,
            TurnGoesOn,
            INTERRUPTED,
            INTERRUPTED,
        ),
        (Some(Ended), Unclear, TurnGoesOn, TurnGoesOn, INTERRUPTED),
        (None, Unclear, TurnGoesOn, Unclear, INTERRUPTED),
    ] {
        assert_eq!(judge(turn, None), none, "{turn:?}");
        assert_eq!(judge(turn, Some(Working)), working, "{turn:?}");
        assert_eq!(
            judge(turn, Some(BackgroundCommandOnly)),
            background,
            "{turn:?}"
        );
        assert_eq!(judge(turn, Some(Idle)), idle, "{turn:?}");
    }
}

#[test]
fn line_cut_at_the_start_of_the_tail_is_left_out() {
    let mut tail = tail_of(&["one", "two", "", "three"]);
    let lines = |tail: &TranscriptTail| {
        tail.lines_from_last()
            .map(|line| String::from_utf8(line.to_vec()).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(&tail), ["three", "two", "one"]);
    tail.is_whole_file = false;
    assert_eq!(lines(&tail), ["three", "two"]);

    let only_a_cut_line = TranscriptTail {
        bytes: b"half a line".to_vec(),
        is_whole_file: false,
    };
    assert!(lines(&only_a_cut_line).is_empty());
}

#[test]
fn agent_home_is_taken_only_from_a_transcript_laid_out_as_the_agents_are() {
    let home = |agent, path| match AgentHome::new(transcript_format(agent).unwrap(), Some(path)) {
        AgentHome::Known(home) => Some(home),
        AgentHome::Default { .. } => None,
    };
    assert_eq!(
        home(CLIAgent::Claude, "/config/claude/projects/-work/a.jsonl").as_deref(),
        Some("/config/claude")
    );
    assert_eq!(
        home(
            CLIAgent::Codex,
            "/config/codex/sessions/2030/01/02/rollout-a.jsonl"
        )
        .as_deref(),
        Some("/config/codex")
    );
    assert_eq!(home(CLIAgent::Claude, "/tmp/t.jsonl"), None);
    assert_eq!(home(CLIAgent::Claude, "/config/other/-work/a.jsonl"), None);
    assert_eq!(
        home(CLIAgent::Claude, "config/projects/-work/a.jsonl"),
        None
    );
}

#[test]
fn only_a_known_agent_with_a_valid_session_id_is_probed() {
    let probe = |agent, session_id| {
        TranscriptProbe::new(agent, session_id, None, TranscriptHost::Local).is_some()
    };
    assert!(probe(CLIAgent::Claude, SESSION_ID));
    assert!(probe(CLIAgent::Codex, SESSION_ID));
    assert!(!probe(CLIAgent::Gemini, SESSION_ID));
    assert!(!probe(CLIAgent::Claude, "../../secrets"));
    assert!(!probe(CLIAgent::Claude, "*"));
}

#[test]
fn verdict_comes_from_the_files_on_disk() {
    let home = TempDir::new().unwrap();
    let transcript = claude_transcript(home.path());

    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::Unclear,
        "a missing transcript tells nothing"
    );

    fs::write(&transcript, format!("{ANSWER}\n{INTERRUPTION}\n")).unwrap();
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::Interrupted
    );

    // The session moved to another directory and its transcript went with it.
    let moved = home.path().join("projects/-elsewhere");
    fs::create_dir(&moved).unwrap();
    fs::rename(&transcript, moved.join(format!("{SESSION_ID}.jsonl"))).unwrap();
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::Interrupted
    );

    // Truncated, then written anew.
    let transcript = moved.join(format!("{SESSION_ID}.jsonl"));
    fs::write(&transcript, "").unwrap();
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::Unclear
    );
    fs::write(&transcript, format!("{ANSWER}\n")).unwrap();
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::TurnGoesOn
    );
}

#[test]
fn process_state_decides_where_the_transcript_does_not() {
    let home = TempDir::new().unwrap();
    let transcript = claude_transcript(home.path());
    fs::write(
        &transcript,
        r#"{"type":"user","message":{"content":"count"}}"#,
    )
    .unwrap();
    let sessions = home.path().join("sessions");
    fs::create_dir(&sessions).unwrap();
    let write_status = |status: &str| {
        fs::write(
            sessions.join("1.json"),
            format!(r#"{{"sessionId":"{SESSION_ID}","status":"{status}","updatedAt":1}}"#),
        )
        .unwrap();
        fs::write(
            sessions.join("2.json"),
            format!(
                r#"{{"sessionId":"{}","status":"idle","updatedAt":2}}"#,
                Uuid::nil()
            ),
        )
        .unwrap();
    };

    write_status("busy");
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::TurnGoesOn
    );
    write_status("idle");
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::Interrupted
    );
}

#[test]
fn more_of_the_transcript_is_read_when_its_end_does_not_tell() {
    let home = TempDir::new().unwrap();
    let transcript = claude_transcript(home.path());
    let record_of_size = |size: u64| {
        format!(
            r#"{{"type":"attachment","data":"{}"}}"#,
            "x".repeat(size as usize)
        )
    };

    fs::write(
        &transcript,
        format!("{INTERRUPTION}\n{}\n", record_of_size(TAIL_SIZES[0])),
    )
    .unwrap();
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::Interrupted
    );

    fs::write(
        &transcript,
        format!("{INTERRUPTION}\n{}\n", record_of_size(TAIL_SIZES[1])),
    )
    .unwrap();
    assert_eq!(
        verdict_of(CLIAgent::Claude, &transcript),
        InterruptVerdict::Unclear
    );
}

#[test]
fn codex_transcript_is_found_below_the_day_the_session_started() {
    let home = TempDir::new().unwrap();
    let day = home.path().join("sessions/2030/01/02");
    fs::create_dir_all(&day).unwrap();
    let transcript = day.join(format!("rollout-2030-01-02T03-04-05-{SESSION_ID}.jsonl"));
    fs::write(
        &transcript,
        r#"{"type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}}"#,
    )
    .unwrap();
    assert_eq!(
        verdict_of(CLIAgent::Codex, &transcript),
        InterruptVerdict::Interrupted
    );
}
