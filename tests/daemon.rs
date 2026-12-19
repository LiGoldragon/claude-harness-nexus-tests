//! The Claude Harness Nexus's bodies, through the public surface of
//! `claude-harness-nexus`: the Matrix answering the public and the meta
//! signal over an emitter and a Capsule that answer from a script and keep
//! what they were asked, and the lane that calls a Capsule on a socket of its
//! own. Each scenario keeps its Matrix file, and its socket, in a sandbox of
//! its own.

use capsule::signal::{
    Directory, Harness, Known, Milliseconds, Model, Pane, PaneId, QuintupleEffort, Session,
};
use claude_harness::emission::{
    Emission, Follow_Data, Following_Data, Following_Data_Followed_Data, Minting_Data, Outcome,
};
use claude_harness::matrix::Configuration;
use claude_harness::meta::Set;
use claude_harness::signal::{
    Adopt_Data, Answerable, Failed_Data, Input, Observed, Output, Start_Data,
};
use claude_harness_nexus::{
    CapsuleInput, CapsuleLane, CapsuleOutput, Capsuling, Claude, Emitter, ObservedSessions, Told,
};
use claude_harness_nexus_tests::Sandbox;
use claude_harness_nexus_wire::matrix_file::{Matrix, MatrixFile};
use claude_harness_nexus_wire::ValidAdmission;
use harness::{Event, Flow, Launch, Offset, SessionId, State, Tokens, Transcripts, WorkId};
use loom::{Aspect, Domain, Faculty, ThreadName};
use nexus_serving::{PublicServing, Reply, Unobserved};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// An emitter that answers from a script and keeps what it was asked. A
/// Follow is answered when the test sends its answer, and a Follow whose
/// sender is gone is unobserved.
struct Emitting {
    asked: Mutex<Vec<Emission>>,
    mints: Mutex<VecDeque<Result<Outcome, Unobserved>>>,
    follows: Mutex<Receiver<Following_Data>>,
}

/// The script, handed to the Nexus as its emitter.
struct ScriptedEmitter(Arc<Emitting>);

impl Emitter for ScriptedEmitter {
    fn emit(&self, emission: Emission) -> Result<Outcome, Unobserved> {
        let script = &self.0;
        script.asked.lock().unwrap().push(emission.clone());
        if let Emission::Follow(_) = emission {
            let follows = script.follows.lock().unwrap();
            return match follows.recv() {
                Ok(followed) => Ok(Outcome::Following(followed)),
                Err(_) => Err(Unobserved::Unanswered),
            };
        }
        script
            .mints
            .lock()
            .unwrap()
            .pop_front()
            .expect("an answer was scripted for each Mint")
    }
}

impl Emitting {
    fn follows(&self) -> Vec<Follow_Data> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter_map(|emission| match emission {
                Emission::Follow(follow) => Some(follow.clone()),
                _ => None,
            })
            .collect()
    }

    fn mints(&self) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|emission| matches!(emission, Emission::Mint))
            .count()
    }
}

/// A Capsule that answers from a script and keeps what it was asked. The
/// call held, by its place among the calls, waits to be let go before it
/// is answered.
struct Capsule {
    asked: Mutex<Vec<CapsuleInput>>,
    answers: Mutex<VecDeque<Result<CapsuleOutput, Unobserved>>>,
    held: Mutex<Option<(usize, Receiver<()>)>>,
}

/// The script, handed to the Nexus as the Capsule it calls.
struct ScriptedCapsule(Arc<Capsule>);

impl Capsuling for ScriptedCapsule {
    fn call(&self, input: CapsuleInput) -> Result<CapsuleOutput, Unobserved> {
        let script = &self.0;
        let place = {
            let mut asked = script.asked.lock().unwrap();
            asked.push(input);
            asked.len() - 1
        };
        let gate = {
            let mut held = script.held.lock().unwrap();
            match held.take() {
                Some((at, gate)) if at == place => Some(gate),
                other => {
                    *held = other;
                    None
                }
            }
        };
        if let Some(gate) = gate {
            let _ = gate.recv();
        }
        script
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("an answer was scripted for each call to the Capsule")
    }
}

impl Capsule {
    fn asked(&self) -> Vec<CapsuleInput> {
        self.asked.lock().unwrap().clone()
    }

    /// The call at this place among the calls held until what is
    /// returned is sent to, or dropped.
    fn hold(&self, place: usize) -> Sender<()> {
        let (release, gate) = channel();
        *self.held.lock().unwrap() = Some((place, gate));
        release
    }
}

type Nexus = Claude<ScriptedEmitter, ScriptedCapsule>;

/// One scenario's Nexus over its scripts, its Matrix file in the scenario's
/// sandbox.
struct Fixture {
    claude: Nexus,
    emitting: Arc<Emitting>,
    capsule: Arc<Capsule>,
    followed: Sender<Following_Data>,
    sandbox: Sandbox,
}

fn admission() -> ValidAdmission {
    ValidAdmission {
        deadline: Duration::from_secs(1),
        frame_capacity: 1 << 20,
        retry_delay: Duration::from_millis(5),
    }
}

fn configuration() -> Configuration {
    Configuration {
        transcripts: Transcripts("/projects".into()),
        session: Session("main".into()),
        milliseconds: Milliseconds(60_000),
    }
}

fn pane(number: &str) -> Pane {
    Pane {
        session: Session("main".into()),
        pane_id: PaneId(number.into()),
    }
}

fn thread_name() -> ThreadName {
    ThreadName {
        domain: Domain("Test".into()),
        aspect: Aspect::Spiritual(Faculty("Design".into())),
    }
}

fn opus() -> Model {
    Model::Opus(QuintupleEffort::High)
}

fn session(id: &str) -> SessionId {
    SessionId(id.into())
}

fn start() -> Start_Data {
    Start_Data {
        thread_name: thread_name(),
        model: opus(),
        directory: Directory("/work".into()),
    }
}

fn minted(id: &str) -> Result<Outcome, Unobserved> {
    Ok(Outcome::Minting(Minting_Data::Minted(session(id))))
}

fn started(number: &str) -> Result<CapsuleOutput, Unobserved> {
    Ok(CapsuleOutput::Started(pane(number)))
}

fn closed() -> Result<CapsuleOutput, Unobserved> {
    Ok(CapsuleOutput::Closed)
}

/// The Capsule's Start, as this Nexus is to make it for the session.
fn capsule_start(launch: Launch, directory: &str) -> CapsuleInput {
    CapsuleInput::Start(capsule::signal::Start_Data {
        session: Session("main".into()),
        thread_name: thread_name(),
        harness: Harness::Claude,
        model: opus(),
        directory: Directory(directory.into()),
        launch_option: Some(launch),
    })
}

fn events(events: Vec<Event>, offset: i64) -> Following_Data {
    Following_Data::Followed(Following_Data_Followed_Data {
        event_vector: events,
        offset: Offset(offset),
    })
}

fn fixture_over(
    label: &str,
    matrix: Option<Matrix>,
    mints: Vec<Result<Outcome, Unobserved>>,
    answers: Vec<Result<CapsuleOutput, Unobserved>>,
) -> Fixture {
    let sandbox = Sandbox::new(&format!("daemon-{label}"));
    let (followed, follows) = channel();
    let emitting = Arc::new(Emitting {
        asked: Mutex::new(Vec::new()),
        mints: Mutex::new(mints.into()),
        follows: Mutex::new(follows),
    });
    let capsule = Arc::new(Capsule {
        asked: Mutex::new(Vec::new()),
        answers: Mutex::new(answers.into()),
        held: Mutex::new(None),
    });
    let claude = Claude::new(
        matrix.unwrap_or_else(|| Matrix::of(configuration())),
        MatrixFile::in_state(sandbox.path()),
        ScriptedEmitter(Arc::clone(&emitting)),
        ScriptedCapsule(Arc::clone(&capsule)),
        admission(),
    );
    Fixture {
        claude,
        emitting,
        capsule,
        followed,
        sandbox,
    }
}

fn fixture(
    label: &str,
    mints: Vec<Result<Outcome, Unobserved>>,
    answers: Vec<Result<CapsuleOutput, Unobserved>>,
) -> Fixture {
    fixture_over(label, None, mints, answers)
}

/// Waits until what the loops do on their own threads has been done.
fn eventually(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..400 {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never came to pass: {what}");
}

fn state_of(fixture: &Fixture, id: &str) -> Option<State> {
    fixture
        .claude
        .observed()
        .into_iter()
        .find(|observed| observed.session_id == session(id))
        .map(|observed| observed.state)
}

fn pane_of(fixture: &Fixture, id: &str) -> Option<Pane> {
    fixture
        .claude
        .observed()
        .into_iter()
        .find(|observed| observed.session_id == session(id))
        .and_then(|observed| observed.pane_option)
}

/// A session kept up, its Follow outstanding: a Start answered, in pane 3.
fn started_fixture(label: &str, mut answers: Vec<Result<CapsuleOutput, Unobserved>>) -> Fixture {
    answers.insert(0, started("3"));
    let fixture = fixture(label, vec![minted("s1")], answers);
    assert_eq!(
        Input::Start(start()).answer(&fixture.claude),
        Output::Started(session("s1"))
    );
    eventually("the first Follow", || fixture.emitting.follows().len() == 1);
    fixture
}

#[test]
fn start_mints_a_session_starts_its_pane_with_begin_then_follows_from_the_start() {
    let fixture = started_fixture("start", vec![]);
    assert_eq!(fixture.emitting.asked.lock().unwrap()[0], Emission::Mint);
    // The Capsule's Start: the Session configured, the thread's name, the
    // model with its effort, the directory, Claude, and Begin.
    assert_eq!(
        fixture.capsule.asked(),
        vec![capsule_start(Launch::Begin(session("s1")), "/work")]
    );
    assert_eq!(
        fixture.emitting.follows(),
        vec![Follow_Data {
            transcripts: Transcripts("/projects".into()),
            session_id: session("s1"),
            offset: Offset(0),
            milliseconds: Milliseconds(60_000),
        }]
    );
    assert_eq!(
        fixture.claude.observed(),
        vec![Observed {
            session_id: session("s1"),
            thread_name: thread_name(),
            model: opus(),
            state: State::Dry,
            tokens: Tokens(0),
            pane_option: Some(pane("3")),
        }]
    );
    // The Matrix is kept whole where it lives, before the answer.
    let kept = MatrixFile::in_state(fixture.sandbox.path())
        .read()
        .expect("the file");
    assert_eq!(kept, fixture.claude.matrix());
    assert_eq!(kept.sessions.0[0].directory, Directory("/work".into()));
}

#[test]
fn a_start_that_ends_in_no_pane_keeps_nothing_and_follows_nothing() {
    for (answer, expected) in [
        (Ok(CapsuleOutput::Unstarted(1)), Output::Refused(1)),
        (Ok(CapsuleOutput::Unlaunchable), Output::Unlaunchable),
        (
            Ok(CapsuleOutput::Unobserved(Unobserved::Unanswered)),
            Output::Unobserved(Unobserved::Unanswered),
        ),
        (
            Err(Unobserved::Unsubmitted),
            Output::Unobserved(Unobserved::Unsubmitted),
        ),
        (
            Ok(CapsuleOutput::Closed),
            Output::Unobserved(Unobserved::Unanswered),
        ),
    ] {
        let fixture = fixture("refused-start", vec![minted("s1")], vec![answer]);
        assert_eq!(Input::Start(start()).answer(&fixture.claude), expected);
        assert!(fixture.claude.observed().is_empty());
        assert!(fixture.emitting.follows().is_empty());
    }
}

#[test]
fn a_mint_that_failed_or_went_unobserved_starts_no_pane() {
    let fixture = fixture(
        "unminted",
        vec![
            Ok(Outcome::Minting(Minting_Data::Unminted(11))),
            Err(Unobserved::Unanswered),
        ],
        vec![],
    );
    assert_eq!(
        Input::Start(start()).answer(&fixture.claude),
        Output::Refused(11)
    );
    assert_eq!(
        Input::Start(start()).answer(&fixture.claude),
        Output::Unobserved(Unobserved::Unanswered)
    );
    assert_eq!(fixture.emitting.mints(), 2);
    assert!(fixture.capsule.asked().is_empty());
}

#[test]
fn adopt_with_its_pane_follows_from_the_start_and_keeps_it_up() {
    let fixture = fixture("adopt", vec![], vec![]);
    let adopted = Input::Adopt(Adopt_Data {
        session_id: session("old"),
        thread_name: thread_name(),
        model: opus(),
        directory: Directory("/work".into()),
        pane_option: Some(pane("7")),
    })
    .answer(&fixture.claude);
    assert_eq!(adopted, Output::Adopted);
    eventually("its Follow", || fixture.emitting.follows().len() == 1);
    assert_eq!(fixture.emitting.follows()[0].offset, Offset(0));
    assert!(fixture.capsule.asked().is_empty());
    assert_eq!(pane_of(&fixture, "old"), Some(pane("7")));
    fixture
        .followed
        .send(events(
            vec![Event::PromptSubmitted, Event::ContextSize(Tokens(84_210))],
            900,
        ))
        .unwrap();
    eventually("its state read", || {
        state_of(&fixture, "old") == Some(State::Flowing(Flow::Working))
    });
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    assert_eq!(fixture.emitting.follows()[1].offset, Offset(900));
}

#[test]
fn adopt_without_a_pane_reads_its_transcript_once_and_it_rests() {
    let fixture = fixture("adopt-down", vec![], vec![]);
    Input::Adopt(Adopt_Data {
        session_id: session("old"),
        thread_name: thread_name(),
        model: opus(),
        directory: Directory("/work".into()),
        pane_option: None,
    })
    .answer(&fixture.claude);
    eventually("its Follow", || fixture.emitting.follows().len() == 1);
    assert_eq!(fixture.emitting.follows()[0].offset, Offset(0));
    assert_eq!(pane_of(&fixture, "old"), None);
    // Its transcript is read, and its state with it: a session that
    // worked and ended its turn, whose harness is down, is Rested.
    fixture
        .followed
        .send(events(
            vec![
                Event::PromptSubmitted,
                Event::ContextSize(Tokens(131_540)),
                Event::TurnEnded,
            ],
            900,
        ))
        .unwrap();
    eventually("its state read", || {
        state_of(&fixture, "old") == Some(State::Flowing(Flow::Rested))
    });
    assert_eq!(fixture.claude.observed()[0].tokens, Tokens(131_540));
    assert_eq!(fixture.claude.matrix().sessions.0[0].offset, Offset(900));
    // The harness is down: it is followed no more.
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fixture.emitting.follows().len(), 1);
}

#[test]
fn adopt_without_a_pane_whose_follow_is_quiet_is_followed_no_more() {
    let fixture = fixture("adopt-quiet", vec![], vec![]);
    Input::Adopt(Adopt_Data {
        session_id: session("old"),
        thread_name: thread_name(),
        model: opus(),
        directory: Directory("/work".into()),
        pane_option: None,
    })
    .answer(&fixture.claude);
    eventually("its Follow", || fixture.emitting.follows().len() == 1);
    fixture.followed.send(Following_Data::Quiet).unwrap();
    eventually("its loop ended", || {
        !fixture.claude.sessions_followed().contains(&session("old"))
    });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fixture.emitting.follows().len(), 1);
    assert_eq!(state_of(&fixture, "old"), Some(State::Dry));
}

#[test]
fn every_input_that_names_a_session_not_kept_is_unknown() {
    let fixture = fixture("unknown", vec![], vec![]);
    let nobody = session("nobody");
    for input in [
        Input::Stop(nobody.clone()),
        Input::Resume(nobody.clone()),
        Input::HarnessReset(nobody.clone()),
        Input::End(nobody),
    ] {
        assert_eq!(input.answer(&fixture.claude), Output::Unknown, "{input:?}");
    }
    assert!(fixture.capsule.asked().is_empty());
}

#[test]
fn each_event_the_transcript_tells_moves_the_state_and_the_tokens_and_the_offset_is_kept() {
    let fixture = started_fixture("events", vec![]);
    fixture
        .followed
        .send(events(
            vec![Event::PromptSubmitted, Event::ContextSize(Tokens(48_210))],
            120,
        ))
        .unwrap();
    eventually("working", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    assert_eq!(fixture.claude.observed()[0].tokens, Tokens(48_210));
    // The next Follow is from the offset that was kept.
    eventually("the second Follow", || {
        fixture.emitting.follows().len() == 2
    });
    assert_eq!(fixture.emitting.follows()[1].offset, Offset(120));
    fixture
        .followed
        .send(events(vec![Event::TurnEnded], 200))
        .unwrap();
    eventually("rested", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Rested))
    });
    eventually("the third Follow", || fixture.emitting.follows().len() == 3);
    assert_eq!(fixture.emitting.follows()[2].offset, Offset(200));
    assert_eq!(
        MatrixFile::in_state(fixture.sandbox.path())
            .read()
            .unwrap()
            .sessions
            .0[0]
            .offset,
        Offset(200)
    );
}

#[test]
fn work_in_flight_is_kept_with_the_session() {
    let fixture = started_fixture("work", vec![]);
    fixture
        .followed
        .send(events(
            vec![
                Event::PromptSubmitted,
                Event::WorkStarted(WorkId("b1".into())),
                Event::TurnEnded,
            ],
            10,
        ))
        .unwrap();
    eventually("waiting", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Waiting))
    });
    assert_eq!(
        fixture.claude.matrix().sessions.0[0].work_id_vector,
        vec![WorkId("b1".into())]
    );
}

#[test]
fn stop_closes_its_pane_and_the_session_is_without_one_and_rests() {
    let fixture = started_fixture("stop", vec![closed()]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 10))
        .unwrap();
    eventually("working", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Stopped
    );
    assert_eq!(fixture.capsule.asked()[1], CapsuleInput::Close(pane("3")));
    assert_eq!(pane_of(&fixture, "s1"), None);
    assert_eq!(state_of(&fixture, "s1"), Some(State::Flowing(Flow::Rested)));
    // The Follow that was outstanding answers late, and is dropped
    // unread: what it told is read again from the offset kept.
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 99))
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(state_of(&fixture, "s1"), Some(State::Flowing(Flow::Rested)));
    assert_eq!(fixture.claude.matrix().sessions.0[0].offset, Offset(10));
    assert_eq!(fixture.emitting.follows().len(), 2);
    // A session without a pane has none to close.
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Stopped
    );
    assert_eq!(fixture.capsule.asked().len(), 2);
}

/// Each way a Close can fail, and the answer a Stop or an End gives it.
fn unclosed() -> Vec<(Result<CapsuleOutput, Unobserved>, Output)> {
    vec![
        (Ok(CapsuleOutput::Unclosed(2)), Output::Refused(2)),
        (
            Ok(CapsuleOutput::Unobserved(Unobserved::Unanswered)),
            Output::Unobserved(Unobserved::Unanswered),
        ),
        (
            Err(Unobserved::Unsubmitted),
            Output::Unobserved(Unobserved::Unsubmitted),
        ),
    ]
}

#[test]
fn a_stop_whose_close_fails_is_answered_so_and_the_pane_is_dropped_still() {
    for (answer, expected) in unclosed() {
        let fixture = started_fixture("stop-unclosed", vec![answer]);
        assert_eq!(Input::Stop(session("s1")).answer(&fixture.claude), expected);
        assert_eq!(fixture.capsule.asked()[1], CapsuleInput::Close(pane("3")));
        assert_eq!(pane_of(&fixture, "s1"), None);
        assert!(!fixture.claude.sessions_followed().contains(&session("s1")));
        assert_eq!(
            MatrixFile::in_state(fixture.sandbox.path()).read().unwrap(),
            fixture.claude.matrix()
        );
        // Without a pane it is stopped, and closes nothing.
        assert_eq!(
            Input::Stop(session("s1")).answer(&fixture.claude),
            Output::Stopped
        );
        assert_eq!(fixture.capsule.asked().len(), 2);
    }
}

#[test]
fn an_end_whose_close_fails_is_answered_so_and_the_session_leaves_still() {
    for (answer, expected) in unclosed() {
        let fixture = started_fixture("end-unclosed", vec![answer]);
        assert_eq!(Input::End(session("s1")).answer(&fixture.claude), expected);
        assert_eq!(fixture.capsule.asked()[1], CapsuleInput::Close(pane("3")));
        assert!(fixture.claude.observed().is_empty());
        assert!(MatrixFile::in_state(fixture.sandbox.path())
            .read()
            .unwrap()
            .sessions
            .0
            .is_empty());
        assert_eq!(
            Input::End(session("s1")).answer(&fixture.claude),
            Output::Unknown
        );
    }
}

#[test]
fn resume_starts_a_pane_with_resume_on_the_session_as_kept_and_follows_from_the_offset() {
    let fixture = started_fixture("resume", vec![closed(), started("5")]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 10))
        .unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    Input::Stop(session("s1")).answer(&fixture.claude);
    fixture.followed.send(events(vec![], 10)).unwrap();
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    // The thread's name, the model with its effort and the directory are
    // the session's own, as kept.
    assert_eq!(
        fixture.capsule.asked()[2],
        capsule_start(Launch::Resume(session("s1")), "/work")
    );
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("5")));
    eventually("the Follow after it", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(fixture.emitting.follows()[2].offset, Offset(10));
    // A session that is up has nothing started for it.
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    assert_eq!(fixture.capsule.asked().len(), 3);
}

#[test]
fn a_resume_the_capsule_refuses_leaves_the_session_without_a_pane() {
    let fixture = started_fixture(
        "resume-refused",
        vec![closed(), Ok(CapsuleOutput::Unstarted(9))],
    );
    Input::Stop(session("s1")).answer(&fixture.claude);
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Refused(9)
    );
    assert_eq!(pane_of(&fixture, "s1"), None);
}

#[test]
fn a_harness_reset_of_a_session_that_rests_is_done_at_once() {
    let fixture = started_fixture("reset-now", vec![closed(), started("4")]);
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    let asked = fixture.capsule.asked();
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[1], CapsuleInput::Close(pane("3")));
    assert_eq!(
        asked[2],
        capsule_start(Launch::Resume(session("s1")), "/work")
    );
    assert!(fixture.claude.matrix().resets.0.is_empty());
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    // Its new pane is followed again, from the offset kept.
    eventually("the Follow after it", || {
        fixture.emitting.follows().len() == 2
    });
    assert_eq!(fixture.emitting.follows()[1].offset, Offset(0));
}

#[test]
fn a_harness_reset_of_a_session_that_works_waits_for_its_next_rested() {
    let fixture = started_fixture("reset-later", vec![closed(), started("4")]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 10))
        .unwrap();
    eventually("working", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    assert_eq!(fixture.capsule.asked().len(), 1);
    assert_eq!(fixture.claude.matrix().resets.0, vec![session("s1")]);
    // The wait is kept where the Matrix is.
    assert_eq!(
        MatrixFile::in_state(fixture.sandbox.path())
            .read()
            .unwrap()
            .resets
            .0,
        vec![session("s1")]
    );
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    fixture
        .followed
        .send(events(vec![Event::TurnEnded], 20))
        .unwrap();
    eventually("the reset", || fixture.capsule.asked().len() == 3);
    let asked = fixture.capsule.asked();
    assert_eq!(asked[1], CapsuleInput::Close(pane("3")));
    assert_eq!(
        asked[2],
        capsule_start(Launch::Resume(session("s1")), "/work")
    );
    eventually("the new pane", || {
        pane_of(&fixture, "s1") == Some(pane("4"))
    });
    assert!(fixture.claude.matrix().resets.0.is_empty());
    // Then it is followed again, from where it was read to.
    eventually("the Follow after it", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(fixture.emitting.follows()[2].offset, Offset(20));
}

#[test]
fn a_deferred_reset_the_capsule_finds_unlaunchable_leaves_no_pane_which_changed_tells() {
    use futures_util::StreamExt;
    let fixture = started_fixture(
        "reset-later-unlaunchable",
        vec![closed(), Ok(CapsuleOutput::Unlaunchable)],
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let Reply::Subscribed(mut stream) = PublicServing::answer(
        &fixture.claude,
        (),
        Input::Subscribe,
        fixture.claude.bounds(),
    ) else {
        panic!("a stream");
    };
    let mut next = || {
        let frame = runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(2), stream.next()).await })
            .expect("a frame in time")
            .expect("a frame");
        <Nexus as PublicServing>::subscribed(frame)
    };
    let Output::Subscribed(_) = next() else {
        panic!("opened");
    };
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 10))
        .unwrap();
    eventually("working", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    fixture
        .followed
        .send(events(vec![Event::TurnEnded], 20))
        .unwrap();
    eventually("the reset tried", || fixture.capsule.asked().len() == 3);
    eventually("no pane", || pane_of(&fixture, "s1").is_none());
    assert!(fixture.claude.matrix().resets.0.is_empty());
    assert!(fixture.claude.resets_in_progress().is_empty());
    // Working, then Rested, then its harness down: a subscriber that
    // took none of them is given the last alone, and no Failed.
    let down = match next() {
        Output::Changed(down) => down,
        other => panic!("a change: {other:?}"),
    };
    assert_eq!(down.pane_option, None);
    assert_eq!(down.state, State::Flowing(Flow::Rested));
}

#[test]
fn a_harness_reset_of_a_session_without_a_pane_does_nothing() {
    let fixture = fixture("reset-down", vec![], vec![]);
    Input::Adopt(Adopt_Data {
        session_id: session("old"),
        thread_name: thread_name(),
        model: opus(),
        directory: Directory("/work".into()),
        pane_option: None,
    })
    .answer(&fixture.claude);
    assert_eq!(
        Input::HarnessReset(session("old")).answer(&fixture.claude),
        Output::Reset
    );
    assert!(fixture.capsule.asked().is_empty());
    assert!(fixture.claude.matrix().resets.0.is_empty());
}

#[test]
fn a_harness_reset_the_capsule_refuses_is_refused_and_one_that_lost_its_start_leaves_no_pane() {
    let fixture = started_fixture(
        "reset-refused",
        vec![
            Ok(CapsuleOutput::Unclosed(4)),
            closed(),
            Ok(CapsuleOutput::Unstarted(8)),
        ],
    );
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Refused(4)
    );
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("3")));
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Refused(8)
    );
    assert_eq!(pane_of(&fixture, "s1"), None);
}

/// A HarnessReset of s1, which rests, carried out at once on a thread of
/// its own: its answer is returned when it is done.
fn resetting(fixture: &Fixture) -> std::thread::JoinHandle<Output> {
    let claude = fixture.claude.clone();
    std::thread::spawn(move || Input::HarnessReset(session("s1")).answer(&claude))
}

#[test]
fn a_stop_or_an_end_that_lands_while_a_reset_closes_supersedes_it_and_nothing_is_started() {
    for (input, answer) in [
        (Input::Stop(session("s1")), Output::Stopped),
        (Input::End(session("s1")), Output::Ended),
    ] {
        let fixture = started_fixture("reset-closing-superseded", vec![closed()]);
        let release = fixture.capsule.hold(1);
        let reset = resetting(&fixture);
        eventually("the reset's Close", || fixture.capsule.asked().len() == 2);
        assert_eq!(input.answer(&fixture.claude), answer);
        // The reset closes the pane it holds: nothing more is closed.
        assert_eq!(fixture.capsule.asked().len(), 2);
        assert_eq!(pane_of(&fixture, "s1"), None);
        release.send(()).unwrap();
        assert_eq!(reset.join().unwrap(), Output::Reset);
        assert_eq!(
            fixture.capsule.asked(),
            vec![
                capsule_start(Launch::Begin(session("s1")), "/work"),
                CapsuleInput::Close(pane("3")),
            ]
        );
        assert_eq!(pane_of(&fixture, "s1"), None);
        assert!(fixture.claude.resets_in_progress().is_empty());
        assert_eq!(
            MatrixFile::in_state(fixture.sandbox.path()).read().unwrap(),
            fixture.claude.matrix()
        );
    }
}

#[test]
fn a_stop_that_lands_while_a_reset_starts_its_pane_has_that_pane_closed_again() {
    let fixture = started_fixture(
        "reset-starting-superseded",
        vec![closed(), started("4"), closed()],
    );
    let release = fixture.capsule.hold(2);
    let reset = resetting(&fixture);
    eventually("the reset's Start", || fixture.capsule.asked().len() == 3);
    assert_eq!(pane_of(&fixture, "s1"), None);
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Stopped
    );
    assert_eq!(fixture.capsule.asked().len(), 3);
    release.send(()).unwrap();
    assert_eq!(reset.join().unwrap(), Output::Reset);
    // The pane the reset started is closed again: the Stop stands.
    assert_eq!(fixture.capsule.asked()[3], CapsuleInput::Close(pane("4")));
    assert_eq!(fixture.capsule.asked().len(), 4);
    assert_eq!(pane_of(&fixture, "s1"), None);
    assert!(fixture.claude.resets_in_progress().is_empty());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fixture.emitting.follows().len(), 1);
}

#[test]
fn a_harness_reset_or_a_resume_that_lands_while_a_reset_is_in_progress_starts_nothing() {
    let fixture = started_fixture("reset-in-progress", vec![closed(), started("4")]);
    let closing = fixture.capsule.hold(1);
    let reset = resetting(&fixture);
    eventually("the reset's Close", || fixture.capsule.asked().len() == 2);
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    assert_eq!(fixture.capsule.asked().len(), 2);
    assert!(fixture.claude.matrix().resets.0.is_empty());
    let starting = fixture.capsule.hold(2);
    closing.send(()).unwrap();
    eventually("the reset's Start", || fixture.capsule.asked().len() == 3);
    // Between its Close and its Start the session has no pane; a Resume
    // finds its harness on its way up, and starts no second pane.
    assert_eq!(pane_of(&fixture, "s1"), None);
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    assert_eq!(fixture.capsule.asked().len(), 3);
    starting.send(()).unwrap();
    assert_eq!(reset.join().unwrap(), Output::Reset);
    assert_eq!(fixture.capsule.asked().len(), 3);
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    assert!(fixture.claude.resets_in_progress().is_empty());
}

#[test]
fn rows_that_move_only_the_offset_are_written_with_the_next_change() {
    let fixture = started_fixture("offset-only", vec![]);
    let written = || {
        MatrixFile::in_state(fixture.sandbox.path())
            .read()
            .unwrap()
            .sessions
            .0[0]
            .offset
    };
    fixture
        .followed
        .send(events(vec![Event::ContextSize(Tokens(0))], 50))
        .unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    // The next Follow reads from where it was read to; the file is not
    // written for that alone.
    assert_eq!(fixture.emitting.follows()[1].offset, Offset(50));
    assert_eq!(fixture.claude.matrix().sessions.0[0].offset, Offset(50));
    assert_eq!(written(), Offset(0));
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 80))
        .unwrap();
    eventually("the Follow after it", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(written(), Offset(80));
    assert_eq!(
        MatrixFile::in_state(fixture.sandbox.path()).read().unwrap(),
        fixture.claude.matrix()
    );
}

#[test]
fn end_closes_its_pane_and_the_session_is_kept_no_more() {
    let fixture = started_fixture("end", vec![closed()]);
    assert_eq!(
        Input::End(session("s1")).answer(&fixture.claude),
        Output::Ended
    );
    assert_eq!(fixture.capsule.asked()[1], CapsuleInput::Close(pane("3")));
    assert!(fixture.claude.observed().is_empty());
    assert!(MatrixFile::in_state(fixture.sandbox.path())
        .read()
        .unwrap()
        .sessions
        .0
        .is_empty());
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Unknown
    );
}

#[test]
fn end_of_a_session_without_a_pane_closes_nothing() {
    let fixture = started_fixture("end-down", vec![closed()]);
    Input::Stop(session("s1")).answer(&fixture.claude);
    assert_eq!(
        Input::End(session("s1")).answer(&fixture.claude),
        Output::Ended
    );
    assert_eq!(fixture.capsule.asked().len(), 2);
    assert!(fixture.claude.observed().is_empty());
}

fn known(number: &str) -> Known {
    Known {
        pane: pane(number),
        harness: Harness::Claude,
        thread_name_option: Some(thread_name()),
        model_option: Some(opus()),
    }
}

#[test]
fn list_asks_the_capsule_and_a_session_whose_pane_it_no_longer_lists_has_none() {
    let fixture = fixture(
        "list",
        vec![minted("s1"), minted("s2")],
        vec![
            started("3"),
            started("4"),
            Ok(CapsuleOutput::Listed(vec![known("3")])),
            Ok(CapsuleOutput::Listed(vec![known("3"), known("4")])),
        ],
    );
    Input::Start(start()).answer(&fixture.claude);
    Input::Start(start()).answer(&fixture.claude);
    eventually("both Follows", || fixture.emitting.follows().len() == 2);
    let Output::Listed(listed) = Input::List.answer(&fixture.claude) else {
        panic!("a list");
    };
    assert_eq!(
        listed
            .iter()
            .map(|observed| (observed.session_id.0.as_str(), observed.pane_option.clone()))
            .collect::<Vec<_>>(),
        vec![("s1", Some(pane("3"))), ("s2", None)]
    );
    assert_eq!(
        fixture.capsule.asked()[2],
        CapsuleInput::List(Session("main".into()))
    );
    // Its pane is lost: it has rested, and is followed no more.
    assert_eq!(state_of(&fixture, "s2"), Some(State::Dry));
    // The Capsule lists the panes of the Session each pane kept is in, as
    // well as the one configured now.
    let Output::Listed(_) = Input::List.answer(&fixture.claude) else {
        panic!("a list");
    };
    assert_eq!(
        fixture.capsule.asked()[3],
        CapsuleInput::List(Session("main".into()))
    );
    assert_eq!(fixture.capsule.asked().len(), 4);
}

#[test]
fn list_asks_the_session_of_each_pane_kept_beside_the_one_configured() {
    let fixture = fixture(
        "list-sessions",
        vec![],
        vec![
            Ok(CapsuleOutput::Listed(vec![])),
            Ok(CapsuleOutput::Listed(vec![Known {
                pane: Pane {
                    session: Session("side".into()),
                    pane_id: PaneId("9".into()),
                },
                harness: Harness::Claude,
                thread_name_option: None,
                model_option: None,
            }])),
        ],
    );
    Input::Adopt(Adopt_Data {
        session_id: session("old"),
        thread_name: thread_name(),
        model: opus(),
        directory: Directory("/work".into()),
        pane_option: Some(Pane {
            session: Session("side".into()),
            pane_id: PaneId("9".into()),
        }),
    })
    .answer(&fixture.claude);
    let Output::Listed(listed) = Input::List.answer(&fixture.claude) else {
        panic!("a list");
    };
    assert_eq!(
        fixture.capsule.asked(),
        vec![
            CapsuleInput::List(Session("main".into())),
            CapsuleInput::List(Session("side".into())),
        ]
    );
    assert_eq!(
        listed[0]
            .pane_option
            .as_ref()
            .map(|pane| pane.pane_id.0.as_str()),
        Some("9")
    );
}

#[test]
fn a_list_the_capsule_refuses_changes_nothing() {
    let fixture = started_fixture(
        "list-refused",
        vec![Ok(CapsuleOutput::Unlisted(9)), Err(Unobserved::Unsubmitted)],
    );
    let before = fixture.claude.observed();
    assert_eq!(Input::List.answer(&fixture.claude), Output::Refused(9));
    assert_eq!(
        Input::List.answer(&fixture.claude),
        Output::Unobserved(Unobserved::Unsubmitted)
    );
    assert_eq!(fixture.claude.observed(), before);
}

#[test]
fn a_follow_that_could_not_be_read_ends_the_loop_and_a_list_sets_it_going_again() {
    let fixture = started_fixture(
        "refollow",
        vec![Ok(CapsuleOutput::Listed(vec![known("3")]))],
    );
    fixture
        .followed
        .send(Following_Data::Unfollowed(2))
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fixture.emitting.follows().len(), 1);
    Input::List.answer(&fixture.claude);
    eventually("its Follow again", || fixture.emitting.follows().len() == 2);
}

/// Waits until the session's loop has ended, then that nothing more is
/// emitted on its own: an ended loop is set going by what comes in, not
/// by itself.
fn ended_and_quiet(fixture: &Fixture, follows: usize) {
    fixture
        .followed
        .send(Following_Data::Unfollowed(2))
        .unwrap();
    eventually("its loop ended", || {
        !fixture.claude.sessions_followed().contains(&session("s1"))
    });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fixture.emitting.follows().len(), follows);
}

#[test]
fn a_follow_that_ended_is_emitted_again_by_an_input_or_a_configuration_that_concerns_it() {
    let fixture = started_fixture("refollow-input", vec![closed(), started("4")]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 10))
        .unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    ended_and_quiet(&fixture, 2);
    // A Resume of a session up starts nothing, and follows it again from
    // the offset kept.
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    eventually("its Follow after the Resume", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(fixture.emitting.follows()[2].offset, Offset(10));
    assert_eq!(fixture.capsule.asked().len(), 1);
    ended_and_quiet(&fixture, 3);
    // New transcripts are followed.
    claude_harness::meta::Answerable::answer(
        &claude_harness::meta::Input::Configure(Set::Transcripts(Transcripts("/elsewhere".into()))),
        &fixture.claude,
    );
    eventually("its Follow after the Configure", || {
        fixture.emitting.follows().len() == 4
    });
    assert_eq!(
        fixture.emitting.follows()[3].transcripts,
        Transcripts("/elsewhere".into())
    );
    ended_and_quiet(&fixture, 4);
    // A HarnessReset of a session that works waits for its next Rested,
    // which its Follow, emitted again, reads.
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    eventually("its Follow after the HarnessReset", || {
        fixture.emitting.follows().len() == 5
    });
    fixture
        .followed
        .send(events(vec![Event::TurnEnded], 20))
        .unwrap();
    eventually("the reset", || pane_of(&fixture, "s1") == Some(pane("4")));
    assert!(fixture.claude.matrix().resets.0.is_empty());
}

#[test]
fn a_subscription_opens_on_every_session_and_carries_each_change() {
    use futures_util::StreamExt;
    let fixture = started_fixture("subscribe", vec![]);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let Reply::Subscribed(mut stream) = PublicServing::answer(
        &fixture.claude,
        (),
        Input::Subscribe,
        fixture.claude.bounds(),
    ) else {
        panic!("a subscription is a stream");
    };
    let mut next = || {
        let frame = runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(2), stream.next()).await })
            .expect("a frame in time")
            .expect("a frame");
        <Nexus as PublicServing>::subscribed(frame)
    };
    let Output::Subscribed(opened) = next() else {
        panic!("opened");
    };
    assert_eq!(opened, fixture.claude.observed());
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 5))
        .unwrap();
    let Output::Changed(first) = next() else {
        panic!("a change");
    };
    assert_eq!(first.state, State::Flowing(Flow::Working));
    // Two changes the subscriber has not taken: it is given the newest
    // alone, and nothing more.
    fixture
        .followed
        .send(events(
            vec![Event::ContextSize(Tokens(7)), Event::ContextSize(Tokens(9))],
            9,
        ))
        .unwrap();
    eventually("both changes", || {
        fixture.claude.observed()[0].tokens == Tokens(9)
    });
    let Output::Changed(newest) = next() else {
        panic!("a change");
    };
    assert_eq!(newest.tokens, Tokens(9));
    assert!(runtime
        .block_on(async { tokio::time::timeout(Duration::from_millis(100), stream.next()).await })
        .is_err());
}

#[test]
fn a_failed_turn_rests_the_session_and_is_told_as_failed_beside_the_change() {
    use futures_util::StreamExt;
    let fixture = started_fixture("failed", vec![]);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let Reply::Subscribed(mut stream) = PublicServing::answer(
        &fixture.claude,
        (),
        Input::Subscribe,
        fixture.claude.bounds(),
    ) else {
        panic!("a stream");
    };
    let mut next = || {
        let frame = runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(2), stream.next()).await })
            .expect("a frame in time")
            .expect("a frame");
        <Nexus as PublicServing>::subscribed(frame)
    };
    let Output::Subscribed(_) = next() else {
        panic!("opened");
    };
    let failure = harness::Failure("You've hit your weekly limit".into());
    fixture
        .followed
        .send(events(
            vec![Event::PromptSubmitted, Event::Failed(failure.clone())],
            40,
        ))
        .unwrap();
    eventually("rested", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Rested))
    });
    let Output::Changed(rested) = next() else {
        panic!("a change");
    };
    assert_eq!(rested.state, State::Flowing(Flow::Rested));
    assert_eq!(
        next(),
        Output::Failed(Failed_Data {
            session_id: session("s1"),
            failure,
        })
    );
}

#[test]
fn work_in_the_background_holds_a_turn_that_ended_waiting_until_its_end() {
    let fixture = started_fixture("background", vec![]);
    let work = WorkId("b7k2q9".into());
    fixture
        .followed
        .send(events(
            vec![
                Event::PromptSubmitted,
                Event::WorkStarted(work.clone()),
                Event::TurnEnded,
            ],
            30,
        ))
        .unwrap();
    eventually("waiting", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Waiting))
    });
    assert_eq!(
        fixture.claude.matrix().sessions.0[0].work_id_vector,
        vec![work.clone()]
    );
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    fixture
        .followed
        .send(events(vec![Event::WorkEnded(work)], 60))
        .unwrap();
    eventually("rested", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Rested))
    });
    assert!(fixture.claude.matrix().sessions.0[0]
        .work_id_vector
        .is_empty());
}

#[test]
fn a_quiet_follow_changes_nothing_and_is_emitted_again_while_the_harness_is_up() {
    let fixture = started_fixture("quiet", vec![closed()]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 12))
        .unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    let before = fixture.claude.matrix();
    fixture.followed.send(Following_Data::Quiet).unwrap();
    eventually("the Follow after the quiet one", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(fixture.claude.matrix(), before);
    assert_eq!(fixture.emitting.follows()[2].offset, Offset(12));
    // Its harness goes down while a Follow is outstanding: that Follow,
    // quiet, is the loop's last.
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Stopped
    );
    fixture.followed.send(Following_Data::Quiet).unwrap();
    eventually("its loop ended", || {
        !fixture.claude.sessions_followed().contains(&session("s1"))
    });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fixture.emitting.follows().len(), 3);
}

#[test]
fn each_follow_carries_the_follow_time_configured_when_it_is_emitted() {
    let fixture = started_fixture("follow-time", vec![]);
    assert_eq!(
        fixture.emitting.follows()[0].milliseconds,
        Milliseconds(60_000)
    );
    assert_eq!(
        claude_harness::meta::Answerable::answer(
            &claude_harness::meta::Input::Configure(Set::FollowTime(Milliseconds(5_000))),
            &fixture.claude,
        ),
        claude_harness::meta::Output::Configured(Set::FollowTime(Milliseconds(5_000)))
    );
    fixture.followed.send(Following_Data::Quiet).unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    assert_eq!(
        fixture.emitting.follows()[1].milliseconds,
        Milliseconds(5_000)
    );
    assert_eq!(
        MatrixFile::in_state(fixture.sandbox.path())
            .read()
            .unwrap()
            .configuration
            .milliseconds,
        Milliseconds(5_000)
    );
}

#[test]
fn a_session_that_joins_loses_its_pane_and_ends_are_changes_of_a_subscription() {
    use futures_util::StreamExt;
    let fixture = fixture(
        "subscribe-membership",
        vec![minted("s1")],
        vec![started("3"), closed(), closed()],
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let Reply::Subscribed(mut stream) = PublicServing::answer(
        &fixture.claude,
        (),
        Input::Subscribe,
        fixture.claude.bounds(),
    ) else {
        panic!("a stream");
    };
    let mut next = || {
        let frame = runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(2), stream.next()).await })
            .expect("a frame in time")
            .expect("a frame");
        <Nexus as PublicServing>::subscribed(frame)
    };
    assert_eq!(next(), Output::Subscribed(vec![]));
    Input::Start(start()).answer(&fixture.claude);
    let Output::Changed(joined) = next() else {
        panic!("joined");
    };
    assert_eq!(joined.pane_option, Some(pane("3")));
    Input::Stop(session("s1")).answer(&fixture.claude);
    let Output::Changed(stopped) = next() else {
        panic!("stopped");
    };
    assert_eq!(stopped.pane_option, None);
    Input::End(session("s1")).answer(&fixture.claude);
    let Output::Changed(ended) = next() else {
        panic!("ended");
    };
    assert_eq!(ended.state, State::Ended);
    // The folded state of a subscriber that follows the changes is empty.
    let folded = [joined, stopped, ended]
        .into_iter()
        .map(Told::Changed)
        .fold(ObservedSessions(vec![]), signal::Following::after);
    assert_eq!(folded, ObservedSessions(vec![]));
}

#[test]
fn configure_changes_the_matrix_and_keeps_it_whole() {
    let fixture = fixture("configure", vec![], vec![]);
    let configure = |set: Set| {
        claude_harness::meta::Answerable::answer(
            &claude_harness::meta::Input::Configure(set),
            &fixture.claude,
        )
    };
    assert_eq!(
        configure(Set::Session(Session("side".into()))),
        claude_harness::meta::Output::Configured(Set::Session(Session("side".into())))
    );
    configure(Set::Transcripts(Transcripts(
        "/example/claude/projects".into(),
    )));
    let matrix = fixture.claude.matrix();
    assert_eq!(matrix.configuration.session, Session("side".into()));
    assert_eq!(
        matrix.configuration.transcripts,
        Transcripts("/example/claude/projects".into())
    );
    assert_eq!(
        MatrixFile::in_state(fixture.sandbox.path()).read().unwrap(),
        matrix
    );
}

#[test]
fn a_configure_whose_matrix_cannot_be_written_is_unconfigured_and_changes_nothing() {
    let fixture = fixture("unconfigured", vec![], vec![]);
    let before = fixture.claude.matrix();
    std::fs::remove_dir_all(fixture.sandbox.path()).expect("the state directory removed");
    for set in [
        Set::Session(Session("side".into())),
        Set::Transcripts(Transcripts("/elsewhere".into())),
        Set::FollowTime(Milliseconds(1)),
    ] {
        assert_eq!(
            claude_harness::meta::Answerable::answer(
                &claude_harness::meta::Input::Configure(set),
                &fixture.claude,
            ),
            claude_harness::meta::Output::Unconfigured
        );
    }
    assert_eq!(fixture.claude.matrix(), before);
    assert!(!MatrixFile::in_state(fixture.sandbox.path()).exists());
}

#[test]
fn a_pane_is_started_in_the_session_configured_at_the_time() {
    let fixture = fixture("session", vec![minted("s1")], vec![started("3")]);
    claude_harness::meta::Answerable::answer(
        &claude_harness::meta::Input::Configure(Set::Session(Session("side".into()))),
        &fixture.claude,
    );
    Input::Start(start()).answer(&fixture.claude);
    let CapsuleInput::Start(asked) = &fixture.capsule.asked()[0] else {
        panic!("a start");
    };
    assert_eq!(asked.session, Session("side".into()));
}

#[test]
fn a_nexus_that_starts_again_keeps_its_sessions_and_follows_those_that_were_up() {
    let fixture = started_fixture("restart", vec![started("6"), closed()]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 33))
        .unwrap();
    eventually("working", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    // A second session, whose pane is closed: kept, and not followed.
    fixture
        .emitting
        .mints
        .lock()
        .unwrap()
        .push_back(minted("s2"));
    Input::Start(start()).answer(&fixture.claude);
    Input::Stop(session("s2")).answer(&fixture.claude);
    let matrix = MatrixFile::in_state(fixture.sandbox.path())
        .read()
        .expect("a Matrix");
    assert_eq!(matrix.sessions.0.len(), 2);
    let (_followed, follows) = channel();
    let again = Arc::new(Emitting {
        asked: Mutex::new(Vec::new()),
        mints: Mutex::new(VecDeque::new()),
        follows: Mutex::new(follows),
    });
    let claude = Claude::new(
        matrix,
        MatrixFile::in_state(fixture.sandbox.path()),
        ScriptedEmitter(Arc::clone(&again)),
        ScriptedCapsule(Arc::clone(&fixture.capsule)),
        admission(),
    );
    assert_eq!(claude.observed(), fixture.claude.observed());
    claude.begin();
    eventually("its Follow", || again.follows().len() == 1);
    assert_eq!(again.follows()[0].session_id, session("s1"));
    assert_eq!(again.follows()[0].offset, Offset(33));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(again.follows().len(), 1);
}

/// A Capsule on a socket of its own: it settles the greeting, reads the
/// one query of its exchange and answers it, as `nexus-serving` does.
mod over_a_socket {
    use super::*;
    use nexus_exchange::{EndingFrameReading, ValueRestoring, ValueWriting};
    use signal::{Conclusion, Contracted, Delivery, Dispatch, FrameCapacity, HandshakeReceipt};
    use std::os::unix::net::UnixListener;
    use std::path::{Path, PathBuf};

    enum Greeting {
        Settled,
        Refused,
    }

    struct Capsuled {
        socket: PathBuf,
        served: std::thread::JoinHandle<Option<CapsuleInput>>,
        _sandbox: Sandbox,
    }

    fn capsule_serving(label: &str, greeting: Greeting, answers: Vec<CapsuleOutput>) -> Capsuled {
        let sandbox = Sandbox::new(&format!("capsule-{label}"));
        let socket = sandbox.path().join("capsule.sock");
        let listener = UnixListener::bind(&socket).expect("a socket");
        let served = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().ok()?;
            let timeout = Duration::from_secs(2);
            let capacity = FrameCapacity::from(1_usize << 20);
            let body = stream.read_frame_or_end(capacity).ok()??;
            let Dispatch::<CapsuleInput>::Greet(greeted) = body.restored().ok()? else {
                return None;
            };
            let receipt = match greeting {
                Greeting::Settled => HandshakeReceipt::Greeted(greeted.contract_digest),
                Greeting::Refused => {
                    HandshakeReceipt::ContractMismatch(CapsuleInput::greeting().contract_digest)
                }
            };
            stream
                .write_value(
                    &Delivery::<CapsuleOutput>::Greeted(receipt),
                    timeout,
                    capacity,
                )
                .ok()?;
            let body = stream.read_frame_or_end(capacity).ok()??;
            let Dispatch::<CapsuleInput>::Query(query) = body.restored().ok()? else {
                return None;
            };
            for answer in answers {
                stream
                    .write_value(&Delivery::Answer(answer), timeout, capacity)
                    .ok()?;
            }
            stream
                .write_value(
                    &Delivery::<CapsuleOutput>::End(Conclusion::Completed),
                    timeout,
                    capacity,
                )
                .ok()?;
            Some(query)
        });
        Capsuled {
            socket,
            served,
            _sandbox: sandbox,
        }
    }

    fn lane(socket: &Path) -> CapsuleLane {
        CapsuleLane::new(socket.to_path_buf(), admission())
    }

    #[test]
    fn a_call_is_greeted_with_the_capsules_contract_and_its_one_answer_is_read() {
        let capsule = capsule_serving(
            "answered",
            Greeting::Settled,
            vec![CapsuleOutput::Started(pane("3"))],
        );
        let asked = capsule_start(Launch::Begin(session("s1")), "/work");
        assert_eq!(
            lane(&capsule.socket).call(asked.clone()),
            Ok(CapsuleOutput::Started(pane("3")))
        );
        assert_eq!(capsule.served.join().unwrap(), Some(asked));
    }

    #[test]
    fn a_capsule_on_another_contract_is_called_no_more_and_nothing_was_done() {
        let capsule = capsule_serving("refused", Greeting::Refused, vec![]);
        assert_eq!(
            lane(&capsule.socket).call(CapsuleInput::List(Session("main".into()))),
            Err(Unobserved::Unsubmitted)
        );
        let _ = capsule.served.join();
    }

    #[test]
    fn a_capsule_that_is_not_there_was_not_called() {
        let sandbox = Sandbox::new("capsule-absent");
        assert_eq!(
            lane(&sandbox.path().join("capsule.sock"))
                .call(CapsuleInput::List(Session("main".into()))),
            Err(Unobserved::Unsubmitted)
        );
    }

    #[test]
    fn a_capsule_whose_connection_ends_before_its_answer_may_have_been_called() {
        let capsule = capsule_serving("unanswered", Greeting::Settled, vec![]);
        // No answer and a completed end: nothing was answered.
        assert_eq!(
            lane(&capsule.socket).call(CapsuleInput::List(Session("main".into()))),
            Err(Unobserved::Unanswered)
        );
        let _ = capsule.served.join();
    }
}
