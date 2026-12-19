//! What a subscriber is told, through the public surface of
//! `claude-harness-nexus`'s `Subscribers`: `Subscribed` once, then each
//! session's newest `Changed` and `Failed` alone, and a subscription let go
//! once its stream is dropped.

use capsule::signal::{Model, QuintupleEffort};
use claude_harness::signal::{Failed_Data, Observed};
use claude_harness_nexus::{ObservedSessions, Subscribers, Told};
use futures_util::StreamExt;
use harness::{Failure, Flow, SessionId, State, Tokens};
use loom::{Aspect, Domain, Faculty, ThreadName};
use signal::Frame;

fn observed(id: &str, tokens: i64) -> Observed {
    Observed {
        session_id: SessionId(id.into()),
        thread_name: ThreadName {
            domain: Domain("Test".into()),
            aspect: Aspect::Spiritual(Faculty("Design".into())),
        },
        model: Model::Opus(QuintupleEffort::High),
        state: State::Flowing(Flow::Working),
        tokens: Tokens(tokens),
        pane_option: None,
    }
}

fn failed(id: &str, failure: &str) -> Told {
    Told::Failed(Failed_Data {
        session_id: SessionId(id.into()),
        failure: Failure(failure.into()),
    })
}

fn frames(stream: signal::Stream<ObservedSessions, Told>) -> Vec<Frame<ObservedSessions, Told>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(stream.collect::<Vec<_>>())
}

#[test]
fn a_subscriber_behind_is_given_each_sessions_newest_alone_in_the_order_first_told() {
    let subscribers = Subscribers::of(ObservedSessions(vec![observed("a", 0)]));
    let stream = subscribers.open();
    for tokens in 1..=1000 {
        subscribers.tell(Told::Changed(observed("a", tokens)));
        subscribers.tell(Told::Changed(observed("b", tokens)));
    }
    subscribers.tell(failed("a", "first"));
    subscribers.tell(failed("a", "second"));
    drop(subscribers);
    assert_eq!(
        frames(stream),
        vec![
            Frame::Opened(ObservedSessions(vec![observed("a", 0)])),
            Frame::Changed(Told::Changed(observed("a", 1000))),
            Frame::Changed(Told::Changed(observed("b", 1000))),
            Frame::Changed(failed("a", "second")),
        ]
    );
}

#[test]
fn a_subscription_opens_on_what_was_told_before_it_and_a_failure_changes_no_session() {
    let subscribers = Subscribers::of(ObservedSessions(Vec::new()));
    subscribers.tell(Told::Changed(observed("a", 5)));
    subscribers.tell(failed("a", "gone"));
    let mut ended = observed("b", 0);
    subscribers.tell(Told::Changed(ended.clone()));
    ended.state = State::Ended;
    subscribers.tell(Told::Changed(ended));
    let stream = subscribers.open();
    drop(subscribers);
    assert_eq!(
        frames(stream),
        vec![Frame::Opened(ObservedSessions(vec![observed("a", 5)]))]
    );
}

#[test]
fn a_subscription_dropped_is_let_go_at_the_next_change() {
    let subscribers = Subscribers::of(ObservedSessions(Vec::new()));
    let stream = subscribers.open();
    assert_eq!(subscribers.subscriptions_held(), 1);
    drop(stream);
    subscribers.tell(Told::Changed(observed("a", 1)));
    assert_eq!(subscribers.subscriptions_held(), 0);
}
