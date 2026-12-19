//! A session's transcript, through the public surface of
//! `claude-harness-contract` under `claude`: the rows Claude writes read into
//! events, and a transcript followed after an offset, waited for and found
//! under the transcripts. Each scenario on the filesystem is in a sandbox of
//! its own.

use claude_harness::claude::transcript::{events, follow, Followed};
use claude_harness_nexus_tests::Sandbox;
use harness::{Event, Failure, Offset, Tokens, WorkId};

const PROMPT: &str = r#"{"parentUuid":null,"isSidechain":false,"promptId":"419847c6","type":"user","message":{"role":"user","content":"Fix the build."},"uuid":"6cbd3db6","timestamp":"2026-12-18T16:02:31.854Z","turnPosition":0,"userType":"external","sessionId":"abc","version":"2.1.341"}"#;
const TOOL_RESULT: &str = r#"{"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"ok","tool_use_id":"toolu_01"}]},"turnPosition":null}"#;
const SIDECHAIN_PROMPT: &str = r#"{"isSidechain":true,"type":"user","message":{"role":"user","content":"Look it up."},"turnPosition":0}"#;
const ASSISTANT: &str = r#"{"isSidechain":false,"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Done."}],"usage":{"input_tokens":6,"cache_creation_input_tokens":1204,"cache_read_input_tokens":47000,"output_tokens":91}}}"#;
const SIDECHAIN_ASSISTANT: &str = r#"{"isSidechain":true,"type":"assistant","message":{"usage":{"input_tokens":9,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}"#;
const ASSISTANT_WITHOUT_USAGE: &str =
    r#"{"isSidechain":false,"type":"assistant","message":{"content":[]}}"#;
const ENDED: &str = r#"{"isSidechain":false,"type":"system","subtype":"stop_hook_summary","hookCount":1,"preventedContinuation":false,"level":"suggestion"}"#;
const CONTINUED: &str = r#"{"isSidechain":false,"type":"system","subtype":"stop_hook_summary","hookCount":1,"preventedContinuation":true}"#;
const OTHER_SYSTEM: &str = r#"{"isSidechain":false,"type":"system","subtype":"compact_boundary","content":"Conversation compacted"}"#;
const INTERRUPTED: &str = r#"{"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
const INTERRUPTED_FOR_TOOL_USE: &str = r#"{"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#;
const SUMMARY: &str = r#"{"type":"summary","summary":"A session","leafUuid":"x"}"#;
const FAILED: &str = r#"{"type":"assistant","isApiErrorMessage":true,"error":"rate_limit","apiError":"usage_limit_reached","message":{"model":"<synthetic>","stop_reason":"stop_sequence","usage":{"input_tokens":0,"output_tokens":0},"content":[{"type":"text","text":"You've hit your weekly limit · resets 7am"}]}}"#;
const RECOVERED: &str = r#"{"type":"assistant","isApiErrorMessage":true,"message":{"model":"<synthetic>","stop_reason":"tool_use","usage":{"input_tokens":0},"content":[{"type":"text","text":"API Error: stream broke"}]}}"#;
const SHELL_STARTED: &str = r#"{"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_02","content":"Command running in background"}]},"toolUseResult":{"stdout":"","stderr":"","interrupted":false,"backgroundTaskId":"b7k2q9"},"turnPosition":null}"#;
const SUBAGENT_STARTED: &str = r#"{"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_03","content":"launched"}]},"toolUseResult":{"status":"async_launched","agentId":"a41f0c","description":"Read the audit"}}"#;
const SUBAGENT_ANSWERED: &str = r#"{"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_04","content":"done"}]},"toolUseResult":{"status":"completed","agentId":"a41f0d","content":[]}}"#;
const MONITOR_STARTED: &str = r#"{"isSidechain":false,"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_05","content":"watching"}]},"toolUseResult":{"taskId":"m9x1","persistent":false,"timeoutMs":300000}}"#;
const ENDED_WORK: &str = r#"{"type":"queue-operation","operation":"enqueue","timestamp":"2026-12-18T16:05:00.000Z","content":"<task-notification>\n<task-id>b7k2q9</task-id>\n<task-id>__orphan_summary__:b0</task-id>\n<task-id>s3</task-id>\n<status>completed</status>\n<summary>Done</summary>\n</task-notification>"}"#;
const WORK_PROGRESS: &str = r#"{"type":"queue-operation","operation":"enqueue","content":"<task-notification>\n<task-id>m9x1</task-id>\n<event>a line</event>\n</task-notification>"}"#;
const DEQUEUED: &str = r#"{"type":"queue-operation","operation":"dequeue","content":"<task-notification>\n<task-id>a41f0c</task-id>\n<status>completed</status>\n</task-notification>"}"#;
const TIME: std::time::Duration = std::time::Duration::from_secs(5);

#[test]
fn each_row_the_notion_names_means_its_event() {
    let lines = [
        PROMPT,
        ASSISTANT,
        ENDED,
        INTERRUPTED,
        INTERRUPTED_FOR_TOOL_USE,
    ]
    .join("\n");
    assert_eq!(
        events(&lines),
        vec![
            Event::PromptSubmitted,
            Event::ContextSize(Tokens(48_210)),
            Event::TurnEnded,
            Event::Interrupted,
            Event::Interrupted,
        ]
    );
}

#[test]
fn an_error_row_that_ends_the_turn_is_its_failure_and_counts_no_tokens() {
    assert_eq!(
        events(&[PROMPT, FAILED, RECOVERED].join("\n")),
        vec![
            Event::PromptSubmitted,
            Event::Failed(Failure("You've hit your weekly limit · resets 7am".into())),
        ]
    );
}

#[test]
fn work_begun_in_the_background_starts_and_its_notice_ends_it() {
    let lines = [
        SHELL_STARTED,
        SUBAGENT_STARTED,
        SUBAGENT_ANSWERED,
        MONITOR_STARTED,
        WORK_PROGRESS,
        DEQUEUED,
        ENDED_WORK,
    ]
    .join("\n");
    assert_eq!(
        events(&lines),
        vec![
            Event::WorkStarted(WorkId("b7k2q9".into())),
            Event::WorkStarted(WorkId("a41f0c".into())),
            Event::WorkStarted(WorkId("m9x1".into())),
            Event::WorkEnded(WorkId("b7k2q9".into())),
        ]
    );
}

#[test]
fn a_follow_whose_time_passes_with_no_whole_line_is_quiet() {
    let sandbox = Sandbox::new("transcript-quiet");
    let directory = sandbox.path();
    let project = directory.join("project");
    std::fs::create_dir_all(&project).expect("a project");
    let transcripts = directory.to_str().expect("a path");
    // Not written yet: quiet.
    let brief = std::time::Duration::from_millis(100);
    assert_eq!(
        follow(transcripts, "abc", Offset(0), brief).expect("a follow"),
        None
    );
    // Written, and read to its end: quiet for its whole time, though
    // meanwhile a line that is not whole is added and the transcript of
    // another session grows.
    let line = format!("{PROMPT}\n");
    std::fs::write(project.join("abc.jsonl"), &line).expect("written");
    let read = Offset(line.len() as i64);
    let writer = {
        let project = project.clone();
        let line = line.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            std::fs::write(project.join("other.jsonl"), &line).expect("written");
            let mut grown = std::fs::OpenOptions::new()
                .append(true)
                .open(project.join("abc.jsonl"))
                .expect("append");
            std::io::Write::write_all(&mut grown, ASSISTANT.as_bytes()).expect("a part");
        })
    };
    let short = std::time::Duration::from_millis(300);
    let began = std::time::Instant::now();
    assert_eq!(
        follow(transcripts, "abc", read, short).expect("a follow"),
        None
    );
    assert!(began.elapsed() >= short);
    writer.join().expect("the writer");
    // No time at all: quiet at once.
    assert_eq!(
        follow(transcripts, "abc", read, std::time::Duration::ZERO).expect("a follow"),
        None
    );
}

#[test]
fn a_row_that_means_no_event_is_dropped() {
    let lines = [
        TOOL_RESULT,
        SIDECHAIN_PROMPT,
        SIDECHAIN_ASSISTANT,
        ASSISTANT_WITHOUT_USAGE,
        CONTINUED,
        OTHER_SYSTEM,
        SUMMARY,
        "not json",
        "",
    ]
    .join("\n");
    assert_eq!(events(&lines), Vec::<Event>::new());
}

#[test]
fn the_context_is_the_three_input_counts_and_not_the_output() {
    let usage =
        r#"{"type":"assistant","message":{"usage":{"input_tokens":3,"output_tokens":900}}}"#;
    assert_eq!(events(usage), vec![Event::ContextSize(Tokens(3))]);
}

#[test]
fn a_transcript_is_followed_after_its_offset_to_its_last_whole_line() {
    let sandbox = Sandbox::new("transcript-followed");
    let directory = sandbox.path();
    let project = directory.join("-home-li-primary");
    std::fs::create_dir_all(&project).expect("a project");
    let first = format!("{PROMPT}\n");
    let second = format!("{ASSISTANT}\n");
    // The third line is not whole yet.
    std::fs::write(project.join("abc.jsonl"), format!("{first}{second}{ENDED}"))
        .expect("a transcript");
    let transcripts = directory.to_str().expect("a path");
    let followed = follow(transcripts, "abc", Offset(0), TIME)
        .expect("a follow")
        .expect("grown");
    assert_eq!(
        followed,
        Followed {
            events: vec![Event::PromptSubmitted, Event::ContextSize(Tokens(48_210))],
            offset: Offset((first.len() + second.len()) as i64),
        }
    );
    // From where it was read to, the rest is told once it is whole.
    let mut grown = std::fs::OpenOptions::new()
        .append(true)
        .open(project.join("abc.jsonl"))
        .expect("append");
    std::io::Write::write_all(&mut grown, b"\n").expect("a newline");
    let followed = follow(transcripts, "abc", followed.offset, TIME)
        .expect("a follow")
        .expect("grown");
    assert_eq!(followed.events, vec![Event::TurnEnded]);
}

#[test]
fn the_transcript_of_another_session_is_not_followed() {
    let sandbox = Sandbox::new("transcript-other");
    let project = sandbox.path().join("project");
    std::fs::create_dir_all(&project).expect("a project");
    let line = format!("{PROMPT}\n");
    std::fs::write(project.join("other.jsonl"), &line).expect("a transcript");
    let transcripts = sandbox.path().to_str().expect("a path");
    // Its own transcript is not there: the Follow waits its time and is
    // quiet, the other session's transcript read for none of it.
    let brief = std::time::Duration::from_millis(100);
    assert_eq!(
        follow(transcripts, "abc", Offset(0), brief).expect("a follow"),
        None
    );
    assert_eq!(
        follow(transcripts, "other", Offset(0), TIME).expect("a follow"),
        Some(Followed {
            events: vec![Event::PromptSubmitted],
            offset: Offset(line.len() as i64),
        })
    );
}

#[test]
fn a_transcript_not_yet_written_is_waited_for() {
    let sandbox = Sandbox::new("transcript-waited");
    let directory = sandbox.path().to_path_buf();
    let transcripts = directory.to_str().expect("a path").to_owned();
    let writer = {
        let directory = directory.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let project = directory.join("-home-li-primary");
            std::fs::create_dir_all(&project).expect("a project");
            let path = project.join("late.jsonl");
            std::fs::write(&path, "").expect("created, still empty");
            std::thread::sleep(std::time::Duration::from_millis(200));
            std::fs::write(&path, format!("{INTERRUPTED}\n")).expect("written");
        })
    };
    let followed = follow(&transcripts, "late", Offset(0), TIME)
        .expect("a follow")
        .expect("grown");
    assert_eq!(followed.events, vec![Event::Interrupted]);
    writer.join().expect("the writer");
}
