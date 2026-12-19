//! The Claude Harness Nexus's bodies, through the public surface of
//! `claude-harness-nexus`: the Matrix answering the public and the meta
//! signal over an emitter and a Capsule that answer from a script and keep
//! what they were asked, and the lane that calls a Capsule on a socket of its
//! own. What the Nexus holds is read as it tells it, through its own signal
//! (a Subscribe's sessions, a List, each answer), what it emits to its
//! translator and calls the Capsule with, and the Matrix file it writes.
//! Each scenario keeps its Matrix file, and its socket, in a sandbox of its
//! own.

use capsule::signal::{
    Directory, Harness, Known, Milliseconds, Model, Pane, PaneId, QuintupleEffort, Session,
};
use claude_harness::emission::{
    Emission, Follow, Following_Data, Following_Data_Followed_Data, Minting_Data, Outcome,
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
/// Follow is answered when the test sends its answer, or its being
/// unobserved, and a Follow whose sender is gone is unobserved.
struct Emitting {
    asked: Mutex<Vec<Emission>>,
    mints: Mutex<VecDeque<Result<Outcome, Unobserved>>>,
    follows: Mutex<Receiver<Result<Following_Data, Unobserved>>>,
}

/// Where a test sends the answer to the Follow outstanding: what the
/// translator followed, or that the Follow was unobserved.
struct Answers(Sender<Result<Following_Data, Unobserved>>);

impl Answers {
    /// The channel a Follow is answered on, and the end the emitter waits at.
    fn opened() -> (Self, Receiver<Result<Following_Data, Unobserved>>) {
        let (answers, follows) = channel();
        (Self(answers), follows)
    }

    fn send(
        &self,
        followed: Following_Data,
    ) -> Result<(), std::sync::mpsc::SendError<Result<Following_Data, Unobserved>>> {
        self.0.send(Ok(followed))
    }

    /// The outstanding Follow is unobserved, as a Follow that was not
    /// submitted or not answered is.
    fn unobserved(
        &self,
        unobserved: Unobserved,
    ) -> Result<(), std::sync::mpsc::SendError<Result<Following_Data, Unobserved>>> {
        self.0.send(Err(unobserved))
    }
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
                Ok(answered) => answered.map(Outcome::Following),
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
    fn follows(&self) -> Vec<Follow> {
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
    followed: Answers,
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
    let (followed, follows) = Answers::opened();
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

/// How long a scenario waits to see that nothing more comes: a loop that
/// ended is set going by what comes in, not by itself.
const SETTLE: Duration = Duration::from_millis(100);

/// Waits a while, then that the Follows emitted are as many as before.
fn follows_settled(fixture: &Fixture, follows: usize) {
    std::thread::sleep(SETTLE);
    assert_eq!(fixture.emitting.follows().len(), follows);
}

/// Every session the Nexus keeps, as it tells a subscriber that opens now.
fn told(claude: &Nexus) -> Vec<Observed> {
    match Input::Subscribe.answer(claude) {
        Output::Subscribed(sessions) => sessions,
        other => panic!("a subscription's sessions: {other:?}"),
    }
}

fn observed(fixture: &Fixture) -> Vec<Observed> {
    told(&fixture.claude)
}

/// The Matrix its file holds.
fn written(fixture: &Fixture) -> Matrix {
    MatrixFile::in_state(fixture.sandbox.path())
        .read()
        .expect("the Matrix file")
}

/// Every session its file holds, as a subscriber would be told it.
fn written_sessions(fixture: &Fixture) -> Vec<Observed> {
    written(fixture)
        .sessions
        .0
        .into_iter()
        .map(|kept| kept.observed)
        .collect()
}

fn state_of(fixture: &Fixture, id: &str) -> Option<State> {
    observed(fixture)
        .into_iter()
        .find(|observed| observed.session_id == session(id))
        .map(|observed| observed.state)
}

fn pane_of(fixture: &Fixture, id: &str) -> Option<Pane> {
    observed(fixture)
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
        vec![Follow {
            transcripts: Transcripts("/projects".into()),
            session_id: session("s1"),
            offset: Offset(0),
            milliseconds: Milliseconds(60_000),
        }]
    );
    assert_eq!(
        observed(&fixture),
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
    let kept = written(&fixture);
    assert_eq!(written_sessions(&fixture), observed(&fixture));
    assert_eq!(kept.configuration, configuration());
    assert_eq!(kept.sessions.0[0].offset, Offset(0));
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
        assert!(observed(&fixture).is_empty());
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
    let fixture = fixture("adopt-down", vec![], vec![started("5")]);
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
    assert_eq!(observed(&fixture)[0].tokens, Tokens(131_540));
    // The harness is down: it is followed no more.
    follows_settled(&fixture, 1);
    // Brought up, it is followed from where it was read to.
    assert_eq!(
        Input::Resume(session("old")).answer(&fixture.claude),
        Output::Resumed
    );
    eventually("its Follow after the Resume", || {
        fixture.emitting.follows().len() == 2
    });
    assert_eq!(fixture.emitting.follows()[1].offset, Offset(900));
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
    follows_settled(&fixture, 1);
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
    assert_eq!(observed(&fixture)[0].tokens, Tokens(48_210));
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
}

#[test]
fn work_in_flight_is_kept_with_the_session_and_written_with_the_next_change() {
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
    // A reset kept is written, and with it the Matrix whole as it then is:
    // the work in flight, the state and the offset the rows left.
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    let kept = written(&fixture);
    assert_eq!(kept.resets.0, vec![session("s1")]);
    assert_eq!(kept.sessions.0[0].work_id_vector, vec![WorkId("b1".into())]);
    assert_eq!(
        kept.sessions.0[0].observed.state,
        State::Flowing(Flow::Waiting)
    );
    assert_eq!(kept.sessions.0[0].offset, Offset(10));
}

#[test]
fn the_end_of_work_never_started_changes_nothing_and_the_end_of_work_kept_rests_it() {
    let fixture = started_fixture("work-unknown-end", vec![]);
    fixture
        .followed
        .send(events(
            vec![
                Event::PromptSubmitted,
                Event::WorkStarted(WorkId("slq7py38r".into())),
                Event::TurnEnded,
            ],
            10,
        ))
        .unwrap();
    eventually("waiting", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Waiting))
    });
    // The end of an id never started: no change is told, and the work kept
    // is kept.
    let before = observed(&fixture);
    fixture
        .followed
        .send(events(
            vec![
                Event::WorkEnded(WorkId("__orphan_summary__:shell".into())),
                Event::WorkEnded(WorkId("bx320v7en".into())),
            ],
            20,
        ))
        .unwrap();
    eventually("the offset kept", || {
        fixture.emitting.follows().len() == 3 && fixture.emitting.follows()[2].offset == Offset(20)
    });
    assert_eq!(observed(&fixture), before);
    // The end of the work kept rests it: it was kept all the while.
    fixture
        .followed
        .send(events(
            vec![Event::WorkEnded(WorkId("slq7py38r".into()))],
            30,
        ))
        .unwrap();
    eventually("rested", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Rested))
    });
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
    follows_settled(&fixture, 2);
    assert_eq!(state_of(&fixture, "s1"), Some(State::Flowing(Flow::Rested)));
    // Its harness down is written, the Matrix whole as it then is: the
    // offset read so far with it.
    assert_eq!(written(&fixture).sessions.0[0].offset, Offset(10));
    assert_eq!(written_sessions(&fixture), observed(&fixture));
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
        assert_eq!(written_sessions(&fixture), observed(&fixture));
        // The Follow outstanding is its loop's last.
        fixture.followed.send(Following_Data::Quiet).unwrap();
        follows_settled(&fixture, 1);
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
        assert!(observed(&fixture).is_empty());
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
    assert!(written(&fixture).resets.0.is_empty());
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    assert_eq!(written_sessions(&fixture), observed(&fixture));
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
    // The wait is kept where the Matrix is.
    assert_eq!(written(&fixture).resets.0, vec![session("s1")]);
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
    assert!(written(&fixture).resets.0.is_empty());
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
        vec![closed(), Ok(CapsuleOutput::Unlaunchable), started("5")],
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
    assert!(written(&fixture).resets.0.is_empty());
    // Working, then Rested, then its harness down: a subscriber that
    // took none of them is given the last alone, and no Failed.
    let down = match next() {
        Output::Changed(down) => down,
        other => panic!("a change: {other:?}"),
    };
    assert_eq!(down.pane_option, None);
    assert_eq!(down.state, State::Flowing(Flow::Rested));
    // The reset is in progress no more: a Resume brings the harness up.
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("5")));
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
    assert!(written(&fixture).resets.0.is_empty());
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

#[test]
fn a_deferred_reset_whose_close_fails_keeps_the_pane_and_the_session_followed() {
    let fixture = started_fixture("reset-later-unclosed", vec![Ok(CapsuleOutput::Unclosed(4))]);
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
    eventually("the reset's Close", || fixture.capsule.asked().len() == 2);
    assert_eq!(fixture.capsule.asked()[1], CapsuleInput::Close(pane("3")));
    // Its Close failed: the harness is not reset, its pane is kept, and
    // while it is up its Follow is emitted again, from where it was read to.
    eventually("its Follow after the failed reset", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(fixture.emitting.follows()[2].offset, Offset(20));
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("3")));
    assert!(written(&fixture).resets.0.is_empty());
    // What it reads is applied.
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 30))
        .unwrap();
    eventually("working again", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    // The reset is in progress no more: a HarnessReset is kept again.
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    assert_eq!(written(&fixture).resets.0, vec![session("s1")]);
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
        assert_eq!(written_sessions(&fixture), observed(&fixture));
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
    follows_settled(&fixture, 1);
}

#[test]
fn an_end_that_lands_while_a_reset_starts_its_pane_has_that_pane_closed_again_and_the_session_stays_gone(
) {
    let fixture = started_fixture(
        "reset-starting-ended",
        vec![closed(), started("4"), closed()],
    );
    let release = fixture.capsule.hold(2);
    let reset = resetting(&fixture);
    eventually("the reset's Start", || fixture.capsule.asked().len() == 3);
    // Between its Close and its Start the session has no pane: the End
    // closes nothing, and the session leaves.
    assert_eq!(pane_of(&fixture, "s1"), None);
    assert_eq!(
        Input::End(session("s1")).answer(&fixture.claude),
        Output::Ended
    );
    assert_eq!(fixture.capsule.asked().len(), 3);
    assert!(observed(&fixture).is_empty());
    release.send(()).unwrap();
    assert_eq!(reset.join().unwrap(), Output::Reset);
    // The pane the reset started is closed again, and is not kept by a
    // session that is gone: it is not asked for, followed, or written.
    assert_eq!(fixture.capsule.asked()[3], CapsuleInput::Close(pane("4")));
    assert_eq!(fixture.capsule.asked().len(), 4);
    assert!(observed(&fixture).is_empty());
    assert!(written(&fixture).sessions.0.is_empty());
    assert!(written(&fixture).resets.0.is_empty());
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Unknown
    );
    follows_settled(&fixture, 1);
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
    assert!(written(&fixture).resets.0.is_empty());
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
}

/// s1 stopped: a Start answered in pane 3, then its Stop, whose Close is
/// answered.
fn stopped_fixture(label: &str, answers: Vec<Result<CapsuleOutput, Unobserved>>) -> Fixture {
    let mut scripted = vec![closed()];
    scripted.extend(answers);
    let fixture = started_fixture(label, scripted);
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Stopped
    );
    assert_eq!(pane_of(&fixture, "s1"), None);
    fixture
}

/// A Resume of s1 on a thread of its own: its answer is returned when it is
/// done.
fn resuming(fixture: &Fixture) -> std::thread::JoinHandle<Output> {
    let claude = fixture.claude.clone();
    std::thread::spawn(move || Input::Resume(session("s1")).answer(&claude))
}

#[test]
fn a_resume_or_a_harness_reset_that_lands_while_a_resume_starts_its_pane_starts_nothing() {
    let fixture = stopped_fixture("resume-in-progress", vec![started("4"), started("5")]);
    let release = fixture.capsule.hold(2);
    let resume = resuming(&fixture);
    eventually("the Resume's Start", || fixture.capsule.asked().len() == 3);
    // The harness is on its way up: a second Resume starts no second pane,
    // and a HarnessReset does nothing.
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    assert_eq!(fixture.capsule.asked().len(), 3);
    assert!(written(&fixture).resets.0.is_empty());
    release.send(()).unwrap();
    assert_eq!(resume.join().unwrap(), Output::Resumed);
    assert_eq!(fixture.capsule.asked().len(), 3);
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    eventually("its Follow after the Resume", || {
        fixture.emitting.follows().len() == 2
    });
}

#[test]
fn a_stop_or_an_end_that_lands_while_a_resume_starts_its_pane_has_that_pane_closed_again() {
    for (input, answer) in [
        (Input::Stop(session("s1")), Output::Stopped),
        (Input::End(session("s1")), Output::Ended),
    ] {
        let fixture = stopped_fixture("resume-superseded", vec![started("4"), closed()]);
        let release = fixture.capsule.hold(2);
        let resume = resuming(&fixture);
        eventually("the Resume's Start", || fixture.capsule.asked().len() == 3);
        // The session has no pane yet: nothing is closed here.
        assert_eq!(input.answer(&fixture.claude), answer);
        assert_eq!(fixture.capsule.asked().len(), 3);
        release.send(()).unwrap();
        assert_eq!(resume.join().unwrap(), Output::Resumed);
        // The pane the Resume started is closed again: the Stop or the End
        // stands.
        assert_eq!(fixture.capsule.asked()[3], CapsuleInput::Close(pane("4")));
        assert_eq!(fixture.capsule.asked().len(), 4);
        assert_eq!(pane_of(&fixture, "s1"), None);
        follows_settled(&fixture, 1);
        assert_eq!(written_sessions(&fixture), observed(&fixture));
    }
}

#[test]
fn a_row_writes_no_file_and_what_cannot_be_read_again_writes_the_matrix_whole() {
    let fixture = started_fixture("rows-unwritten", vec![closed()]);
    let at_start = written(&fixture);
    // Rows that move the state, the tokens, the work in flight and the
    // offset move the Matrix in memory alone.
    fixture
        .followed
        .send(events(
            vec![
                Event::PromptSubmitted,
                Event::ContextSize(Tokens(48_210)),
                Event::WorkStarted(WorkId("b1".into())),
                Event::TurnEnded,
            ],
            50,
        ))
        .unwrap();
    eventually("waiting", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Waiting))
    });
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    // The next Follow reads from where it was read to; no file is written.
    assert_eq!(fixture.emitting.follows()[1].offset, Offset(50));
    assert_eq!(written(&fixture), at_start);
    fixture
        .followed
        .send(events(vec![Event::WorkEnded(WorkId("b1".into()))], 80))
        .unwrap();
    eventually("rested", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Rested))
    });
    eventually("the Follow after it", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(written(&fixture), at_start);
    // Its harness taken down cannot be read again: the Matrix is written
    // whole as it then is, the rows' offset, state and tokens with it.
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Stopped
    );
    let stopped = written(&fixture);
    assert_eq!(stopped.sessions.0[0].offset, Offset(80));
    assert_eq!(stopped.sessions.0[0].observed.tokens, Tokens(48_210));
    assert_eq!(
        stopped.sessions.0[0].observed.state,
        State::Flowing(Flow::Rested)
    );
    assert_eq!(written_sessions(&fixture), observed(&fixture));
}

#[test]
fn end_closes_its_pane_and_the_session_is_kept_no_more() {
    let fixture = started_fixture("end", vec![closed()]);
    assert_eq!(
        Input::End(session("s1")).answer(&fixture.claude),
        Output::Ended
    );
    assert_eq!(fixture.capsule.asked()[1], CapsuleInput::Close(pane("3")));
    assert!(observed(&fixture).is_empty());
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
    assert!(observed(&fixture).is_empty());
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
fn a_list_leaves_alone_a_pane_started_after_it_asked_the_capsule() {
    // The Capsule answers the Resume's Start before the List it was asked
    // first, which is held.
    let fixture = stopped_fixture(
        "list-raced",
        vec![started("4"), Ok(CapsuleOutput::Listed(vec![]))],
    );
    let release = fixture.capsule.hold(2);
    let claude = fixture.claude.clone();
    let list = std::thread::spawn(move || Input::List.answer(&claude));
    eventually("the List asked", || fixture.capsule.asked().len() == 3);
    assert_eq!(
        fixture.capsule.asked()[2],
        CapsuleInput::List(Session("main".into()))
    );
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    release.send(()).unwrap();
    let Output::Listed(listed) = list.join().unwrap() else {
        panic!("a list");
    };
    // The Capsule did not list pane 4, but it was started after the List
    // asked: it runs, and the session keeps it.
    assert_eq!(listed[0].pane_option, Some(pane("4")));
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    // It is followed, from the Resume.
    eventually("its Follow after the Resume", || {
        fixture.emitting.follows().len() == 2
    });
    assert_eq!(written_sessions(&fixture), observed(&fixture));
}

#[test]
fn a_list_leaves_alone_the_pane_a_reset_started_after_it_asked_the_capsule() {
    // The List is asked while the session holds pane 3, and is held. The
    // reset closes pane 3 and starts pane 4 meanwhile, which the Capsule
    // answers before the List it was asked first.
    let fixture = started_fixture(
        "list-reset-raced",
        vec![closed(), started("4"), Ok(CapsuleOutput::Listed(vec![]))],
    );
    let release = fixture.capsule.hold(1);
    let claude = fixture.claude.clone();
    let list = std::thread::spawn(move || Input::List.answer(&claude));
    eventually("the List asked", || fixture.capsule.asked().len() == 2);
    assert_eq!(
        fixture.capsule.asked()[1],
        CapsuleInput::List(Session("main".into()))
    );
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    release.send(()).unwrap();
    let Output::Listed(listed) = list.join().unwrap() else {
        panic!("a list");
    };
    // The Capsule lists neither pane 3 nor pane 4. Pane 3 was held when it
    // was asked, but it is not held now; pane 4 was not held then: the
    // session keeps the pane it runs.
    assert_eq!(listed[0].pane_option, Some(pane("4")));
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("4")));
    assert_eq!(fixture.capsule.asked().len(), 4);
    eventually("its Follow after the reset", || {
        fixture.emitting.follows().len() == 2
    });
    follows_settled(&fixture, 2);
    assert_eq!(written_sessions(&fixture), observed(&fixture));
}

#[test]
fn a_list_the_capsule_refuses_or_leaves_unanswered_tells_every_session_as_it_was() {
    let fixture = started_fixture(
        "list-refused",
        vec![Ok(CapsuleOutput::Unlisted(9)), Err(Unobserved::Unsubmitted)],
    );
    let before = observed(&fixture);
    assert_eq!(before[0].pane_option, Some(pane("3")));
    assert_eq!(
        Input::List.answer(&fixture.claude),
        Output::Listed(before.clone())
    );
    assert_eq!(
        Input::List.answer(&fixture.claude),
        Output::Listed(before.clone())
    );
    assert_eq!(observed(&fixture), before);
}

#[test]
fn a_list_where_one_session_refuses_tells_its_sessions_as_they_were_and_reads_the_others_anew() {
    let side = |number: &str| Pane {
        session: Session("side".into()),
        pane_id: PaneId(number.into()),
    };
    let fixture = fixture(
        "list-one-refuses",
        vec![],
        vec![
            Ok(CapsuleOutput::Unlisted(9)),
            Ok(CapsuleOutput::Listed(vec![])),
        ],
    );
    for (id, pane) in [("in-main", pane("3")), ("in-side", side("9"))] {
        Input::Adopt(Adopt_Data {
            session_id: session(id),
            thread_name: thread_name(),
            model: opus(),
            directory: Directory("/work".into()),
            pane_option: Some(pane),
        })
        .answer(&fixture.claude);
    }
    eventually("both Follows", || fixture.emitting.follows().len() == 2);
    // The one in main has its Follow end: a List sets it going again,
    // whatever its Session answers.
    fixture
        .followed
        .send(Following_Data::Unfollowed(2))
        .unwrap();
    follows_settled(&fixture, 2);
    let Output::Listed(listed) = Input::List.answer(&fixture.claude) else {
        panic!("a list, whatever one Session answers");
    };
    assert_eq!(
        fixture.capsule.asked(),
        vec![
            CapsuleInput::List(Session("main".into())),
            CapsuleInput::List(Session("side".into())),
        ]
    );
    // Main refused: its session is as it was, up. Side answered, and no
    // longer lists its pane: its session is down.
    assert_eq!(
        listed
            .iter()
            .map(|observed| (observed.session_id.0.as_str(), observed.pane_option.clone()))
            .collect::<Vec<_>>(),
        vec![("in-main", Some(pane("3"))), ("in-side", None)]
    );
    assert_eq!(listed, observed(&fixture));
    assert_eq!(written_sessions(&fixture), listed);
    eventually("a Follow again", || fixture.emitting.follows().len() == 3);
}

#[test]
fn a_list_where_one_session_gives_no_answer_tells_its_sessions_as_they_were_and_reads_the_others_anew(
) {
    let side = |number: &str| Pane {
        session: Session("side".into()),
        pane_id: PaneId(number.into()),
    };
    // The Capsule is asked for the Session configured first, then for each
    // other a pane is kept in; each answers for its own panes alone.
    for (silent, answers, expected) in [
        (
            "main",
            vec![
                Err(Unobserved::Unanswered),
                Ok(CapsuleOutput::Listed(vec![])),
            ],
            vec![("in-main", Some(pane("3"))), ("in-side", None)],
        ),
        (
            "side",
            vec![
                Ok(CapsuleOutput::Listed(vec![])),
                Err(Unobserved::Unsubmitted),
            ],
            vec![("in-main", None), ("in-side", Some(side("9")))],
        ),
    ] {
        let fixture = fixture("list-one-silent", vec![], answers);
        for (id, pane) in [("in-main", pane("3")), ("in-side", side("9"))] {
            Input::Adopt(Adopt_Data {
                session_id: session(id),
                thread_name: thread_name(),
                model: opus(),
                directory: Directory("/work".into()),
                pane_option: Some(pane),
            })
            .answer(&fixture.claude);
        }
        eventually("both Follows", || fixture.emitting.follows().len() == 2);
        let Output::Listed(listed) = Input::List.answer(&fixture.claude) else {
            panic!("a list, whatever one Session answers: {silent}");
        };
        assert_eq!(
            fixture.capsule.asked(),
            vec![
                CapsuleInput::List(Session("main".into())),
                CapsuleInput::List(Session("side".into())),
            ]
        );
        // The Session that gave no answer has its session as it was, up and
        // in its pane; the other lists none of the panes it holds, so its
        // session is down.
        assert_eq!(
            listed
                .iter()
                .map(|observed| (observed.session_id.0.as_str(), observed.pane_option.clone()))
                .collect::<Vec<_>>(),
            expected,
            "{silent} gave no answer"
        );
        assert_eq!(listed, observed(&fixture));
        assert_eq!(written_sessions(&fixture), listed);
    }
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
    follows_settled(&fixture, 1);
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
    follows_settled(fixture, follows);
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
    assert!(written(&fixture).resets.0.is_empty());
}

/// Waits until the session's loop has ended on a Follow that was not
/// observed, then that nothing more is emitted on its own.
fn unobserved_and_quiet(fixture: &Fixture, unobserved: Unobserved, follows: usize) {
    fixture.followed.unobserved(unobserved).unwrap();
    follows_settled(fixture, follows);
}

#[test]
fn a_follow_that_went_unobserved_ends_the_loop_and_is_emitted_again_by_the_next_list_resume_harness_reset_or_configure(
) {
    let fixture = started_fixture(
        "refollow-unobserved",
        vec![
            Ok(CapsuleOutput::Listed(vec![known("3")])),
            closed(),
            started("4"),
        ],
    );
    // The loop ends, and the session is as it was: up, in its pane.
    unobserved_and_quiet(&fixture, Unobserved::Unanswered, 1);
    assert_eq!(pane_of(&fixture, "s1"), Some(pane("3")));
    assert_eq!(state_of(&fixture, "s1"), Some(State::Dry));
    // A List sets it going again, from where it was read to.
    let Output::Listed(listed) = Input::List.answer(&fixture.claude) else {
        panic!("a list");
    };
    assert_eq!(listed[0].pane_option, Some(pane("3")));
    eventually("its Follow after the List", || {
        fixture.emitting.follows().len() == 2
    });
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 10))
        .unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 3);
    // A Resume of a session up starts nothing, and follows it again.
    unobserved_and_quiet(&fixture, Unobserved::Unsubmitted, 3);
    assert_eq!(
        Input::Resume(session("s1")).answer(&fixture.claude),
        Output::Resumed
    );
    eventually("its Follow after the Resume", || {
        fixture.emitting.follows().len() == 4
    });
    assert_eq!(fixture.emitting.follows()[3].offset, Offset(10));
    assert_eq!(fixture.capsule.asked().len(), 2);
    // New transcripts are followed.
    unobserved_and_quiet(&fixture, Unobserved::Unanswered, 4);
    claude_harness::meta::Answerable::answer(
        &claude_harness::meta::Input::Configure(Set::Transcripts(Transcripts("/elsewhere".into()))),
        &fixture.claude,
    );
    eventually("its Follow after the Configure", || {
        fixture.emitting.follows().len() == 5
    });
    assert_eq!(
        fixture.emitting.follows()[4].transcripts,
        Transcripts("/elsewhere".into())
    );
    // A HarnessReset of a session that works waits for its next Rested,
    // which its Follow, emitted again, reads.
    unobserved_and_quiet(&fixture, Unobserved::Unsubmitted, 5);
    assert_eq!(
        Input::HarnessReset(session("s1")).answer(&fixture.claude),
        Output::Reset
    );
    eventually("its Follow after the HarnessReset", || {
        fixture.emitting.follows().len() == 6
    });
    fixture
        .followed
        .send(events(vec![Event::TurnEnded], 20))
        .unwrap();
    eventually("the reset", || pane_of(&fixture, "s1") == Some(pane("4")));
    assert!(written(&fixture).resets.0.is_empty());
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
    assert_eq!(opened, observed(&fixture));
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
    eventually("both changes", || observed(&fixture)[0].tokens == Tokens(9));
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
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    fixture
        .followed
        .send(events(vec![Event::WorkEnded(work)], 60))
        .unwrap();
    eventually("rested", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Rested))
    });
}

#[test]
fn a_quiet_follow_changes_nothing_and_is_emitted_again_while_the_harness_is_up() {
    let fixture = started_fixture("quiet", vec![closed()]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 12))
        .unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    let before = observed(&fixture);
    fixture.followed.send(Following_Data::Quiet).unwrap();
    eventually("the Follow after the quiet one", || {
        fixture.emitting.follows().len() == 3
    });
    assert_eq!(observed(&fixture), before);
    assert_eq!(fixture.emitting.follows()[2].offset, Offset(12));
    // Its harness goes down while a Follow is outstanding: that Follow,
    // quiet, is the loop's last.
    assert_eq!(
        Input::Stop(session("s1")).answer(&fixture.claude),
        Output::Stopped
    );
    fixture.followed.send(Following_Data::Quiet).unwrap();
    follows_settled(&fixture, 3);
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
    let matrix = written(&fixture);
    assert_eq!(matrix.configuration.session, Session("side".into()));
    assert_eq!(
        matrix.configuration.transcripts,
        Transcripts("/example/claude/projects".into())
    );
}

#[test]
fn a_configure_whose_matrix_cannot_be_written_is_unconfigured_and_changes_nothing() {
    let fixture = fixture("unconfigured", vec![minted("s1")], vec![started("3")]);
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
    assert!(!MatrixFile::in_state(fixture.sandbox.path()).exists());
    // Nothing changed in memory either: a pane is started in the Session
    // configured before, and followed under the transcripts and with the
    // Follow time configured before.
    assert_eq!(
        Input::Start(start()).answer(&fixture.claude),
        Output::Started(session("s1"))
    );
    assert_eq!(
        fixture.capsule.asked(),
        vec![capsule_start(Launch::Begin(session("s1")), "/work")]
    );
    eventually("its Follow", || fixture.emitting.follows().len() == 1);
    let follow = &fixture.emitting.follows()[0];
    assert_eq!(follow.transcripts, Transcripts("/projects".into()));
    assert_eq!(follow.milliseconds, Milliseconds(60_000));
}

#[test]
fn a_follow_time_of_zero_or_less_is_unconfigured_and_changes_nothing() {
    let fixture = started_fixture("follow-time-not-kept", vec![]);
    let file = MatrixFile::in_state(fixture.sandbox.path());
    let written = file.read().expect("the file the Nexus holds");
    for milliseconds in [0, -1, i64::MIN] {
        assert_eq!(
            claude_harness::meta::Answerable::answer(
                &claude_harness::meta::Input::Configure(Set::FollowTime(Milliseconds(
                    milliseconds
                ))),
                &fixture.claude,
            ),
            claude_harness::meta::Output::Unconfigured,
            "Follow time {milliseconds}"
        );
    }
    assert_eq!(file.read().expect("the file, unchanged"), written);
    // The time kept stays: the next Follow carries it.
    fixture.followed.send(Following_Data::Quiet).unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    assert_eq!(
        fixture.emitting.follows()[1].milliseconds,
        Milliseconds(60_000)
    );
    // And the least time above zero is kept.
    assert_eq!(
        claude_harness::meta::Answerable::answer(
            &claude_harness::meta::Input::Configure(Set::FollowTime(Milliseconds(1))),
            &fixture.claude,
        ),
        claude_harness::meta::Output::Configured(Set::FollowTime(Milliseconds(1)))
    );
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

/// A second Nexus over the Matrix the first one's file holds, its Capsule
/// the first one's, its emitter a script of its own.
fn started_again(fixture: &Fixture) -> (Nexus, Arc<Emitting>, Answers) {
    let (followed, follows) = Answers::opened();
    let again = Arc::new(Emitting {
        asked: Mutex::new(Vec::new()),
        mints: Mutex::new(VecDeque::new()),
        follows: Mutex::new(follows),
    });
    let claude = Claude::new(
        written(fixture),
        MatrixFile::in_state(fixture.sandbox.path()),
        ScriptedEmitter(Arc::clone(&again)),
        ScriptedCapsule(Arc::clone(&fixture.capsule)),
        admission(),
    );
    (claude, again, followed)
}

/// Each session followed, by its id, and the offset its Follow reads from.
fn followed_from(emitting: &Emitting) -> Vec<(String, Offset)> {
    let mut followed: Vec<(String, Offset)> = emitting
        .follows()
        .into_iter()
        .map(|follow| (follow.session_id.0, follow.offset))
        .collect();
    followed.sort_by(|one, other| one.0.cmp(&other.0));
    followed
}

#[test]
fn a_nexus_that_starts_again_keeps_its_sessions_and_reads_again_the_rows_of_each() {
    let fixture = started_fixture("restart", vec![started("6"), closed()]);
    fixture
        .followed
        .send(events(vec![Event::PromptSubmitted], 33))
        .unwrap();
    eventually("working", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    // A second session, whose pane is closed: the Matrix is written whole
    // as it then is, s1's rows with it.
    fixture
        .emitting
        .mints
        .lock()
        .unwrap()
        .push_back(minted("s2"));
    Input::Start(start()).answer(&fixture.claude);
    Input::Stop(session("s2")).answer(&fixture.claude);
    assert_eq!(written(&fixture).sessions.0.len(), 2);
    let (claude, again, _followed) = started_again(&fixture);
    assert_eq!(told(&claude), observed(&fixture));
    claude.begin();
    // Each session's rows after the offset written are read again: s1's,
    // whose harness is up, and s2's, whose harness is down, once.
    eventually("both Follows", || again.follows().len() == 2);
    assert_eq!(
        followed_from(&again),
        vec![
            ("s1".to_string(), Offset(33)),
            ("s2".to_string(), Offset(0))
        ]
    );
    std::thread::sleep(SETTLE);
    assert_eq!(again.follows().len(), 2);
}

#[test]
fn a_nexus_that_starts_again_reads_the_rows_after_the_offset_written_to_the_same_state() {
    let fixture = started_fixture("restart-rows", vec![]);
    fixture
        .followed
        .send(events(
            vec![Event::PromptSubmitted, Event::ContextSize(Tokens(48_210))],
            33,
        ))
        .unwrap();
    eventually("working", || {
        state_of(&fixture, "s1") == Some(State::Flowing(Flow::Working))
    });
    let before = observed(&fixture);
    // The rows were not written: the file holds the session as it began.
    let (claude, again, followed) = started_again(&fixture);
    assert_eq!(told(&claude)[0].state, State::Dry);
    claude.begin();
    eventually("its Follow", || again.follows().len() == 1);
    assert_eq!(again.follows()[0].offset, Offset(0));
    // Read again, the same rows bring it to the same state.
    followed
        .send(events(
            vec![Event::PromptSubmitted, Event::ContextSize(Tokens(48_210))],
            33,
        ))
        .unwrap();
    eventually("the same state", || told(&claude) == before);
    eventually("its next Follow", || again.follows().len() == 2);
    assert_eq!(again.follows()[1].offset, Offset(33));
}

#[test]
fn every_failure_reaches_a_subscriber_that_has_not_taken_the_one_before() {
    use futures_util::StreamExt;
    let fixture = started_fixture("failures", vec![]);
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
    let first = harness::Failure("API Error: overloaded".into());
    let second = harness::Failure("You've hit your weekly limit".into());
    // Two turns, each failed, told before the subscriber takes any of it.
    fixture
        .followed
        .send(events(
            vec![
                Event::PromptSubmitted,
                Event::Failed(first.clone()),
                Event::PromptSubmitted,
                Event::Failed(second.clone()),
            ],
            80,
        ))
        .unwrap();
    eventually("its next Follow", || fixture.emitting.follows().len() == 2);
    // Its changes, the newest alone; and each failure, in order.
    let Output::Changed(rested) = next() else {
        panic!("a change");
    };
    assert_eq!(rested.state, State::Flowing(Flow::Rested));
    for failure in [first, second] {
        assert_eq!(
            next(),
            Output::Failed(Failed_Data {
                session_id: session("s1"),
                failure,
            })
        );
    }
    assert!(runtime
        .block_on(async { tokio::time::timeout(Duration::from_millis(100), stream.next()).await })
        .is_err());
}

/// A Capsule on a socket of its own: it settles the greeting, reads the
/// one query of its exchange and answers it, as `nexus-serving` does.
mod over_a_socket {
    use super::*;
    use nexus_exchange::{EndingFrameReading, ValueRestoring, ValueWriting};
    use signal::{
        Conclusion, Delivery, Dispatch, FrameCapacity, Greeting as GreetingTrait, HandshakeReceipt,
    };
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
                    HandshakeReceipt::ContractMismatch(<CapsuleInput as GreetingTrait>::GREETING)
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
