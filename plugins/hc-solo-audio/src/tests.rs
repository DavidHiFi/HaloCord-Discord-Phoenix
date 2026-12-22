use std::{
    future::Future,
    task::{Context, Poll, Waker},
};

use super::*;

enum Race {
    Call(Call),
    SwitchAndReturn,
    Manual(u64, u32),
}

#[derive(Default)]
struct Audio {
    volumes: BTreeMap<u64, u32>,
    disk: Journal,
    written_with: Vec<Option<Change>>,
    writes: Vec<(u64, u32)>,
    bad_read: Option<u64>,
    bad_write: Option<(u64, u32)>,
    bad_save: bool,
    error_after_set: bool,
    race_at_read: Option<(u32, Race)>,
    race_after_set: Option<Race>,
    read_count: u32,
    wrong_account: bool,
    epoch: u64,
    expected_epoch: u64,
    disconnected: bool,
    live_call: Option<Call>,
}

impl Audio {
    fn check(&self) -> Result<(), Problem> {
        (!self.wrong_account && self.epoch == self.expected_epoch)
            .then_some(())
            .ok_or(Problem::AccountChanged)
    }

    fn interleave(&mut self, race: Race) {
        match race {
            Race::Call(call) => self.live_call = Some(call),
            Race::SwitchAndReturn => self.epoch += 2,
            Race::Manual(user, volume) => {
                self.volumes.insert(user, volume);
            }
        }
    }
}

impl LocalVolume for Audio {
    async fn read(&mut self, user: u64) -> Result<u32, Problem> {
        self.check()?;
        self.read_count += 1;
        if self.bad_read == Some(user) {
            return Err(Problem::Voice);
        }
        if self
            .race_at_read
            .as_ref()
            .is_some_and(|(read, _)| *read == self.read_count)
            && let Some((_, race)) = self.race_at_read.take()
        {
            self.interleave(race);
        }
        self.check()?;
        self.volumes.get(&user).copied().ok_or(Problem::Voice)
    }

    async fn validate(&self, guard: &Guard, peer: Option<u64>) -> Result<(), Problem> {
        self.check()?;
        let fallback = Call::new(guard.key, 1, self.volumes.keys().copied());
        (!self.disconnected && guard.accepts(self.live_call.as_ref().unwrap_or(&fallback), peer))
            .then_some(())
            .ok_or(Problem::StaleTarget)
    }

    async fn set(&mut self, user: u64, volume: u32) -> Result<(), Problem> {
        self.check()?;
        if self.bad_write == Some((user, volume)) {
            return Err(Problem::Voice);
        }
        self.written_with.push(self.disk.get(&user).copied());
        self.writes.push((user, volume));
        self.volumes.insert(user, volume);
        if let Some(race) = self.race_after_set.take() {
            self.interleave(race);
        }
        self.check()?;
        if std::mem::take(&mut self.error_after_set) {
            return Err(Problem::Voice);
        }
        Ok(())
    }

    fn save(&mut self, journal: &Journal) -> Result<(), Problem> {
        if self.bad_save {
            return Err(Problem::Storage);
        }
        self.disk.clone_from(journal);
        Ok(())
    }
}

fn run<T>(future: impl Future<Output = T>) -> T {
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("the offline audio fixture never waits"),
    }
}

fn audio() -> Audio {
    Audio {
        volumes: [(1, 65), (2, 83), (3, 131), (4, 56)].into(),
        ..Audio::default()
    }
}

fn call(peers: &[u64]) -> Call {
    Call::new(
        CallKey {
            channel: 10,
            epoch: 0,
        },
        1,
        peers.iter().copied(),
    )
}

fn policy() -> Policy<'static> {
    static FRIENDS: BTreeSet<u64> = BTreeSet::new();
    Policy {
        groups: &[],
        friends: &FRIENDS,
        background: 0,
        toggle: true,
    }
}

#[test]
fn explicit_selection_excludes_self_and_restores_only_successful_changes() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    let call = call(&[0, 1, 2, 2, 3, 4]);
    io.volumes.insert(4, 0);
    run(mixer.refresh(&mut io, Some(&call), &policy())).unwrap();
    assert!(io.writes.is_empty());
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    assert_eq!(io.writes, [(3, 0)]);
    assert_eq!(
        io.disk,
        [(
            3,
            Change {
                before: 131,
                applied: 0,
                previous: None,
            }
        )]
        .into()
    );
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    assert_eq!(mixer.target(), None);
    assert_eq!(io.writes, [(3, 0), (3, 131)]);
    assert!(io.disk.is_empty());
}

#[test]
fn stale_target_and_empty_group_cannot_quiet_the_call() {
    let mut io = audio();
    let mut mixer = Mixer::default();
    for target in [Target::Person(1), Target::Person(9), Target::Group(8)] {
        assert_eq!(
            run(mixer.select(&mut io, target, &call(&[1, 2, 3]), &policy())),
            Err(Problem::StaleTarget),
        );
    }
    assert!(io.writes.is_empty());
}

#[test]
fn target_switch_restores_the_old_target_mix_first() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    let call = call(&[1, 2, 3]);
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    run(mixer.select(&mut io, Target::Person(3), &call, &policy())).unwrap();
    assert_eq!(io.writes, [(3, 0), (3, 131), (2, 0)]);
    assert_eq!(mixer.target(), Some(Target::Person(3)));
}

#[test]
fn quick_picks_only_offer_people_and_groups_in_the_current_call() {
    let here = Group {
        id: 7,
        name: "Band".into(),
        members: [2, 9].into(),
        volume: 95,
    };
    let away = Group {
        id: 8,
        name: "Away".into(),
        members: [1, 9].into(),
        volume: 100,
    };
    let groups = [here, away];
    let current = call(&[0, 1, 2, 3]);
    assert!(groups[0].in_call(&current));
    assert!(!groups[1].in_call(&current));
    assert!(current.has_target(Target::Person(2), &groups));
    assert!(current.has_target(Target::Group(7), &groups));
    for target in [
        Target::Person(1),
        Target::Person(9),
        Target::Group(8),
        Target::Group(9),
    ] {
        assert!(!current.has_target(target, &groups));
    }
}

#[test]
fn switching_from_group_to_person_then_stopping_restores_the_original_mix() {
    let group = Group {
        id: 7,
        name: "Band".into(),
        members: [2, 3].into(),
        volume: 95,
    };
    let policy = Policy {
        groups: &[group],
        ..policy()
    };
    let current = call(&[2, 3, 4]);
    let mut mixer = Mixer::default();
    let mut io = audio();

    run(mixer.select(&mut io, Target::Group(7), &current, &policy)).unwrap();
    assert_eq!(io.writes, [(3, 95), (4, 0)]);
    io.writes.clear();

    run(mixer.select(&mut io, Target::Person(4), &current, &policy)).unwrap();
    assert_eq!(io.writes, [(3, 131), (4, 56), (2, 0), (3, 0)]);
    io.volumes.insert(3, 44);
    io.disconnected = true;
    run(mixer.stop(&mut io)).unwrap();
    assert_eq!(io.volumes, [(1, 65), (2, 83), (3, 44), (4, 56)].into());
    assert_eq!(mixer.target(), None);
    assert!(!mixer.pending());
    assert!(io.disk.is_empty());
}

#[test]
fn joiners_are_lowered_departed_peers_are_restored_and_target_departure_stops() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())).unwrap();
    run(mixer.refresh(&mut io, Some(&call(&[2, 4])), &policy())).unwrap();
    assert_eq!(io.writes, [(3, 0), (3, 131), (4, 0)]);
    run(mixer.refresh(&mut io, Some(&call(&[4])), &policy())).unwrap();
    assert_eq!(io.writes.last(), Some(&(4, 56)));
    assert_eq!(mixer.target(), None);
}

#[test]
fn disconnect_and_channel_move_restore_without_new_solo() {
    for next in [
        None,
        Some(Call::new(
            CallKey {
                channel: 11,
                epoch: 1,
            },
            1,
            [2, 3],
        )),
    ] {
        let mut mixer = Mixer::default();
        let mut io = audio();
        run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())).unwrap();
        run(mixer.refresh(&mut io, next.as_ref(), &policy())).unwrap();
        assert_eq!(io.writes, [(3, 0), (3, 131)]);
        assert_eq!(mixer.target(), None);
    }
}

#[test]
fn manual_updates_survive_reconciliation_and_stop() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    io.volumes.insert(4, 0);
    let call = call(&[2, 3, 4]);
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    io.volumes.insert(3, 44);
    io.volumes.insert(4, 29);
    run(mixer.refresh(&mut io, Some(&call), &policy())).unwrap();
    run(mixer.refresh(&mut io, Some(&call), &policy())).unwrap();
    run(mixer.stop(&mut io)).unwrap();
    assert_eq!(io.writes, [(3, 0)]);
    assert_eq!(io.volumes[&3], 44);
    assert_eq!(io.volumes[&4], 29);
    assert!(io.disk.is_empty());
}

#[test]
fn friends_group_cap_and_background_never_raise_any_volume() {
    let group = Group {
        id: 1,
        name: "Band".into(),
        members: [2, 3].into(),
        volume: 95,
    };
    let policy = Policy {
        groups: &[group],
        friends: &[4].into(),
        background: 30,
        ..policy()
    };
    let mut mixer = Mixer::default();
    let mut io = audio();
    io.volumes.insert(5, 10);
    io.volumes.insert(6, 200);
    run(mixer.select(&mut io, Target::Group(1), &call(&[2, 3, 4, 5, 6]), &policy)).unwrap();
    assert_eq!(io.writes, [(3, 95)]);
    run(mixer.stop(&mut io)).unwrap();
    assert_eq!(io.writes, [(3, 95), (3, 131)]);
}

#[test]
fn changing_background_reuses_original_level_and_toggle_can_be_disabled() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    let call = call(&[2, 3]);
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    let changed = Policy {
        background: 35,
        toggle: false,
        ..policy()
    };
    run(mixer.refresh(&mut io, Some(&call), &changed)).unwrap();
    run(mixer.select(&mut io, Target::Person(2), &call, &changed)).unwrap();
    assert_eq!(mixer.target(), Some(Target::Person(2)));
    run(mixer.stop(&mut io)).unwrap();
    assert_eq!(io.writes, [(3, 0), (3, 35), (3, 131)]);
}

#[test]
fn partial_failure_rolls_back_successful_writes_only() {
    for (bad_read, bad_write) in [(Some(4), None), (None, Some((4, 0)))] {
        let mut mixer = Mixer::default();
        let mut io = audio();
        io.bad_read = bad_read;
        io.bad_write = bad_write;
        assert_eq!(
            run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3, 4]), &policy())),
            Err(Problem::Voice),
        );
        assert_eq!(io.writes, [(3, 0), (3, 131)]);
        assert_eq!(mixer.target(), None);
        assert!(io.disk.is_empty());
    }
}

#[test]
fn failed_restore_does_not_lose_the_record_or_start_a_new_target() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    let call = call(&[2, 3, 4]);
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    io.bad_write = Some((3, 131));
    assert_eq!(run(mixer.stop(&mut io)), Err(Problem::Voice));
    assert!(mixer.pending());
    assert_eq!(
        io.disk,
        [(
            3,
            Change {
                before: 131,
                applied: 0,
                previous: None,
            }
        )]
        .into()
    );
    assert_eq!(io.volumes[&4], 56);
    assert_eq!(
        run(mixer.select(&mut io, Target::Person(4), &call, &policy())),
        Err(Problem::RestorePending),
    );
    io.bad_write = None;
    run(mixer.stop(&mut io)).unwrap();
    assert!(!mixer.pending());
    assert_eq!(io.volumes[&3], 131);
}

#[test]
fn a_journal_error_blocks_the_first_write_and_retries_saving() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    io.bad_save = true;
    assert_eq!(
        run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())),
        Err(Problem::Storage),
    );
    assert!(io.writes.is_empty());
    assert_eq!(io.volumes[&3], 131);
    assert!(mixer.pending());
    io.bad_save = false;
    run(mixer.stop(&mut io)).unwrap();
    assert!(!mixer.pending());
}

#[test]
fn restart_recovers_matching_confirmed_values_without_resuming_solo() {
    let mut previous = Mixer::default();
    let mut io = audio();
    run(previous.select(&mut io, Target::Person(2), &call(&[2, 3, 4]), &policy())).unwrap();
    let mut restarted = Mixer::recover(io.disk.clone());
    io.writes.clear();
    io.volumes.insert(4, 22);
    run(restarted.refresh(&mut io, None, &policy())).unwrap();
    assert_eq!(io.writes, [(3, 131)]);
    assert_eq!(io.volumes[&4], 22);
    assert_eq!(restarted.target(), None);
    assert!(io.disk.is_empty());
}

#[test]
fn explicit_stop_restores_a_recovered_mix_after_the_call_ends() {
    let mut previous = Mixer::default();
    let mut io = audio();
    run(previous.select(&mut io, Target::Person(2), &call(&[2, 3, 4]), &policy())).unwrap();
    let mut restarted = Mixer::recover(io.disk.clone());
    io.disconnected = true;
    io.writes.clear();
    io.volumes.insert(4, 22);

    run(restarted.stop(&mut io)).unwrap();
    run(restarted.stop(&mut io)).unwrap();

    assert_eq!(io.writes, [(3, 131)]);
    assert_eq!(io.volumes[&4], 22);
    assert_eq!(restarted.target(), None);
    assert!(!restarted.pending());
    assert!(io.disk.is_empty());
}

#[test]
fn a_manual_write_after_the_first_read_prevents_solo_from_overwriting_it() {
    let mut io = audio();
    let mut mixer = Mixer::default();
    io.race_at_read = Some((2, Race::Manual(3, 46)));
    let call = call(&[2, 3]);
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    run(mixer.refresh(&mut io, Some(&call), &policy())).unwrap();
    run(mixer.stop(&mut io)).unwrap();
    assert_eq!(io.volumes[&3], 46);
    assert!(io.writes.is_empty());
    assert!(io.disk.is_empty());
}

#[test]
fn account_deactivation_retries_only_when_its_audio_becomes_available() {
    let mut io = audio();
    let mut mixer = Mixer::default();
    let call = call(&[2, 3]);
    run(mixer.select(&mut io, Target::Person(2), &call, &policy())).unwrap();
    mixer.deactivate();
    io.wrong_account = true;
    assert_eq!(
        run(mixer.refresh(&mut io, None, &policy())),
        Err(Problem::AccountChanged)
    );
    assert_eq!(io.writes, [(3, 0)]);
    assert!(mixer.pending());
    io.wrong_account = false;
    run(mixer.refresh(&mut io, None, &policy())).unwrap();
    assert_eq!(io.writes, [(3, 0), (3, 131)]);
    assert!(!mixer.pending());
    assert_eq!(mixer.target(), None);
}

#[test]
fn final_read_cannot_authorise_a_write_after_a_move_or_departure() {
    let start = call(&[2, 3]);
    let moved = Call::new(
        CallKey {
            channel: 11,
            epoch: 1,
        },
        1,
        [2, 3],
    );
    let returned = Call::new(
        CallKey {
            channel: 10,
            epoch: 2,
        },
        1,
        [2, 3],
    );
    for live in [moved, returned, call(&[2]), call(&[3])] {
        let mut mixer = Mixer::default();
        let mut io = audio();
        io.race_at_read = Some((2, Race::Call(live)));
        assert_eq!(
            run(mixer.select(&mut io, Target::Person(2), &start, &policy())),
            Err(Problem::StaleTarget),
        );
        assert!(io.writes.is_empty());
        assert!(io.disk.is_empty());
        assert_eq!(mixer.target(), None);
    }
}

#[test]
fn a_move_or_departure_during_the_set_restores_a_completed_write() {
    let moved = Call::new(
        CallKey {
            channel: 11,
            epoch: 1,
        },
        1,
        [2, 3],
    );
    for live in [moved, call(&[2]), call(&[3])] {
        let mut mixer = Mixer::default();
        let mut io = audio();
        io.race_after_set = Some(Race::Call(live));
        assert_eq!(
            run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())),
            Err(Problem::StaleTarget),
        );
        assert_eq!(io.writes, [(3, 0), (3, 131)]);
        assert!(io.disk.is_empty());
        assert!(!mixer.pending());
    }
}

#[test]
fn account_round_trip_during_final_read_invalidates_the_old_operation() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    io.race_at_read = Some((2, Race::SwitchAndReturn));
    assert_eq!(
        run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())),
        Err(Problem::AccountChanged),
    );
    assert!(io.writes.is_empty());
    assert!(io.disk.is_empty());
    let old = Account { owner: 1, epoch: 0 };
    assert!(old.matches(Some(1), 0));
    assert!(!old.matches(Some(1), io.epoch));
}

#[test]
fn account_round_trip_during_the_set_recovers_without_resuming_the_solo() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    io.race_after_set = Some(Race::SwitchAndReturn);
    assert_eq!(
        run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())),
        Err(Problem::AccountChanged),
    );
    assert_eq!(io.writes, [(3, 0)]);
    assert!(mixer.pending());
    assert_eq!(
        io.disk.get(&3),
        Some(&Change {
            before: 131,
            applied: 0,
            previous: None,
        })
    );
    // A newly captured account can recover the saved mix.
    io.expected_epoch = io.epoch;
    run(mixer.refresh(&mut io, None, &policy())).unwrap();
    assert_eq!(io.writes, [(3, 0), (3, 131)]);
    assert_eq!(mixer.target(), None);
    assert!(io.disk.is_empty());
}

#[test]
fn staged_recovery_resolves_both_sides_of_an_interrupted_retune() {
    let start = call(&[2, 3]);
    let mut mixer = Mixer::default();
    let mut io = audio();
    run(mixer.select(&mut io, Target::Person(2), &start, &policy())).unwrap();
    assert_eq!(
        io.written_with[0],
        Some(Change {
            before: 131,
            applied: 0,
            previous: None,
        })
    );
    let retuned = Policy {
        background: 35,
        ..policy()
    };
    run(mixer.refresh(&mut io, Some(&start), &retuned)).unwrap();
    let interrupted = io.written_with[1].unwrap();
    assert_eq!(
        interrupted,
        Change {
            before: 131,
            applied: 35,
            previous: Some(0),
        }
    );
    for (actual, restored, affected) in [
        (0, 131, true),
        (35, 131, true),
        (131, 131, false),
        (42, 42, false),
    ] {
        let mut io = audio();
        io.volumes.insert(3, actual);
        io.disk.insert(3, interrupted);
        let mut restarted = Mixer::recover(io.disk.clone());
        run(restarted.stop(&mut io)).unwrap();
        assert_eq!(io.volumes[&3], restored);
        assert_eq!(!io.writes.is_empty(), affected);
        assert!(io.disk.is_empty());
    }
}

#[test]
fn failed_set_acknowledgement_reconciles_the_volume_that_was_written() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    io.error_after_set = true;
    assert_eq!(
        run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())),
        Err(Problem::Voice),
    );
    assert_eq!(io.writes, [(3, 0), (3, 131)]);
    assert!(io.disk.is_empty());
}

#[test]
fn ambiguous_set_result_keeps_a_manual_level() {
    let mut mixer = Mixer::default();
    let mut io = audio();
    io.race_after_set = Some(Race::Manual(3, 46));
    io.error_after_set = true;
    assert_eq!(
        run(mixer.select(&mut io, Target::Person(2), &call(&[2, 3]), &policy())),
        Err(Problem::Voice),
    );
    assert_eq!(io.writes, [(3, 0)]);
    assert_eq!(io.volumes[&3], 46);
    assert!(io.disk.is_empty());
}

#[test]
fn call_tracking_ignores_mute_updates_and_detects_departure_and_return() {
    let mut tracker = CallTracker::default();
    tracker.observe(Some(10));
    let first = tracker.key().unwrap();
    let epoch = tracker.epoch();
    tracker.seed_roster(&[2, 3].into());
    let revision = tracker.revision();
    tracker.observe(Some(10));
    tracker.observe_peer(2, Some(10));
    assert_eq!(tracker.epoch(), epoch);
    assert_eq!(tracker.revision(), revision);
    tracker.observe_peer(3, None);
    tracker.observe_peer(3, Some(10));
    assert_ne!(tracker.revision(), revision);
    tracker.observe(None);
    tracker.observe(Some(10));
    assert_ne!(tracker.key(), Some(first));
}

#[test]
fn target_switch_cannot_start_a_new_mix_after_moving_during_restore() {
    let current = call(&[2, 3]);
    let mut mixer = Mixer::default();
    let mut io = audio();
    run(mixer.select(&mut io, Target::Person(2), &current, &policy())).unwrap();
    let moved = Call::new(
        CallKey {
            channel: 11,
            epoch: 1,
        },
        1,
        [2, 3],
    );
    io.race_after_set = Some(Race::Call(moved));
    assert_eq!(
        run(mixer.select(&mut io, Target::Person(3), &current, &policy())),
        Err(Problem::StaleTarget),
    );
    assert_eq!(io.writes, [(3, 0), (3, 131)]);
    assert_eq!(mixer.target(), None);
    assert!(io.disk.is_empty());
}

#[test]
fn a_retune_rejected_at_the_boundary_preserves_manual_changes_and_previous_ownership() {
    let current = call(&[2, 3]);
    let retuned = Policy {
        background: 35,
        ..policy()
    };
    for (race, restored, result) in [
        (Race::Manual(3, 35), 35, Ok(())),
        (Race::Call(call(&[2])), 131, Err(Problem::StaleTarget)),
    ] {
        let mut mixer = Mixer::default();
        let mut io = audio();
        run(mixer.select(&mut io, Target::Person(2), &current, &policy())).unwrap();
        io.race_at_read = Some((io.read_count + 2, race));
        assert_eq!(
            run(mixer.refresh(&mut io, Some(&current), &retuned)),
            result
        );
        run(mixer.stop(&mut io)).unwrap();
        assert_eq!(io.volumes[&3], restored);
        assert!(!io.writes.contains(&(3, 35)));
        assert!(io.disk.is_empty());
    }
}
