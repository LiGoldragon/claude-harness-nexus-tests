//! The Claude Harness Nexus's contracts, through the public surface of
//! `claude-harness-contract`: what each contract's digest covers, and what
//! each socket greets and refuses.

use signal::{ContractDigest, Contracted, Handshake, HandshakeReceipt};

/// These two values identify the 1.1 wire to outside clients: the public
/// socket's greeting and the meta socket's, each the digest of its contract
/// and of the contracts it imports.
#[test]
fn both_sockets_greet_the_release_peer() {
    assert_eq!(
        claude_harness::signal::Input::greeting().contract_digest,
        ContractDigest(-6_230_798_714_045_053_707)
    );
    assert_eq!(
        claude_harness::meta::Input::greeting().contract_digest,
        ContractDigest(8_367_832_338_293_513_020)
    );
}

/// The public contract covers what it imports, so a change in the harness,
/// the Loom or the Capsule changes the greeting.
#[test]
fn the_public_contract_covers_what_it_imports() {
    assert_eq!(
        claude_harness::signal::DIGEST,
        Handshake::composed(
            ContractDigest(2_412_067_060_150_059_198),
            &[
                nexus::DIGEST,
                harness::DIGEST,
                loom::DIGEST,
                capsule::signal::DIGEST,
            ],
        ),
    );
}

/// The Capsule the Nexus calls is greeted with the digest of the Capsule's
/// own public signal, which is the greeting the Capsule serves from 1.1.1,
/// its signal coming in nothing wrapped: this value is the one its own tests
/// pin.
#[test]
fn the_capsule_is_greeted_with_its_own_public_signal() {
    assert_eq!(
        capsule::signal::Input::greeting().contract_digest,
        ContractDigest(-3_614_506_294_519_479_433)
    );
}

#[test]
fn a_peer_on_another_contract_is_refused_with_the_current_digest() {
    let other = Handshake {
        contract_digest: ContractDigest(1),
    };
    assert_eq!(
        claude_harness::signal::Input::receipt(&other),
        HandshakeReceipt::ContractMismatch(claude_harness::signal::DIGEST)
    );
    assert_eq!(
        claude_harness::signal::Input::receipt(&claude_harness::meta::Input::greeting()),
        HandshakeReceipt::ContractMismatch(claude_harness::signal::DIGEST)
    );
    assert_eq!(
        claude_harness::meta::Input::receipt(&claude_harness::signal::Input::greeting()),
        HandshakeReceipt::ContractMismatch(claude_harness::meta::DIGEST)
    );
}
