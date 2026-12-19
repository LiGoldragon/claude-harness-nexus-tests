# Upgrades

## 0.1.1 — a revision: the claude-harness crates repinned to e94d048, the pushed 1.1.1 commit

**Nothing moves together.** No test changes and no shared library moves: the
claude-harness crates move from `2c25ce0` (1.1.0) to `e94d048`, the 1.1.1
commit on claude-harness-nexus's `notion-harness` branch, and the `[patch]`
table that pointed them at the local worktree is removed. The four crates
move together, as one git repository, and the Claude Harness package the
process scenarios run is built from the same rev.

| Greeting | 0.1.0 | 0.1.1 |
|---|---|---|
| public socket | `-6230798714045053707` | `-6230798714045053707` (unchanged) |
| meta socket | `8367832338293513020` | `8367832338293513020` (unchanged) |
| the Capsule, as the Nexus greets it | `-3614506294519479433` | `-3614506294519479433` (unchanged) |

- The greetings are those of 1.1.1, which 1.1.0 already had: nothing of the
  contract, the file format or the wire changes between `2c25ce0` and
  `e94d048`.
- `Cargo.lock` and `Cargo.nix` are regenerated for the new rev; `Cargo.nix`
  holds the claude-harness crates as git sources, with no local path.

## 0.1.0 — the tests of Claude Harness Nexus 1.1.1, in a repository of their own

The tests move here from claude-harness-nexus (audit A4, vision testing),
which removes them in 1.1.1. Nothing of what they test changes: the 75 tests
that ran there run here, and pass.

| Greeting | tested |
|---|---|
| public socket | `-6230798714045053707` |
| meta socket | `8367832338293513020` |
| the Capsule, as the Nexus greets it | `-3614506294519479433` |

- The workspace is on the build base, as claude-harness-nexus is, and takes
  the claude-harness crates by git at the pinned rev and the shared libraries
  at the pins that repository uses. Until the 1.1.1 commit is pushed, a
  `[patch]` points the claude-harness crates at the local worktree; 0.1.1
  pins them at `e94d048`, that commit once pushed, and drops the `[patch]`.
- Every test goes through a crate's public surface or a binary of the package
  built from the pinned rev. The daemon's tests run over its public `Emitter`
  and `Capsuling`, the scripts local types; what they read inside the crate
  before, they read through `Claude::sessions_followed`,
  `Claude::resets_in_progress` and `Subscribers::subscriptions_held`, which
  claude-harness-nexus 1.1.1 exposes. The test that a transcript of another
  session is not found reads it through `follow`.
- Each scenario on the filesystem holds a `Sandbox`, removed when it ends.
- The configuration tool's tests run it from the package
  (`CLAUDE_HARNESS_NEXUS_PACKAGE`), as the flake sets it.
- `proof/live-claude.sh`, the live proof, moves here; its bin directory is
  the package's.
