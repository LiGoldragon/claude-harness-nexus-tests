# Claude Harness Nexus tests

The tests of the [Claude Harness Nexus](https://github.com/LiGoldragon/claude-harness-nexus)
1.2.0, apart from its code. They run through the public surface of its crates
(`claude-harness-contract`, `claude-harness-nexus-wire`,
`claude-harness-nexus`, `claude-harness-nexus-translator`), taken by git at
the one rev the workspace pins, and through the Claude Harness package built
from that same rev. Each scenario that touches the filesystem holds a
`Sandbox` (`src/lib.rs`): a directory of its own under the temporary
directory, removed when the scenario ends.

The pin is written in the workspace dependencies of `Cargo.toml`: `9840ec9`,
the claude-harness-nexus commit of 1.2.0, pushed to its `notion-harness`
branch. The four crates are taken by git at that rev.
The shared libraries are pinned at the revs the claude-harness-nexus
repository holds: the Capsule's contract at capsule-nexus `f779ba5` (1.3.1),
the Loom's library 1.3.0 at signal-message-nexus `865d0e4`, the harness
library 1.1.0 at `66a018e`, signal 18.0.0 at `1ba7c85`, nexus 0.18.0 at
`b066d9d`, the translator root at `6c878ba` and its contract and serving at
`ff0629a`, and datom-codec. The greetings are read as
`<X as Greeting>::GREETING` and a type's own digest as
`<X as Contracted>::CONTRACT_DIGEST`; no per-file `DIGEST` exists.

A new claude-harness-nexus commit is tested by changing that rev, then
`cargo metadata` (it re-resolves the lock for the four crates) and `nix run
github:LiGoldragon/build-base#crate2nix -- generate` (`Cargo.nix`).

## What runs

- `tests/contract.rs`: the greeting of each socket, what the public
  contract's digest covers, the Capsule's greeting, and the refusal of a peer
  on another contract.
- `tests/wire.rs`: the socket names, the Capsule's socket in a place, and the
  Matrix file's name.
- `tests/matrix_file.rs`: the Matrix written and read, what a session's rows
  tell being no change to write, a file of an earlier format refused, the
  first Matrix created only where there is none, and no writer touching a
  file beside the Matrix it did not stage in itself.
- `tests/subscribers.rs`: what a subscriber is told, the newest change of
  each session alone, and every failure.
- `tests/daemon.rs`: the Nexus (`Claude`) answering the public and the meta
  signal over a scripted emitter and a scripted Capsule. What it holds is read
  as it tells it: through its own signal (each answer, a `List`, a
  `Subscribe`'s sessions and its stream), through what it emits and calls the
  Capsule with, and through the Matrix file it writes; a loop that ended is
  seen by no Follow coming after it. And `CapsuleLane` calling a Capsule on a
  socket of its own.
- `tests/process.rs`: the Nexus as a process of the Claude Harness package,
  started with a bootstrap frame on its standard input: it does not start on a
  Matrix whose Follow time is zero or less, and opens no socket.
- `tests/transcript.rs` (feature `text`): Claude's transcript rows read into
  events, and a transcript followed, waited for, found and remembered.
- `tests/minting.rs` (feature `text`): a minted session id.
- `tests/datoms.rs` (feature `text`): the inputs and outputs of the Notion's
  "By hand", read and written as datoms.
- `tests/configuration.rs` (feature `text`): the tool that writes the first
  Matrix file, run from the Claude Harness package.
- `proof/live-claude.sh`: the live proof, run by hand on a herdr session of
  its own with a Capsule pair; it starts a real Claude on `Haiku.Low`, a
  billed turn. It has not been run.

## Running

```sh
nix build --no-link -L .#checks.x86_64-linux.default            # every test, with every feature
CLAUDE_HARNESS_NEXUS_PACKAGE=$(nix build --no-link --print-out-paths .#claude-harness) \
  cargo test --locked --all-features                             # by hand
```

The scenario that runs a process of the package needs
`CLAUDE_HARNESS_NEXUS_PACKAGE`, its directory; the flake sets it for each
check.
