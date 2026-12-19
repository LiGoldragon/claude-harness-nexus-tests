//! The Claude Harness Nexus as a process of the Claude Harness package, started
//! the way its pair launcher starts it: a bootstrap frame on its standard
//! input, and its Matrix file in its place's state directory. The Nexus does
//! not start without a Matrix it keeps: one whose Follow time is zero or less
//! is refused at start, as `MatrixFile::read` refuses it, and the Nexus opens
//! no socket. Each scenario is in a sandbox of its own.

use capsule::signal::{Milliseconds, Session};
use claude_harness::matrix::Configuration;
use claude_harness_nexus_tests::{package_binary, Sandbox};
use claude_harness_nexus_wire::matrix_file::{Matrix, MatrixFile};
use claude_harness_nexus_wire::MATRIX_FILE_NAME;
use harness::Transcripts;
use nexus_exchange::{
    Admission, FrameCapacityBytes, FrameDeadlineMilliseconds, RetryDelayMilliseconds,
};
use nexus_serving::{InstanceId, NexusBootstrap};
use shared_translator::placement::{runtime_path, state_path, Place, PlaceName, Runtime, State};
use shared_translator::{PeerIdentity, ProcessId, UserId};
use signal::{ByteViewable, FrameCapacity, FrameWriting, Signalizable};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// How long a scenario waits for what the process does on its own.
const PATIENCE: Duration = Duration::from_secs(20);

fn place(sandbox: &Sandbox) -> Place {
    Place {
        place_name: PlaceName("claude-tests".into()),
        runtime: Runtime(sandbox.path().join("run").to_str().expect("path").into()),
        state: State(sandbox.path().join("state").to_str().expect("path").into()),
    }
}

fn matrix(milliseconds: i64) -> Matrix {
    Matrix::of(Configuration {
        transcripts: Transcripts("/example/claude/projects".into()),
        session: Session("main".into()),
        milliseconds: Milliseconds(milliseconds),
    })
}

/// A Matrix file in the place's state directory, as a configuration made some
/// other way than the tool would leave it: the archive of the Matrix as it is,
/// whatever its Follow time.
fn matrix_left(place: &Place, matrix: &Matrix) -> Vec<u8> {
    let state = state_path(place);
    std::fs::create_dir_all(&state).expect("the state directory");
    let bytes = matrix.signalize().expect("archived").bytes().to_vec();
    std::fs::write(state.join(MATRIX_FILE_NAME), &bytes).expect("the Matrix file");
    bytes
}

/// What the process ended with, waited for no longer than the patience a
/// scenario has; one that is still running then is killed, and the scenario
/// fails.
fn ended(mut child: Child) -> std::process::Output {
    let begun = Instant::now();
    while child.try_wait().expect("the Nexus").is_none() {
        if begun.elapsed() > PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the Nexus did not end");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().expect("the Nexus ends")
}

/// The Nexus started in the place: the bootstrap frame is written to its
/// standard input, which is then closed.
fn started(sandbox: &Sandbox, place: &Place) -> Child {
    let bootstrap = NexusBootstrap {
        place: place.clone(),
        admission: Admission {
            frame_deadline_milliseconds: FrameDeadlineMilliseconds(1_000),
            frame_capacity_bytes: FrameCapacityBytes(1 << 20),
            retry_delay_milliseconds: RetryDelayMilliseconds(5),
        },
        peer_identity: PeerIdentity {
            user_id: UserId(i64::from(
                std::fs::metadata(sandbox.path())
                    .expect("the sandbox")
                    .uid(),
            )),
            process_id: ProcessId(i64::from(std::process::id())),
        },
        instance_id: InstanceId("0123456789abcdef0123456789abcdef".into()),
    };
    let mut frame = Vec::new();
    frame
        .write_frame(
            &bootstrap.signalize().expect("bootstrap"),
            FrameCapacity::from(signal::MAXIMUM_SIGNAL_BYTES),
        )
        .expect("the bootstrap frame");
    let mut child = Command::new(package_binary("claude-harness-nexus"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the Nexus");
    let mut input = child.stdin.take().expect("its standard input");
    input.write_all(&frame).expect("the bootstrap written");
    drop(input);
    child
}

#[test]
fn a_matrix_whose_follow_time_is_zero_or_less_keeps_the_nexus_from_starting() {
    for milliseconds in [0, -60_000] {
        let sandbox = Sandbox::new("process-zero");
        let place = place(&sandbox);
        let left = matrix_left(&place, &matrix(milliseconds));
        // It ends at once, and not well, without a socket.
        let output = ended(started(&sandbox, &place));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "Follow time {milliseconds}: {output:?}"
        );
        assert!(
            stderr.contains("Claude Harness Nexus has no configuration")
                && stderr.contains("Follow time"),
            "Follow time {milliseconds}: {stderr}"
        );
        let runtime = runtime_path(&place);
        let opened = std::fs::read_dir(&runtime)
            .map(|entries| entries.count())
            .unwrap_or(0);
        assert_eq!(opened, 0, "Follow time {milliseconds}: a socket was opened");
        // The file is as it was left: the Nexus wrote nothing.
        assert_eq!(
            std::fs::read(state_path(&place).join(MATRIX_FILE_NAME)).expect("the Matrix file"),
            left
        );
        assert!(MatrixFile::in_state(&state_path(&place)).read().is_err());
    }
}

#[test]
fn a_matrix_whose_follow_time_is_kept_lets_the_nexus_start_and_open_its_public_socket() {
    let sandbox = Sandbox::new("process-kept");
    let place = place(&sandbox);
    matrix_left(&place, &matrix(1));
    let mut child = started(&sandbox, &place);
    let socket = runtime_path(&place).join(
        &claude_harness_nexus_wire::socket_names()
            .public_nexus_socket
            .0,
    );
    let begun = Instant::now();
    let opened = loop {
        if socket.exists() {
            break true;
        }
        if child.try_wait().expect("the Nexus").is_some() || begun.elapsed() > PATIENCE {
            break false;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let ended = child.try_wait().expect("the Nexus");
    let _ = child.kill();
    let output = child.wait_with_output().expect("the Nexus ends");
    assert!(
        opened,
        "the Nexus did not open its public socket (ended: {ended:?}): {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
