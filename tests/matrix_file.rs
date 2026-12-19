//! The Matrix and the file it is kept in, through the public surface of
//! `claude-harness-nexus-wire`: what is written is what is read, what a
//! session's rows tell is not a change to write, a file of an earlier format
//! is refused, the first Matrix is created only where there is none, and no
//! writer touches a file beside the Matrix it does not stage in itself. Each
//! scenario on the filesystem is in a sandbox of its own.

use capsule::signal::{Directory, Milliseconds, Model, Pane, PaneId, QuintupleEffort, Session};
use claude_harness::matrix::{Configuration, Kept, Resets, Sessions};
use claude_harness::signal::Observed;
use claude_harness_nexus_tests::Sandbox;
use claude_harness_nexus_wire::matrix_file::{Matrix, MatrixFile, MatrixFileError};
use claude_harness_nexus_wire::MATRIX_FILE_NAME;
use harness::{Flow, Offset, SessionId, State, Tokens, Transcripts, WorkId};
use loom::{Aspect, Domain, Faculty, ThreadName};
use signal::{ByteViewable, Signalizable};

fn matrix() -> Matrix {
    Matrix::of(Configuration {
        transcripts: Transcripts("/example/claude/projects".into()),
        session: Session("main".into()),
        milliseconds: Milliseconds(60_000),
    })
}

fn kept() -> Kept {
    Kept {
        observed: Observed {
            session_id: SessionId("5c81d2f7-3a06-4e9b-b1d4-08f7a2c6e935".into()),
            thread_name: ThreadName {
                domain: Domain("Capsule".into()),
                aspect: Aspect::Spiritual(Faculty("Design".into())),
            },
            model: Model::Opus(QuintupleEffort::High),
            state: State::Dry,
            tokens: Tokens(48_210),
            pane_option: Some(Pane {
                session: Session("main".into()),
                pane_id: PaneId("7".into()),
            }),
        },
        directory: Directory("/home/li/primary".into()),
        offset: Offset(1024),
        work_id_vector: vec![WorkId("b1".into())],
    }
}

/// The names in the sandbox, in order.
fn names(sandbox: &Sandbox) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(sandbox.path())
        .expect("the sandbox")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a name")
        })
        .collect();
    names.sort();
    names
}

/// The Matrix file's name alone: what a writer staged in became the file.
fn the_matrix_file_alone() -> Vec<String> {
    vec![MATRIX_FILE_NAME.to_string()]
}

#[test]
fn the_matrix_written_is_the_matrix_read_with_its_sessions_and_its_resets() {
    let sandbox = Sandbox::new("matrix-round");
    let file = MatrixFile::in_state(sandbox.path());
    let mut held = matrix();
    held.sessions.0.push(kept());
    held.resets
        .0
        .push(SessionId("5c81d2f7-3a06-4e9b-b1d4-08f7a2c6e935".into()));
    file.write(&held).expect("written");
    assert_eq!(file.read().expect("read"), held);
    assert_eq!(names(&sandbox), the_matrix_file_alone());
}

#[test]
fn what_a_sessions_rows_tell_is_no_change_beyond_them_and_what_cannot_be_read_again_is() {
    let mut written = matrix();
    written.sessions.0.push(kept());
    // A row moves the state, the tokens, the work in flight and the offset:
    // none of them is a change to write.
    let mut held = written.clone();
    held.sessions.0[0].offset = Offset(4096);
    held.sessions.0[0].observed.state = State::Flowing(Flow::Waiting);
    held.sessions.0[0].observed.tokens = Tokens(60_000);
    held.sessions.0[0].work_id_vector.push(WorkId("b2".into()));
    assert!(!held.changed_beyond_rows(&written));
    // Its harness up or down, a reset kept or done, a session kept or kept
    // no more, a configuration: each is.
    let mut down = held.clone();
    down.sessions.0[0].observed.pane_option = None;
    assert!(down.changed_beyond_rows(&written));
    let mut waiting = held.clone();
    waiting.resets.0.push(SessionId("other".into()));
    assert!(waiting.changed_beyond_rows(&written));
    let mut joined = held.clone();
    joined.sessions.0.push(kept());
    assert!(joined.changed_beyond_rows(&written));
    assert!(matrix().changed_beyond_rows(&written));
    let mut configured = held.clone();
    configured.configuration.session = Session("side".into());
    assert!(configured.changed_beyond_rows(&written));
}

#[test]
fn a_file_of_an_earlier_format_is_refused_and_left_as_it_is() {
    let sandbox = Sandbox::new("matrix-earlier");
    let file = MatrixFile::in_state(sandbox.path());
    // The 1.0 format: a configuration of the transcripts and the Session
    // alone, which this Nexus does not read.
    #[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
    struct EarlierConfiguration {
        transcripts: Transcripts,
        session: Session,
    }
    #[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
    struct Earlier {
        configuration: EarlierConfiguration,
        sessions: Sessions,
        resets: Resets,
    }
    let earlier = Earlier {
        configuration: EarlierConfiguration {
            transcripts: Transcripts("/example/claude/projects".into()),
            session: Session("main".into()),
        },
        sessions: Sessions(vec![kept()]),
        resets: Resets(vec![SessionId(
            "5c81d2f7-3a06-4e9b-b1d4-08f7a2c6e935".into(),
        )]),
    };
    let bytes = earlier.signalize().expect("archived").bytes().to_vec();
    let path = sandbox.path().join(MATRIX_FILE_NAME);
    std::fs::write(&path, &bytes).expect("written");
    assert!(matches!(
        file.read(),
        Err(MatrixFileError::Unarchived { .. })
    ));
    assert_eq!(std::fs::read(&path).expect("read"), bytes);
}

#[test]
fn the_first_matrix_is_created_only_where_there_is_none() {
    let sandbox = Sandbox::new("matrix-created");
    let file = MatrixFile::in_state(sandbox.path());
    file.create(&matrix()).expect("created");
    assert_eq!(file.read().expect("read"), matrix());
    let mut other = matrix();
    other.sessions.0.push(kept());
    assert!(matches!(
        file.create(&other),
        Err(MatrixFileError::Present { .. })
    ));
    assert_eq!(file.read().expect("read"), matrix());
    assert_eq!(names(&sandbox), the_matrix_file_alone());
}

#[test]
fn creating_the_first_matrix_leaves_the_file_the_nexus_stages_in_alone() {
    let sandbox = Sandbox::new("matrix-created-staging");
    let file = MatrixFile::in_state(sandbox.path());
    // A Nexus's write in flight: its Matrix file, and a file beside it, as
    // the one it stages the next Matrix in.
    let mut held = matrix();
    held.sessions.0.push(kept());
    file.write(&held).expect("written");
    let staging = sandbox.path().join(format!("{MATRIX_FILE_NAME}.next"));
    let staged = b"the Nexus's next Matrix, being written";
    std::fs::write(&staging, staged).expect("staged");
    // The tool finds a Matrix there, and touches nothing.
    assert!(matches!(
        file.create(&matrix()),
        Err(MatrixFileError::Present { .. })
    ));
    assert_eq!(std::fs::read(&staging).expect("staged"), staged);
    assert_eq!(file.read().expect("read"), held);
    // Where there is no Matrix file, the tool stages its own in a file of
    // its own, and leaves the other alone.
    std::fs::remove_file(sandbox.path().join(MATRIX_FILE_NAME)).expect("removed");
    file.create(&matrix()).expect("created");
    assert_eq!(file.read().expect("read"), matrix());
    assert_eq!(std::fs::read(&staging).expect("staged"), staged);
    assert_eq!(
        names(&sandbox),
        vec![
            MATRIX_FILE_NAME.to_string(),
            format!("{MATRIX_FILE_NAME}.next")
        ]
    );
}

#[test]
fn a_rewrite_leaves_alone_every_file_beside_the_matrix_it_did_not_stage_in() {
    let sandbox = Sandbox::new("matrix-rewrite-beside");
    let file = MatrixFile::in_state(sandbox.path());
    file.write(&matrix()).expect("written");
    // Files beside the Matrix, of names a writer might once have staged in:
    // no writer stages under a name written in its code, so none is touched.
    let beside = [
        format!("{MATRIX_FILE_NAME}.next"),
        format!("{MATRIX_FILE_NAME}.created-1"),
    ];
    for name in &beside {
        std::fs::write(sandbox.path().join(name), name.as_bytes()).expect("beside");
    }
    let mut held = matrix();
    held.sessions.0.push(kept());
    file.write(&held).expect("rewritten");
    assert_eq!(file.read().expect("read"), held);
    for name in &beside {
        assert_eq!(
            std::fs::read(sandbox.path().join(name)).expect("left alone"),
            name.as_bytes()
        );
    }
    let mut expected = vec![MATRIX_FILE_NAME.to_string()];
    expected.extend(beside);
    expected.sort();
    assert_eq!(names(&sandbox), expected);
}

#[test]
fn what_is_not_a_matrix_is_not_read() {
    let sandbox = Sandbox::new("matrix-garbage");
    let file = MatrixFile::in_state(sandbox.path());
    assert!(!file.exists());
    assert!(matches!(
        file.read(),
        Err(MatrixFileError::Unreachable { .. })
    ));
    std::fs::write(sandbox.path().join(MATRIX_FILE_NAME), b"nothing").expect("written");
    assert!(matches!(
        file.read(),
        Err(MatrixFileError::Unarchived { .. })
    ));
}

#[test]
fn a_matrix_whose_follow_time_is_zero_or_less_is_not_read() {
    let sandbox = Sandbox::new("matrix-follow-time-read");
    let file = MatrixFile::in_state(sandbox.path());
    for milliseconds in [0, -60_000] {
        let mut held = matrix();
        held.configuration.milliseconds = Milliseconds(milliseconds);
        // The Nexus alone writes a file, and it never writes this one: the
        // bytes are what a configuration made some other way would leave.
        let bytes = held.signalize().expect("archived").bytes().to_vec();
        std::fs::write(sandbox.path().join(MATRIX_FILE_NAME), &bytes).expect("written");
        assert!(
            matches!(
                file.read(),
                Err(MatrixFileError::FollowTimeNotKept { milliseconds: not_kept, .. })
                    if not_kept == Milliseconds(milliseconds)
            ),
            "Follow time {milliseconds}"
        );
    }
    let mut kept_least = matrix();
    kept_least.configuration.milliseconds = Milliseconds(1);
    file.write(&kept_least).expect("written");
    assert_eq!(file.read().expect("read"), kept_least);
}

#[test]
fn a_first_matrix_whose_follow_time_is_zero_or_less_is_not_created() {
    let sandbox = Sandbox::new("matrix-follow-time-created");
    let file = MatrixFile::in_state(sandbox.path());
    for milliseconds in [0, -1] {
        let mut held = matrix();
        held.configuration.milliseconds = Milliseconds(milliseconds);
        assert!(matches!(
            file.create(&held),
            Err(MatrixFileError::FollowTimeNotKept { .. })
        ));
        assert!(!file.exists());
        assert!(names(&sandbox).is_empty());
    }
}
