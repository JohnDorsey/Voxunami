use protocol::PlayerKey;

use super::*;

fn player(byte: u8) -> Asker {
    Asker {
        owner: Owner::Player(PlayerKey::new([byte; 32])),
        groups: BTreeSet::new(),
        unrestricted: false,
    }
}

/// A deleted variable's loans are taken away at once, so a loan of one that had the name before can only be there if that
/// failed; it is worth nothing then.
#[test]
fn a_loan_is_of_the_variable_that_has_its_serial_and_no_other_of_the_name() {
    let mut store = SharedVariables::default();
    let (owner, caller) = (player(1), player(2));
    let first = store
        .create(&owner, "score", KeptValue::Integer(1))
        .unwrap();
    store.delete(&owner, "score", first).unwrap();
    let second = store
        .create(&owner, "score", KeptValue::Integer(2))
        .unwrap();
    let loans = |serial| {
        BTreeSet::from([Loan {
            variable: "score".to_owned(),
            serial,
            verb: Verb::Read,
        }])
    };
    for (lent_serial, as_the_owner) in [(first, false), (second, true)] {
        let loans = loans(lent_serial);
        let lent = Lent {
            lender: owner.clone(),
            loans: &loans,
        };
        let as_whom = doing_as(
            &store,
            &caller,
            Some(&lent),
            ("score", second, Verb::Read),
            false,
            0,
        )
        .unwrap();
        assert_eq!(as_whom.owner == owner.owner, as_the_owner, "{lent_serial}");
    }
}
