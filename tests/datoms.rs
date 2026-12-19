//! The inputs and the outputs of the Notion's "By hand", read and written as
//! their datoms.

use capsule::signal::{Directory, Model, Pane, PaneId, QuintupleEffort, Session};
use claude_harness::meta;
use claude_harness::signal::{Adopt_Data, Failed_Data, Input, Observed, Output, Start_Data};
use harness::{Failure, Flow, SessionId, State, Tokens};
use loom::{Aspect, Domain, Faculty, ThreadName};
use shared_translator::{decode, encode};
use translator_serving::{Budgeting, ValidTextBudget};

const SESSION: &str = "0b9f3c1e-5a7d-4e2b-9c41-7d2a6f8e1b30";
const OTHER: &str = "5c81d2f7-3a06-4e9b-b1d4-08f7a2c6e935";

fn read<Value: datom_codec::Composing>(text: &str) -> Value {
    decode::<Value>(text, &mut ValidTextBudget::MAXIMUM.budget()).expect(text)
}

fn session(id: &str) -> SessionId {
    SessionId(id.into())
}

fn thread_name(domain: &str, aspect: Aspect) -> ThreadName {
    ThreadName {
        domain: Domain(domain.into()),
        aspect,
    }
}

fn design() -> Aspect {
    Aspect::Spiritual(Faculty("Design".into()))
}

fn pane(number: &str) -> Pane {
    Pane {
        session: Session("main".into()),
        pane_id: PaneId(number.into()),
    }
}

#[test]
fn the_inputs_of_the_notion_are_read() {
    assert_eq!(
        read::<Input>(
            "Start.{
              { Harness Spiritual.Design }
              Fable.ExtraHigh
              /home/li/primary }"
        ),
        Input::Start(Start_Data {
            thread_name: thread_name("Harness", design()),
            model: Model::Fable(QuintupleEffort::ExtraHigh),
            directory: Directory("/home/li/primary".into()),
        })
    );
    assert_eq!(
        read::<Input>(&format!(
            "Adopt.{{
              {OTHER}
              {{ Capsule Spiritual.Design }}
              Opus.High
              /home/li/primary
              Some.{{ main 7 }} }}"
        )),
        Input::Adopt(Adopt_Data {
            session_id: session(OTHER),
            thread_name: thread_name("Capsule", design()),
            model: Model::Opus(QuintupleEffort::High),
            directory: Directory("/home/li/primary".into()),
            pane_option: Some(pane("7")),
        })
    );
    assert!(matches!(
        read::<Input>(&format!(
            "Adopt.{{ {OTHER} {{ Capsule Spiritual.Design }} Opus.High /home/li/primary None }}"
        )),
        Input::Adopt(Adopt_Data {
            pane_option: None,
            ..
        })
    ));
    assert_eq!(read::<Input>("List"), Input::List);
    assert_eq!(read::<Input>("Subscribe"), Input::Subscribe);
    for (text, input) in [
        (
            "HarnessReset",
            Input::HarnessReset as fn(SessionId) -> Input,
        ),
        ("Stop", Input::Stop),
        ("Resume", Input::Resume),
        ("End", Input::End),
    ] {
        assert_eq!(
            read::<Input>(&format!("{text}.{SESSION}")),
            input(session(SESSION))
        );
    }
}

#[test]
fn the_outputs_of_the_notion_are_written_and_read_back() {
    let listed = Output::Listed(vec![
        Observed {
            session_id: session(SESSION),
            thread_name: thread_name("Harness", design()),
            model: Model::Fable(QuintupleEffort::ExtraHigh),
            state: State::Dry,
            tokens: Tokens(0),
            pane_option: Some(pane("3")),
        },
        Observed {
            session_id: session(OTHER),
            thread_name: thread_name("Capsule", design()),
            model: Model::Opus(QuintupleEffort::High),
            state: State::Flowing(Flow::Rested),
            tokens: Tokens(84_210),
            pane_option: Some(pane("7")),
        },
    ]);
    let written = format!(
        "Listed.[
          {{ {SESSION} {{ Harness Spiritual.Design }} Fable.ExtraHigh Dry 0 Some.{{ main 3 }} }}
          {{ {OTHER} {{ Capsule Spiritual.Design }} Opus.High Flowing.Rested 84210 Some.{{ main 7 }} }} ]"
    );
    assert_eq!(read::<Output>(&written), listed);
    assert_eq!(read::<Output>(&encode(&listed)), listed);
    let down = Output::Changed(Observed {
        session_id: session(SESSION),
        thread_name: thread_name("Harness", design()),
        model: Model::Fable(QuintupleEffort::ExtraHigh),
        state: State::Flowing(Flow::Rested),
        tokens: Tokens(12),
        pane_option: None,
    });
    assert_eq!(read::<Output>(&encode(&down)), down);
    let failed = Output::Failed(Failed_Data {
        session_id: session(SESSION),
        failure: Failure("You've hit your weekly limit · resets 7am".into()),
    });
    assert_eq!(read::<Output>(&encode(&failed)), failed);
    for (text, output) in [
        ("Adopted", Output::Adopted),
        ("Stopped", Output::Stopped),
        ("Resumed", Output::Resumed),
        ("Reset", Output::Reset),
        ("Ended", Output::Ended),
        ("Unknown", Output::Unknown),
        ("Unlaunchable", Output::Unlaunchable),
        ("Refused.1", Output::Refused(1)),
    ] {
        assert_eq!(read::<Output>(text), output);
        assert_eq!(encode(&output), text);
    }
    assert_eq!(
        read::<Output>(&format!("Started.{SESSION}")),
        Output::Started(session(SESSION))
    );
    assert_eq!(
        read::<Output>("Unobserved.Unanswered"),
        Output::Unobserved(nexus::Unobserved::Unanswered)
    );
}

#[test]
fn the_meta_inputs_of_the_notion_are_read_and_answered_as_they_were_asked() {
    for (asked, answered) in [
        (
            "Configure.Transcripts./example/claude/projects",
            "Configured.Transcripts./example/claude/projects",
        ),
        ("Configure.Session.main", "Configured.Session.main"),
        ("Configure.FollowTime.60000", "Configured.FollowTime.60000"),
    ] {
        let meta::Input::Configure(set) = read::<meta::Input>(asked);
        assert_eq!(
            read::<meta::Output>(answered),
            meta::Output::Configured(set.clone())
        );
        assert_eq!(encode(&meta::Output::Configured(set)), answered);
    }
    assert_eq!(
        read::<meta::Output>("Unconfigured"),
        meta::Output::Unconfigured
    );
    assert_eq!(encode(&meta::Output::Unconfigured), "Unconfigured");
}
