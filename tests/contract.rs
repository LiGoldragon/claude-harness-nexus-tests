//! The Claude Harness Nexus's contracts, through the public surface of
//! `claude-harness-contract`: what each contract's digest covers, and what
//! each socket greets and refuses.

use signal::{ContractDigest, Contracted, Greeting, Handshake, HandshakeReceipt};

/// These two values identify the 1.2 wire to outside clients: the public
/// socket's greeting and the meta socket's, each the digest of its `Input`
/// composed with its `Output`'s, and `<X as Greeting>::GREETING` the same
/// value.
#[test]
fn both_sockets_greet_the_release_peer() {
    assert_eq!(
        <claude_harness::signal::Input as Greeting>::GREETING,
        ContractDigest(6_725_063_809_296_361_532)
    );
    assert_eq!(
        <claude_harness::meta::Input as Greeting>::GREETING,
        ContractDigest(6_180_509_897_925_633_680)
    );
}

/// The public contract covers what it imports: the digest of the `Input`
/// takes in the digests of the harness's, the Loom's and the Capsule's types
/// it names, so a change in any of them changes it; the `Output`'s digest
/// takes in the types it names (the session's id, the observed session three
/// times, the failure and what the Nexus has not observed), and the meta
/// signal's `Set`, `Input` and `Output` compose as their ethos names them. The
/// greeting is the `Input`'s digest composed with the `Output`'s.
#[test]
fn the_public_contract_covers_what_it_imports() {
    type SessionId = harness::SessionId;
    type ThreadName = loom::ThreadName;
    type Model = capsule::signal::Model;
    type Directory = capsule::signal::Directory;
    type Pane = capsule::signal::Pane;
    type Session = capsule::signal::Session;
    type Milliseconds = capsule::signal::Milliseconds;
    type Transcripts = harness::Transcripts;
    type Failure = harness::Failure;
    type Unobserved = nexus::Unobserved;
    type Observed = claude_harness::signal::Observed;
    assert_eq!(
        <claude_harness::signal::Input as Contracted>::CONTRACT_DIGEST,
        Handshake::composed(
            ContractDigest(4_511_239_700_451_756_163),
            &[
                <ThreadName as Contracted>::CONTRACT_DIGEST,
                <Model as Contracted>::CONTRACT_DIGEST,
                <Directory as Contracted>::CONTRACT_DIGEST,
                <SessionId as Contracted>::CONTRACT_DIGEST,
                <ThreadName as Contracted>::CONTRACT_DIGEST,
                <Model as Contracted>::CONTRACT_DIGEST,
                <Directory as Contracted>::CONTRACT_DIGEST,
                <Pane as Contracted>::CONTRACT_DIGEST,
                <SessionId as Contracted>::CONTRACT_DIGEST,
                <SessionId as Contracted>::CONTRACT_DIGEST,
                <SessionId as Contracted>::CONTRACT_DIGEST,
                <SessionId as Contracted>::CONTRACT_DIGEST,
            ],
        ),
    );
    assert_eq!(
        <claude_harness::signal::Output as Contracted>::CONTRACT_DIGEST,
        Handshake::composed(
            ContractDigest(-8_907_811_970_886_434_447),
            &[
                <SessionId as Contracted>::CONTRACT_DIGEST,
                <Observed as Contracted>::CONTRACT_DIGEST,
                <Observed as Contracted>::CONTRACT_DIGEST,
                <Observed as Contracted>::CONTRACT_DIGEST,
                <SessionId as Contracted>::CONTRACT_DIGEST,
                <Failure as Contracted>::CONTRACT_DIGEST,
                <Unobserved as Contracted>::CONTRACT_DIGEST,
            ],
        ),
    );
    assert_eq!(
        <claude_harness::meta::Set as Contracted>::CONTRACT_DIGEST,
        Handshake::composed(
            ContractDigest(7_132_268_742_214_579_919),
            &[
                <Transcripts as Contracted>::CONTRACT_DIGEST,
                <Session as Contracted>::CONTRACT_DIGEST,
                <Milliseconds as Contracted>::CONTRACT_DIGEST,
            ],
        ),
    );
    assert_eq!(
        <claude_harness::meta::Input as Contracted>::CONTRACT_DIGEST,
        Handshake::composed(
            ContractDigest(6_662_815_775_755_083_738),
            &[<claude_harness::meta::Set as Contracted>::CONTRACT_DIGEST],
        ),
    );
    assert_eq!(
        <claude_harness::meta::Output as Contracted>::CONTRACT_DIGEST,
        Handshake::composed(
            ContractDigest(1_680_212_034_508_709_934),
            &[<claude_harness::meta::Set as Contracted>::CONTRACT_DIGEST],
        ),
    );
    assert_eq!(
        <claude_harness::signal::Input as Greeting>::GREETING,
        Handshake::composed(
            <claude_harness::signal::Input as Contracted>::CONTRACT_DIGEST,
            &[<claude_harness::signal::Output as Contracted>::CONTRACT_DIGEST],
        ),
    );
    assert_eq!(
        <claude_harness::meta::Input as Greeting>::GREETING,
        Handshake::composed(
            <claude_harness::meta::Input as Contracted>::CONTRACT_DIGEST,
            &[<claude_harness::meta::Output as Contracted>::CONTRACT_DIGEST],
        ),
    );
}

/// The Capsule the Nexus calls is greeted with the greeting of the Capsule's
/// own public signal, which is the greeting the Capsule serves, its signal
/// coming in nothing wrapped: this value is the one its own tests pin.
#[test]
fn the_capsule_is_greeted_with_its_own_public_signal() {
    assert_eq!(
        <capsule::signal::Input as Greeting>::GREETING,
        ContractDigest(1_933_157_206_963_538_476)
    );
    assert_eq!(
        capsule::signal::Input::greeting().contract_digest,
        <capsule::signal::Input as Greeting>::GREETING
    );
}

#[test]
fn a_peer_on_another_contract_is_refused_with_the_current_greeting() {
    let other = Handshake {
        contract_digest: ContractDigest(1),
    };
    assert_eq!(
        claude_harness::signal::Input::receipt(&other),
        HandshakeReceipt::ContractMismatch(<claude_harness::signal::Input as Greeting>::GREETING)
    );
    assert_eq!(
        claude_harness::signal::Input::receipt(&claude_harness::meta::Input::greeting()),
        HandshakeReceipt::ContractMismatch(<claude_harness::signal::Input as Greeting>::GREETING)
    );
    assert_eq!(
        claude_harness::meta::Input::receipt(&claude_harness::signal::Input::greeting()),
        HandshakeReceipt::ContractMismatch(<claude_harness::meta::Input as Greeting>::GREETING)
    );
}
