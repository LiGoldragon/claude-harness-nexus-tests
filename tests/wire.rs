//! The Claude Harness Nexus's wire, through the public surface of
//! `claude-harness-nexus-wire`: the names of its sockets, the socket of the
//! Capsule it calls, and the name of its Matrix file.

use shared_translator::placement::{runtime_path, Place, PlaceName, Runtime, State};

#[test]
fn sockets_are_named_after_the_claude_harness_nexus() {
    let names = claude_harness_nexus_wire::socket_names();
    assert_eq!(names.public_nexus_socket.0, "claude-harness.sock");
    assert_eq!(names.meta_nexus_socket.0, "claude-harness-meta.sock");
    assert_eq!(
        names.public_translator_socket.0,
        "claude-harness-translator.sock"
    );
    assert_eq!(
        names.meta_translator_socket.0,
        "claude-harness-meta-translator.sock"
    );
}

#[test]
fn the_capsule_is_called_on_its_own_public_socket_in_the_place() {
    let place = Place {
        place_name: PlaceName("main".into()),
        runtime: Runtime("/example/run".into()),
        state: State("/example/state".into()),
    };
    let socket = claude_harness_nexus_wire::capsule_socket(&place);
    assert_eq!(socket.file_name().unwrap(), "capsule.sock");
    assert_eq!(socket.parent(), Some(runtime_path(&place).as_path()));
}

#[test]
fn the_matrix_file_is_named_for_the_claude_harness() {
    assert_eq!(
        claude_harness_nexus_wire::MATRIX_FILE_NAME,
        "claude-harness-matrix.signal"
    );
}
