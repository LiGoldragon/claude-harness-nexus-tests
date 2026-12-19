//! The minting of a session's id, through the public surface of
//! `claude-harness-contract` under `claude`: the emission the translator
//! carries out for a Start.

use claude_harness::emission::{Mint, Minting_Data};
use harness::SessionId;
use translator_contract::Emittable;

#[test]
fn a_minted_id_is_a_version_four_uuid_and_each_is_new() {
    let Ok(Minting_Data::Minted(first)) = Mint {}.emit() else {
        panic!("minted");
    };
    let Ok(Minting_Data::Minted(second)) = Mint {}.emit() else {
        panic!("minted");
    };
    assert_ne!(first, second);
    for SessionId(id) in [first, second] {
        let groups: Vec<&str> = id.split('-').collect();
        assert_eq!(
            groups.iter().map(|group| group.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12]
        );
        assert!(id
            .chars()
            .all(|character| character == '-' || character.is_ascii_hexdigit()));
        assert!(id.chars().all(|character| !character.is_ascii_uppercase()));
        assert_eq!(groups[2].chars().next(), Some('4'));
        assert!(matches!(
            groups[3].chars().next(),
            Some('8' | '9' | 'a' | 'b')
        ));
    }
}
