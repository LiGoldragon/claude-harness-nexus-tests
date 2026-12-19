//! The Matrix and the file it is kept in, through the public surface of
//! `claude-harness-nexus-wire`: what is written is what is read, a file of an
//! earlier format is refused, and the first Matrix is created only where
//! there is none. Each scenario on the filesystem is in a sandbox of its own.

use capsule::signal::{Directory, Milliseconds, Model, Pane, PaneId, QuintupleEffort, Session};
use claude_harness::matrix::{Configuration, Kept, Resets, Sessions};
use claude_harness::signal::Observed;
use claude_harness_nexus_tests::Sandbox;
use claude_harness_nexus_wire::matrix_file::{Matrix, MatrixFile, MatrixFileError};
use claude_harness_nexus_wire::MATRIX_FILE_NAME;
use harness::{Offset, SessionId, State, Tokens, Transcripts, WorkId};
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

/// The file written beside the Matrix file, which becomes it.
fn beside(sandbox: &Sandbox) -> std::path::PathBuf {
    sandbox.path().join(format!("{MATRIX_FILE_NAME}.next"))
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
    assert!(!beside(&sandbox).exists());
}

#[test]
fn a_matrix_that_moved_only_its_offsets_is_not_changed_beyond_them() {
    let mut written = matrix();
    written.sessions.0.push(kept());
    let mut held = written.clone();
    held.sessions.0[0].offset = Offset(4096);
    assert!(!held.changed_beyond_offsets(&written));
    let mut worked = held.clone();
    worked.sessions.0[0]
        .work_id_vector
        .push(WorkId("b2".into()));
    assert!(worked.changed_beyond_offsets(&written));
    let mut working = held.clone();
    working.sessions.0[0].observed.tokens = Tokens(60_000);
    assert!(working.changed_beyond_offsets(&written));
    let mut waiting = held.clone();
    waiting.resets.0.push(SessionId("other".into()));
    assert!(waiting.changed_beyond_offsets(&written));
    assert!(matrix().changed_beyond_offsets(&written));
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
    assert!(!beside(&sandbox).exists());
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
