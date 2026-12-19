//! The tool that writes the Nexus's first Matrix file, run from the Claude
//! Harness package: the archive it writes is the one the Nexus reads, and it
//! writes none where one is there. Each scenario is in a sandbox of its own.

use capsule::signal::{Milliseconds, Session};
use claude_harness::matrix::Configuration;
use claude_harness_nexus_tests::{package_binary, Sandbox};
use claude_harness_nexus_wire::matrix_file::MatrixFile;
use harness::{SessionId, Transcripts};
use std::process::Command;

fn tool(arguments: &[&str]) -> std::process::Output {
    Command::new(package_binary("claude-harness-configuration"))
        .args(arguments)
        .output()
        .expect("run the tool")
}

/// The names in a directory, in order.
fn names(directory: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .expect("the directory")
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

fn configuration() -> Configuration {
    Configuration {
        transcripts: Transcripts("/home/li/.claude/projects".into()),
        session: Session("main".into()),
        milliseconds: Milliseconds(60_000),
    }
}

#[test]
fn the_file_it_writes_is_the_matrix_the_nexus_reads() {
    let sandbox = Sandbox::new("configuration-written");
    let directory = sandbox.path();
    let file = directory.join(claude_harness_nexus_wire::MATRIX_FILE_NAME);
    let output = tool(&[
        file.to_str().expect("path"),
        "{ /home/li/.claude/projects main 60000 }",
    ]);
    assert!(output.status.success(), "{output:?}");
    let matrix = MatrixFile::at(&file).read().expect("the archive");
    assert_eq!(matrix.configuration, configuration());
    assert!(matrix.sessions.0.is_empty() && matrix.resets.0.is_empty());
    // What it staged the file in became the file: nothing else is left.
    assert_eq!(
        names(directory),
        vec![claude_harness_nexus_wire::MATRIX_FILE_NAME.to_string()]
    );
}

#[test]
fn a_file_that_is_there_is_refused_and_left_as_it_is() {
    let sandbox = Sandbox::new("configuration-kept");
    let directory = sandbox.path();
    let path = directory.join(claude_harness_nexus_wire::MATRIX_FILE_NAME);
    let file = MatrixFile::at(&path);
    let mut kept = claude_harness_nexus_wire::matrix_file::Matrix::of(configuration());
    kept.resets.0.push(SessionId("5c81d2f7".into()));
    file.write(&kept).expect("a file");
    let output = tool(&[
        path.to_str().expect("path"),
        "{ /other/projects side 1000 }",
    ]);
    assert!(!output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("a Matrix is there already"),
        "{output:?}"
    );
    assert_eq!(file.read().expect("the archive"), kept);
}

#[test]
fn what_is_not_a_configuration_writes_nothing() {
    let sandbox = Sandbox::new("configuration-refused");
    let directory = sandbox.path();
    let file = directory.join(claude_harness_nexus_wire::MATRIX_FILE_NAME);
    let refused = tool(&[
        file.to_str().expect("path"),
        "{ /home/li/.claude/projects main }",
    ]);
    assert!(!refused.status.success());
    assert!(!file.exists());
    assert!(!tool(&[]).status.success());
}

#[test]
fn a_follow_time_of_zero_or_less_writes_nothing() {
    let sandbox = Sandbox::new("configuration-follow-time");
    let directory = sandbox.path();
    let file = directory.join(claude_harness_nexus_wire::MATRIX_FILE_NAME);
    for time in ["0", "-1"] {
        let output = tool(&[
            file.to_str().expect("path"),
            &format!("{{ /home/li/.claude/projects main {time} }}"),
        ]);
        assert!(!output.status.success(), "{time}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("Follow time"),
            "{time}: {output:?}"
        );
        assert!(!file.exists());
        assert!(names(directory).is_empty());
    }
}
