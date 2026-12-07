//! References to things in the game (a player, a ship) that a session keeps and a shared variable holds: what a handle is
//! when it is saved, how it comes back, and what a game that does not ask for them gets (`scripting-functions-review.md`,
//! "Answers so far").

use script_host::{Kept, KeptSession, KeptValue, ScriptLimits, ScriptSession, Unkept};

use super::{Fixture, PLAYER_BASE};

/// The class of a player in the stand-in game; positions (`4`) are not references.
const PLAYER_CLASS: u128 = 3;

fn session(limits: ScriptLimits) -> ScriptSession {
    ScriptSession::new(limits)
        .giving_data_to(&["_put"])
        .keeping_references_to(&[PLAYER_CLASS])
}

fn fixture() -> Fixture {
    let mut fixture = Fixture::new();
    fixture.session = session(ScriptLimits::default());
    fixture
}

/// What a game does between a sign-off and a sign-on.
fn signed_on_again(before: &Fixture) -> Fixture {
    let kept = KeptSession::decode(&before.session.kept().encode()).expect("a record reads back");
    assert_eq!(&kept, before.session.kept());
    let mut fixture = Fixture::new();
    fixture.session = session(before.session.limits().clone()).with_kept(kept);
    fixture
}

fn kept<'session>(fixture: &'session Fixture, name: &str) -> Option<&'session Kept> {
    fixture
        .session
        .kept()
        .entries()
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| &entry.kept)
}

fn names(fixture: &Fixture) -> Vec<&str> {
    let mut names: Vec<&str> = fixture
        .session
        .kept()
        .entries()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn a_handle_is_kept_as_what_names_the_thing_and_nothing_that_can_change() {
    let mut before = fixture();
    before.value("friend = server.players.get_by_nickname('Blake')");
    let Some(Kept::Value(KeptValue::Reference(reference))) = kept(&before, "friend") else {
        panic!("friend is {:?}", kept(&before, "friend"));
    };
    assert_eq!(
        (
            reference.class_name.as_str(),
            reference.class_id,
            reference.id
        ),
        ("Player", PLAYER_CLASS, PLAYER_BASE + 2)
    );
    assert_eq!(
        reference.carries,
        [("key".to_owned(), KeptValue::Text("key2".to_owned()))]
    );
}

#[test]
fn a_reference_comes_back_as_the_same_thing_and_asks_the_game_what_it_is_now() {
    let mut before = fixture();
    before.value("friend = server.players.get_by_nickname('Blake')");
    before.value("myself = me");
    let mut after = signed_on_again(&before);
    after.world.asked.clear();
    let first = after.run("(friend.nickname, friend.key, myself.nickname)");
    assert_eq!(first.not_restored, []);
    assert_eq!(first.result.unwrap().repr, "('Blake', 'key2', 'Alex')");
    // (what it is now is the game's to say: the nickname was asked, the key it carries was not)
    assert_eq!(
        after
            .world
            .asked
            .iter()
            .filter(|question| question.as_str() == "attribute nickname")
            .count(),
        2
    );
    assert_eq!(
        after.value(
            "(friend == server.players.get_by_nickname('Blake'), friend == myself, myself == me)"
        ),
        "(True, False, True)"
    );
    assert_eq!(after.value("type(friend).__name__"), "'Player'");
}

#[test]
fn what_holds_references_is_kept_with_them() {
    let mut before = fixture();
    before.value("everyone = server.players.all()");
    before.value("pair = (me, [server.players.get_by_nickname('Blake')])");
    before.value("labelled = {'first': me, 'second': None}");
    let mut after = signed_on_again(&before);
    assert_eq!(
        after.value("[p.nickname for p in everyone]"),
        "['Alex', 'Blake']"
    );
    assert_eq!(
        after.value("(pair[0].nickname, pair[1][0].nickname, labelled['first'].nickname, labelled['second'])"),
        "('Alex', 'Blake', 'Alex', None)"
    );
}

#[test]
fn what_the_game_answered_for_is_still_no_part_of_the_record() {
    let mut before = fixture();
    before.value("me.nickname");
    before.value("server.players");
    before.value("x = 1");
    assert_eq!(names(&before), ["x"]);
    // (`me` is a name the game answers: it is asked again, not saved)
    let mut after = signed_on_again(&before);
    assert_eq!(after.value("me.nickname"), "'Alex'");
}

#[test]
fn what_is_no_reference_of_a_kind_the_game_asked_for_is_still_not_kept() {
    let mut before = fixture();
    before.value("spot = me.position");
    before.value("class Mine:\n    pass");
    before.value("mine = Mine()");
    before.value("boxed = [me.position]");
    assert_eq!(
        kept(&before, "spot"),
        Some(&Kept::NotKept(Unkept::Kind("Position".to_owned())))
    );
    assert_eq!(
        kept(&before, "mine"),
        Some(&Kept::NotKept(Unkept::Kind("Mine".to_owned())))
    );
    assert_eq!(
        kept(&before, "boxed"),
        Some(&Kept::NotKept(Unkept::Kind("list".to_owned())))
    );
}

#[test]
fn a_game_that_asks_for_no_references_keeps_none() {
    let mut before = Fixture::new();
    before.value("friend = me");
    assert_eq!(
        kept(&before, "friend"),
        Some(&Kept::NotKept(Unkept::Kind("Player".to_owned())))
    );
}

#[test]
fn a_reference_is_given_to_a_function_that_takes_data_and_comes_back_a_handle() {
    let mut fixture = fixture();
    fixture.value("_put([me, {'who': server.players.get_by_nickname('Blake')}])");
    let Some(KeptValue::List(items)) = fixture.world.stored.clone() else {
        panic!("stored {:?}", fixture.world.stored);
    };
    assert!(matches!(items[0], KeptValue::Reference(_)), "{items:?}");
    assert_eq!(
        fixture.value("(_take()[0].nickname, _take()[1]['who'].nickname)"),
        "('Alex', 'Blake')"
    );
}

#[test]
fn what_is_no_reference_is_still_refused_by_such_a_function() {
    let mut fixture = fixture();
    assert_eq!(
        fixture.failure("_put(me.position)").1,
        "TypeError: a value of type 'Position' cannot be given to the game"
    );
}

#[test]
fn a_reference_counts_for_its_class_and_what_it_carries_in_a_limit() {
    let mut fixture = fixture();
    fixture.value("_put(me)");
    let Some(stored) = fixture.world.stored.clone() else {
        panic!("nothing was stored");
    };
    // 16 for the handle, its class name, and for what it carries a name and a value: `key` and `key1`
    assert_eq!(
        stored.room(),
        16 + "Player".len() + ("key".len() + 16 + "key1".len())
    );
}

#[test]
fn a_record_with_references_is_written_and_read_and_its_damage_is_refused() {
    let mut before = fixture();
    before.value("friend = server.players.get_by_nickname('Blake')");
    before.value("group = [me, (friend, None)]");
    let bytes = before.session.kept().encode();
    assert_eq!(
        KeptSession::decode(&bytes).as_ref(),
        Ok(before.session.kept())
    );
    // cut anywhere, or made longer, it is refused and never read as something else
    for cut in 0..bytes.len() {
        assert!(KeptSession::decode(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(KeptSession::decode(&longer).is_err());
}

#[test]
fn references_nested_beyond_what_a_record_allows_are_refused_not_followed() {
    // a reference that carries a reference that carries ... : a record never holds one deeper than 40
    let mut value = KeptValue::None;
    for _ in 0..50 {
        value = KeptValue::List(vec![value]);
    }
    let mut writer = binary_codec::ByteWriter::new();
    KeptValue::Reference(Box::new(script_host::KeptReference {
        class_name: "Player".to_owned(),
        class_id: PLAYER_CLASS,
        id: PLAYER_BASE + 1,
        carries: vec![("deep".to_owned(), value)],
    }))
    .write(&mut writer);
    let bytes = writer.into_bytes();
    assert!(KeptValue::read(&mut binary_codec::ByteReader::new(&bytes)).is_err());
}

#[test]
fn a_session_may_hold_a_great_many_references_and_they_are_all_kept() {
    let mut fixture = fixture();
    fixture.value("everyone = [me for _ in range(500)]");
    let Some(Kept::Value(KeptValue::List(items))) = kept(&fixture, "everyone") else {
        panic!("everyone is {:?}", kept(&fixture, "everyone"));
    };
    assert_eq!(items.len(), 500);
    assert!(
        items
            .iter()
            .all(|item| matches!(item, KeptValue::Reference(_)))
    );
}
