# Upgrades

## 0.2.1 — a revision: the contract test gap of the 98s8 audit, finding 5

**Nothing moves together.** The code is not changed, and the pin stays at
`9840ec9` (claude-harness-nexus 1.2.0). The greetings stay as 0.2.0 has them
(public `6725063809296361532`, meta `6180509897925633680`, the Capsule
`1933157206963538476`).

- `tests/contract.rs`: finding 5 said the scenario on what the public
  contract covers asserted the composition of the public `Input` but not of
  its `Output`. It now pins the public `Output`'s digest (base
  `-8907811970886434447`) composed with the digests of the types it names, in
  the order the generated `signal.rs` names them: the session's id, `Observed`
  three times (`Listed`, `Subscribed`, `Changed`), the session's id and the
  `Failure` of `Failed`, and `nexus::Unobserved`. The same gap held for the
  meta signal, whose `Input` and `Output` were pinned by their greeting only:
  the scenario now pins the meta `Set` (base `7132268742214579919`, composed
  with `Transcripts`, `Session` and `Milliseconds`), the meta `Input` (base
  `6662815775755083738`) and the meta `Output` (base `1680212034508709934`),
  each composed with the `Set`'s digest.
- `Cargo.lock` and `Cargo.nix` are regenerated for the version.

## 0.2.0 — the repin of 82n3: the tests of claude-harness-nexus 1.2.0 (Ethos Zero 52.0.1, Signal 18, Nexus 0.18, Translator 0.14.1, Capsule 1.3.1)

**Move all peers together; a 1.1.8 peer does not greet.** The greetings move
(the Claude Harness Nexus 1.2.0's own, and the Capsule as it greets it):

| Greeting | 0.1.6 (Claude 1.1.8) | 0.2.0 (Claude 1.2.0) |
|---|---|---|
| public socket | `7020226852824623144` | `6725063809296361532` |
| meta socket | `8580158156383025873` | `6180509897925633680` |
| the Capsule, as the Nexus greets it | `3201765465725208255` | `1933157206963538476` (Capsule 1.3.1) |

The Matrix file's shape does not move: no subversion is cut, and the
scenarios of `tests/matrix_file.rs` are as they were. The predecessors'
greetings are refused by 1.2.0; this repository keeps no list of refused
predecessors, so none is added.

- `tests/contract.rs`: the per-file `DIGEST` reads are gone. A greeting is read
  as `<X as Greeting>::GREETING` and a type's own digest as
  `<X as Contracted>::CONTRACT_DIGEST`; `Greeting` is imported beside
  `Contracted`. The pinned greetings above are updated. The scenario on what
  the public contract covers now pins the `Input`'s own digest (base
  `4511239700451756163`, composed with the digests of the harness's, the
  Loom's and the Capsule's types it names) and the greeting as the `Input`'s
  digest composed with the `Output`'s, for the public and the meta signal.
  A refused peer is told the current greeting.
- `tests/daemon.rs`: the emission's request `Follow_Data` is `Follow`. The
  scripted Capsule on a socket reads the greeting through `signal::Greeting`,
  imported as `GreetingTrait` because the module's own `enum Greeting`
  (`Settled`, `Refused`) would collide with it.
- **Pins.** Claude Harness: the rev of its four crates is `9840ec9`
  (claude-harness-nexus 1.2.0, on its `notion-harness` branch), was `f5c8b02`.
  signal 18.0.0 (`1ba7c85`), nexus 0.18.0 and nexus-exchange, nexus-serving
  (`b066d9d`), translator root `6c878ba`, and translator-contract 0.7.0 and
  translator-serving 0.15.2 together at `ff0629a`; harness-nexus-library 1.1.0
  (`66a018e`); capsule-contract 1.3.1 (`f779ba5`); `loom` from
  signal-message-nexus `865d0e4` (loom 1.3.0, message 0.2.0), in place of
  message-nexus `78a777c`; datom-codec unchanged. ethos-zero 52.0.1
  (`ffd49c2`) enters the lock through the pinned crates; the repository names
  it nowhere. `Cargo.lock` and `Cargo.nix` are regenerated, and the flake's
  description names 1.2.0.

## 0.1.6 — a revision: the tests ready for claude-harness-nexus 1.1.8 (Capsule 1.2.5, message-nexus 78a777c (Message Nexus 0.2.0; message 0.1.0, loom 1.2.0))

**Nothing moves together** but the code under test, claude-harness-nexus
1.1.8. The greetings stay as 0.1.5 has them (public `7020226852824623144`,
meta `8580158156383025873`, the Capsule `3201765465725208255`). No scenario
is changed or added.

- **Pins.** The workspace pin of the four claude-harness-nexus crates is
  `f5c8b02` (claude-harness-nexus 1.1.8, Claude 1.1.8), was `2d36904`. The
  tests' own capsule-contract is repinned to capsule-nexus `e536d5d` (1.2.5,
  was `e2edf14`), and `loom` to message-nexus `78a777c` (Message Nexus 0.2.0;
  message 0.1.0, loom 1.2.0; was `2192306`); the other pins are unchanged.
  `Cargo.lock` and `Cargo.nix` are regenerated.

## 0.1.5 — a revision: the tests of claude-harness-nexus 1.1.7 (harness-nexus 1.6.0, what Claude's transcript tells)

**Nothing moves together** but the code under test, claude-harness-nexus
1.1.7. The greetings stay as 0.1.4 has them (public `7020226852824623144`,
meta `8580158156383025873`, the Capsule `3201765465725208255`).

- `tests/transcript.rs`: a monitor's `toolUseResult` of `taskId`,
  `persistent` and `timeoutMs` and one more key is no `WorkStarted`; a Failed
  row whose `message.content` is a plain string is not taken as the failure
  (the failure is empty), and a Failed row with no `message` is no `Failed`.
- **Pin.** `2d36904` (claude-harness-nexus 1.1.7, Claude 1.1.7) in the
  workspace dependencies, pushed to its `notion-harness` branch; the temporary
  `[patch]` to the worktree is removed. The shared libraries' pins are
  unchanged. `Cargo.lock` and `Cargo.nix` are regenerated.

## 0.1.4 — a revision: the test gaps of the bqvi audit, finding 3 (Claude)

**Nothing moves together.** The code is not changed: the pin stays at
`abd7ff9` (claude-harness-nexus 1.1.6), and every added scenario passes on it.
The greetings stay as 0.1.2 has them (public `7020226852824623144`, meta
`8580158156383025873`, the Capsule `3201765465725208255`). Six scenarios are
added for what the audit named as untested.

- `tests/process.rs` (new): the Nexus refusing to start, as a process of the
  Claude Harness package given a bootstrap frame on its standard input. A
  Matrix file whose Follow time is zero or less (`0`, `-60000`) ends the
  process with an error naming "no configuration" and the Follow time, opens
  no socket and leaves the file as it was; a Follow time above zero starts it,
  and its public socket opens.
- `tests/daemon.rs`: an End that lands while a reset starts its pane has that
  pane closed again and the session stays gone, as the Stop of the same
  moment already did; a List asked while a session holds a pane leaves alone
  the pane a reset started after the List asked, though the Capsule lists
  none; a List where one Capsule Session gives no answer (`Unanswered` or
  `Unsubmitted`) tells its sessions as they were and reads the other
  Session's anew, either one being the silent one; a Follow that goes
  `Unobserved` ends the loop with the session as it was, and the next List,
  Resume, HarnessReset and Configure.Transcripts each follows it again (every
  other scenario ends a loop with `Unfollowed`). The scripted emitter now
  answers a Follow with what the test sends or with `Unobserved`
  (`Answers`).

## 0.1.3 — a revision: the tests of claude-harness-nexus 1.1.6 (audit 6nbp N8)

**Nothing else moves together.** The four claude-harness crates move from
`35f2946` (1.1.5) to `abd7ff9` (1.1.6), taken by git as one repository. The
tests of 1.1.6 cover the translator, which no longer refuses the ids opening
`__orphan_summary__:` or `s`; it ends every task id of a notice that holds a
status, and an end of work never started changes nothing. The greetings
stay as 0.1.2 has them (public `7020226852824623144`, meta
`8580158156383025873`, the Capsule `3201765465725208255`).

- Four scenarios are added, from rows redacted as real transcripts write
  them, and one is changed. `tests/transcript.rs`: work whose id begins with
  `s` that was started is ended, its session resting with it; the end of work
  never started changes nothing, in a session waiting, working or at rest; an
  `__orphan_summary__` id changes nothing, and the real ids beside it end.
  `tests/daemon.rs`: the end of work never started is told no change, and the
  end of work kept rests the session. In `work_begun_in_the_background_starts_and_its_notice_ends_it`
  the notice no longer carries the ids the old rule dropped. The first
  transcript scenario of the three fails on 1.1.5 (`35f2946`), where an `s`
  id is never ended, and the orphan one fails there too, where the marker is
  dropped from the events; the end of never-started work passes on both, which
  is the library's own behaviour kept.

## 0.1.2 — a revision: a Follow time of zero or less is not kept; the real Loom library and Capsule 1.2.4

**Nothing moves together.** The tests of claude-harness-nexus 1.1.3, 1.1.4 and 1.1.5. 1.1.3
refuses a Follow time of zero or less (harness-nexus 1.4.0) and takes the
Capsule 1.2.4 and the real `loom` and `message` of message-nexus. The shared
libraries move to the code's pins: capsule-nexus `e2edf14` and message-nexus
`2192306` (`loom`), in place of capsule-nexus `7710542`. The greetings move
with them, and `tests/contract.rs` pins the new values.

| Greeting | 0.1.1 | 0.1.2 |
|---|---|---|
| public socket | `-6230798714045053707` | `7020226852824623144` |
| meta socket | `8367832338293513020` | `8580158156383025873` |
| the Capsule, as the Nexus greets it | `-3614506294519479433` | `3201765465725208255` |

- Four scenarios are added: a `Configure.FollowTime` of zero or less is
  `Unconfigured` and changes nothing, in memory or in the file, and the time
  kept is the one the next Follow carries (`tests/daemon.rs`); a Matrix file
  whose Follow time is zero or less is not read, and a first one is not
  created (`tests/matrix_file.rs`, two scenarios); the configuration tool
  writes nothing for one (`tests/configuration.rs`).
- Five scenarios are added for claude-harness-nexus 1.1.4 (audit 6nbp), each
  failing on 1.1.3 and passing on 1.1.4: the first Matrix is created without
  touching the file a Nexus stages in (`tests/matrix_file.rs`, N5); a
  deferred reset whose Close fails keeps the pane and the session followed
  (N1); a Resume or a HarnessReset that lands while a Resume starts its pane
  starts nothing, and a Stop or an End that lands then has that pane closed
  again (N6, two scenarios); a List leaves alone a pane started after it asked
  the Capsule (N7) (`tests/daemon.rs`). `Claude::resets_in_progress` is read
  as `Claude::in_progress`, its name in 1.1.4.
- For claude-harness-nexus 1.1.5 (harness-nexus 1.5.0, audit 6nbp N11 and
  N12), ten scenarios are added or changed, each failing on 1.1.4 (`bf77d2d`)
  and passing on 1.1.5: a row writes no file, and what cannot be read again
  writes the Matrix whole (`tests/daemon.rs`); what a session's rows tell is
  no change beyond them (`tests/matrix_file.rs`); a Nexus that starts again
  reads again the rows of each session, the one down included, and comes to
  the same state (`tests/daemon.rs`, two scenarios); a List one Session
  refuses tells its sessions as they were and reads the others anew, and a
  List refused or unanswered tells every session as it was
  (`tests/daemon.rs`, two scenarios); every failure reaches a subscriber
  that has not taken the one before (`tests/daemon.rs`, and
  `tests/subscribers.rs`, whose old expectation, the newest failure alone,
  is fixed); a rewrite leaves alone every file beside the Matrix it did not
  stage in (`tests/matrix_file.rs`); a transcript once found is not searched
  for again (`tests/transcript.rs`).
- The tests no longer read what the Nexus held for them alone:
  `Claude::sessions_followed`, `Claude::in_progress`, `Claude::matrix`,
  `Claude::observed` and `Subscribers::subscriptions_held` are gone from
  1.1.5. Each scenario reads instead what the Nexus tells through its signal
  (a `Subscribe`'s sessions, a `List`, each answer), what it emits and calls,
  and its Matrix file; a loop that ended is seen by no Follow coming after
  it. The scenario of a dropped subscription let go is removed: it is seen by
  nothing the Nexus tells.
- The four claude-harness crates are taken at `35f2946` (1.1.5).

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
