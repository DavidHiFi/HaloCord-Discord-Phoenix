use super::{Action, CallWatch, Problem, Roster, Scope, Session};

const ME: u64 = 1;
const ONE: u64 = 2;
const TWO: u64 = 3;
const OUTSIDE: u64 = 4;
const CALL: Scope = Scope {
    owner: ME,
    guild: Some(11),
    channel: 22,
};

fn roster(scope: Scope, candidates: &[u64], current: &[u64]) -> Roster {
    Roster::new(
        scope,
        candidates
            .iter()
            .map(|&id| (id, format!("Member {id}")))
            .collect(),
        &current.iter().copied().collect(),
    )
}

fn session() -> Session {
    let mut session = Session::default();
    session.refresh(Some(roster(CALL, &[ONE, TWO], &[ME, ONE, TWO])));
    session
}

#[test]
fn starts_off_with_no_pins_or_menu_choices() {
    let state = Session::default();
    assert_eq!(state.following, None);
    assert!(state.pinned.is_empty());
    assert!(!state.allows(Action::Follow(ONE)));
    assert!(!state.allows(Action::Pin(ONE)));
}

#[test]
fn picks_one_current_companion_and_turns_following_off() {
    let mut state = session();
    assert!(state.apply(Some(CALL), Action::Follow(ONE)));
    assert_eq!(state.following, Some(ONE));
    assert!(!state.allows(Action::Follow(ONE)));
    assert!(state.allows(Action::Unfollow(ONE)));
    assert!(state.apply(Some(CALL), Action::Follow(TWO)));
    assert_eq!(state.following, Some(TWO));
    assert!(!state.apply(Some(CALL), Action::Unfollow(ONE)));
    assert!(state.apply(Some(CALL), Action::Unfollow(TWO)));
    assert_eq!(state.following, None);
}

#[test]
fn account_visibility_is_independent_of_the_active_header() {
    let shortcuts = Session::default().shortcut_visibility(false);
    assert!(!shortcuts.account);
    assert!(!shortcuts.header);

    let mut state = session();
    let shortcuts = state.shortcut_visibility(true);
    assert!(shortcuts.account);
    assert!(!shortcuts.header);

    assert!(state.apply(Some(CALL), Action::Follow(ONE)));
    let shortcuts = state.shortcut_visibility(false);
    assert!(!shortcuts.account);
    assert!(shortcuts.header);
    let shortcuts = state.shortcut_visibility(true);
    assert!(shortcuts.account);
    assert!(shortcuts.header);

    assert!(state.apply(Some(CALL), Action::Unfollow(ONE)));
    assert!(!state.shortcut_visibility(true).header);
}

#[test]
fn pins_and_departed_companions_do_not_keep_the_header_visible() {
    let mut state = session();
    assert!(state.apply(Some(CALL), Action::Pin(TWO)));
    assert!(!state.shortcut_visibility(true).header);
    assert!(state.apply(Some(CALL), Action::Follow(ONE)));
    state.refresh(Some(roster(CALL, &[TWO], &[ME, TWO])));
    assert!(!state.shortcut_visibility(true).header);
    assert!(state.pinned.contains(&TWO));
}

#[test]
fn disconnect_move_and_account_switch_clear_the_header() {
    for next in [
        None,
        Some(Scope {
            channel: 23,
            ..CALL
        }),
        Some(Scope { owner: 9, ..CALL }),
    ] {
        let mut state = session();
        assert!(state.apply(Some(CALL), Action::Follow(ONE)));
        state.refresh(next.map(|scope| roster(scope, &[ONE], &[ONE])));
        let shortcuts = state.shortcut_visibility(true);
        assert!(shortcuts.account);
        assert!(!shortcuts.header);
    }
}

#[test]
fn pinning_and_unpinning_are_explicit_and_independent() {
    let mut state = session();
    assert!(state.apply(Some(CALL), Action::Pin(ONE)));
    assert_eq!(state.following, None);
    assert!(state.allows(Action::Unpin(ONE)));
    assert!(!state.apply(Some(CALL), Action::Pin(ONE)));
    assert!(state.apply(Some(CALL), Action::Follow(ONE)));
    assert!(state.apply(Some(CALL), Action::Unpin(ONE)));
    assert!(state.pinned.is_empty());
    assert_eq!(state.following, Some(ONE));
}

#[test]
fn roster_intersection_excludes_self_unknown_and_outside_members() {
    let mut state = Session::default();
    state.refresh(Some(roster(
        CALL,
        &[0, ME, ONE, OUTSIDE],
        &[0, ME, ONE, TWO],
    )));
    for person in [0, ME, TWO, OUTSIDE] {
        assert!(!state.apply(Some(CALL), Action::Follow(person)));
        assert!(!state.apply(Some(CALL), Action::Pin(person)));
    }
    assert!(state.apply(Some(CALL), Action::Follow(ONE)));
}

#[test]
fn refresh_drops_a_departed_companion_and_only_their_pin() {
    let mut state = session();
    assert!(state.apply(Some(CALL), Action::Follow(ONE)));
    assert!(state.apply(Some(CALL), Action::Pin(ONE)));
    assert!(state.apply(Some(CALL), Action::Pin(TWO)));
    state.refresh(Some(roster(CALL, &[ONE, TWO], &[ME, TWO])));
    assert_eq!(state.following, None);
    assert_eq!(state.pinned.into_iter().collect::<Vec<_>>(), vec![TWO]);
}

#[test]
fn a_separately_read_roster_must_confirm_a_rendered_choice() {
    let mut state = session();
    assert!(state.allows(Action::Follow(ONE)));
    state.refresh(Some(roster(CALL, &[ONE, TWO], &[TWO])));
    assert!(!state.apply(Some(CALL), Action::Follow(ONE)));
    assert!(!state.apply(Some(CALL), Action::Pin(ONE)));
    assert!(state.apply(Some(CALL), Action::Refresh));
    assert!(state.apply(Some(CALL), Action::Follow(TWO)));
}

#[test]
fn disconnect_clears_all_choices_even_after_returning_to_the_same_room() {
    let mut state = session();
    assert!(state.apply(Some(CALL), Action::Follow(ONE)));
    assert!(state.apply(Some(CALL), Action::Pin(ONE)));
    state.refresh(None);
    assert!(!state.apply(Some(CALL), Action::Follow(ONE)));
    state.refresh(Some(roster(CALL, &[ONE], &[ONE])));
    assert_eq!(state.following, None);
    assert!(state.pinned.is_empty());
}

#[test]
fn room_or_account_changes_reject_the_old_picker_context() {
    for different in [
        Scope {
            channel: 23,
            ..CALL
        },
        Scope { owner: 9, ..CALL },
    ] {
        let mut state = session();
        assert!(state.apply(Some(CALL), Action::Follow(ONE)));
        assert!(state.apply(Some(CALL), Action::Pin(ONE)));
        state.refresh(Some(roster(different, &[ONE, TWO], &[ONE, TWO])));
        assert_eq!(state.following, None);
        assert!(state.pinned.is_empty());
        assert!(!state.apply(Some(CALL), Action::Follow(ONE)));
        assert!(!state.apply(None, Action::Pin(ONE)));
        assert!(state.apply(Some(different), Action::Follow(TWO)));
    }
}

#[test]
fn a_new_session_does_not_inherit_selections_from_another() {
    let mut first = session();
    let other = session();
    assert!(first.apply(Some(CALL), Action::Follow(ONE)));
    assert!(first.apply(Some(CALL), Action::Pin(ONE)));
    assert_eq!(other.following, None);
    assert!(other.pinned.is_empty());
}

#[test]
fn same_call_voice_updates_keep_pending_follow_and_pin_valid() {
    let tag = 1;
    let mut watch = CallWatch::new(tag, ME);
    let mut state = session();
    for action in [Action::Follow(ONE), Action::Pin(TWO)] {
        let expected = state.scope();
        assert!(!watch.observe(expected));
        // Mute and deafen changes have the same guild and channel in the gateway.
        assert!(!watch.voice_changed(tag, ME, CALL.guild, Some(CALL.channel)));
        assert!(watch.matches(tag, ME));
        state.refresh(Some(roster(CALL, &[ONE, TWO], &[ME, ONE, TWO])));
        assert!(state.apply(expected, action));
    }
    assert_eq!(state.following, Some(ONE));
    assert!(state.pinned.contains(&TWO));
}

#[test]
fn first_same_call_update_can_arrive_before_voice_state_read() {
    let tag = 1;
    let mut watch = CallWatch::new(tag, ME);
    assert!(!watch.voice_changed(tag, ME, CALL.guild, Some(CALL.channel)));
    assert!(!watch.observe(Some(CALL)));
    assert!(watch.voice_changed(tag, ME, CALL.guild, Some(CALL.channel + 1)));
}

#[test]
fn a_leave_invalidates_even_during_the_first_voice_state_read() {
    let tag = 1;
    let mut watch = CallWatch::new(tag, ME);
    assert!(watch.voice_changed(tag, ME, CALL.guild, None));
}

#[test]
fn old_work_and_gateway_callbacks_do_not_match_a_same_account_rejoin() {
    let old_tag = 1;
    let new_tag = 2;
    let mut prior = CallWatch::new(old_tag, ME);
    assert!(!prior.observe(Some(CALL)));
    assert!(prior.voice_changed(old_tag, ME, CALL.guild, None));

    let mut rejoined = CallWatch::new(new_tag, ME);
    assert!(!rejoined.observe(Some(CALL)));
    assert!(!rejoined.matches(old_tag, ME));
    assert!(!rejoined.voice_changed(old_tag, ME, CALL.guild, None));
    assert!(!rejoined.voice_changed(new_tag, OUTSIDE, CALL.guild, None));
    assert!(!rejoined.voice_changed(new_tag, ME, CALL.guild, Some(CALL.channel)));
    assert!(rejoined.voice_changed(new_tag, ME, CALL.guild, None));
}

#[test]
fn call_snapshot_rejects_a_move_even_without_a_gateway_update() {
    let mut watch = CallWatch::new(1, ME);
    assert!(!watch.observe(Some(CALL)));
    assert!(watch.observe(Some(Scope {
        channel: CALL.channel + 1,
        ..CALL
    })));
}

#[test]
fn temporary_read_errors_keep_the_call_until_a_change_is_confirmed() {
    assert!(!Problem::Read.clears_call());
    assert!(Problem::Changed.clears_call());
    assert!(Problem::Disconnected.clears_call());
}
