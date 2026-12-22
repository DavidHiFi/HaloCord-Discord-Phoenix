use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Person(u64),
    Group(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Change {
    pub before: u32,
    pub applied: u32,
    pub previous: Option<u32>,
}

impl Change {
    pub fn owns(self, current: u32) -> bool {
        current == self.applied || self.previous == Some(current)
    }
}

pub(crate) type Journal = BTreeMap<u64, Change>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Account {
    pub owner: u64,
    pub epoch: u64,
}

impl Account {
    pub fn matches(self, owner: Option<u64>, epoch: u64) -> bool {
        Some(self.owner) == owner && self.epoch == epoch
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CallKey {
    pub channel: u64,
    pub epoch: u64,
}

#[derive(Default)]
pub(crate) struct CallTracker {
    channel: Option<u64>,
    epoch: u64,
    roster: BTreeSet<u64>,
    revision: u64,
}

impl CallTracker {
    pub fn clear(&mut self) {
        self.observe(None);
    }

    pub fn observe(&mut self, channel: Option<u64>) {
        if self.channel != channel {
            self.channel = channel;
            self.epoch = self.epoch.wrapping_add(1);
            self.roster.clear();
        }
    }

    pub fn key(&self) -> Option<CallKey> {
        Some(CallKey {
            channel: self.channel?,
            epoch: self.epoch,
        })
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn observe_peer(&mut self, peer: u64, channel: Option<u64>) {
        let changed = if channel.is_some() && channel == self.channel {
            self.roster.insert(peer)
        } else {
            self.roster.remove(&peer)
        };
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn seed_roster(&mut self, peers: &BTreeSet<u64>) {
        self.roster.clone_from(peers);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Call {
    pub key: CallKey,
    pub peers: BTreeSet<u64>,
}

impl Call {
    #[must_use]
    pub fn new(key: CallKey, me: u64, peers: impl IntoIterator<Item = u64>) -> Self {
        Self {
            key,
            peers: peers
                .into_iter()
                .filter(|&user| user != 0 && user != me)
                .collect(),
        }
    }

    #[must_use]
    pub fn has_target(&self, target: Target, groups: &[Group]) -> bool {
        match target {
            Target::Person(user) => self.peers.contains(&user),
            Target::Group(id) => groups
                .iter()
                .find(|group| group.id == id)
                .is_some_and(|group| group.in_call(self)),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Group {
    pub id: u64,
    pub name: String,
    pub members: BTreeSet<u64>,
    pub volume: u32,
}

impl Group {
    #[must_use]
    pub fn in_call(&self, call: &Call) -> bool {
        !call.peers.is_disjoint(&self.members)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Problem {
    StaleTarget,
    Voice,
    Storage,
    AccountChanged,
    RestorePending,
}

pub(crate) struct Guard {
    pub key: CallKey,
    listeners: BTreeSet<u64>,
}

impl Guard {
    pub fn accepts(&self, call: &Call, peer: Option<u64>) -> bool {
        call.key == self.key
            && peer.is_none_or(|peer| call.peers.contains(&peer))
            && !call.peers.is_disjoint(&self.listeners)
    }
}

pub(crate) trait LocalVolume {
    async fn read(&mut self, user: u64) -> Result<u32, Problem>;
    async fn validate(&self, guard: &Guard, peer: Option<u64>) -> Result<(), Problem>;
    async fn set(&mut self, user: u64, volume: u32) -> Result<(), Problem>;
    fn save(&mut self, changed: &Journal) -> Result<(), Problem>;
}

#[derive(Default)]
pub(crate) struct Mixer {
    changed: Journal,
    active: Option<Active>,
    dirty: bool,
}

struct Active {
    key: CallKey,
    target: Target,
    limits: BTreeMap<u64, Option<u32>>,
    manual: BTreeSet<u64>,
}

pub(crate) struct Policy<'a> {
    pub groups: &'a [Group],
    pub friends: &'a BTreeSet<u64>,
    pub background: u32,
    pub toggle: bool,
}

impl Policy<'_> {
    fn group(&self, id: u64) -> Option<&Group> {
        self.groups.iter().find(|group| group.id == id)
    }

    #[must_use]
    pub fn present(&self, target: Target, call: &Call) -> bool {
        call.has_target(target, self.groups)
    }

    fn guard(&self, target: Target, key: CallKey) -> Guard {
        let listeners = match target {
            Target::Person(user) => [user].into(),
            Target::Group(id) => self
                .group(id)
                .map(|group| &group.members)
                .cloned()
                .unwrap_or_default(),
        };
        Guard { key, listeners }
    }

    fn limit(&self, target: Target, user: u64) -> Option<u32> {
        match target {
            Target::Person(id) if user == id => return None,
            Target::Group(id) => {
                if let Some(group) = self.group(id).filter(|group| group.members.contains(&user)) {
                    return Some(group.volume.min(200));
                }
            }
            Target::Person(_) => {}
        }
        (!self.friends.contains(&user)).then_some(self.background.min(100))
    }
}

impl Mixer {
    #[must_use]
    pub fn recover(changed: Journal) -> Self {
        Self {
            changed,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn target(&self) -> Option<Target> {
        self.active.as_ref().map(|active| active.target)
    }

    #[must_use]
    pub fn pending(&self) -> bool {
        self.active.is_none() && (!self.changed.is_empty() || self.dirty)
    }

    pub fn deactivate(&mut self) {
        self.active = None;
    }

    fn flush(&mut self, io: &mut impl LocalVolume) -> Result<(), Problem> {
        if self.dirty {
            io.save(&self.changed)?;
            self.dirty = false;
        }
        Ok(())
    }

    fn remember(&mut self, user: u64, change: Option<Change>) {
        let previous = match change {
            Some(change) => self.changed.insert(user, change),
            None => self.changed.remove(&user),
        };
        self.dirty |= previous != change;
    }

    async fn release(&mut self, io: &mut impl LocalVolume, user: u64) -> Result<bool, Problem> {
        let Some(change) = self.changed.get(&user).copied() else {
            return Ok(false);
        };
        let ours = change.owns(io.read(user).await?);
        if ours {
            io.set(user, change.before).await?;
        }
        self.remember(user, None);
        self.flush(io)?;
        Ok(ours)
    }

    pub async fn stop(&mut self, io: &mut impl LocalVolume) -> Result<(), Problem> {
        self.active = None;
        let mut result = self.flush(io);
        for user in self.changed.keys().copied().collect::<Vec<_>>() {
            if let Err(err) = self.release(io, user).await {
                result = Err(err);
            }
        }
        self.flush(io)?;
        result
    }

    pub async fn select(
        &mut self,
        io: &mut impl LocalVolume,
        target: Target,
        call: &Call,
        policy: &Policy<'_>,
    ) -> Result<(), Problem> {
        if !policy.present(target, call) {
            return Err(Problem::StaleTarget);
        }
        if let Some(active) = &self.active
            && active.key == call.key
            && active.target == target
        {
            return if policy.toggle {
                self.stop(io).await
            } else {
                Ok(())
            };
        }
        self.stop(io).await.map_err(|_| Problem::RestorePending)?;
        self.active = Some(Active {
            key: call.key,
            target,
            limits: BTreeMap::new(),
            manual: BTreeSet::new(),
        });
        self.refresh(io, Some(call), policy).await
    }

    pub async fn refresh(
        &mut self,
        io: &mut impl LocalVolume,
        call: Option<&Call>,
        policy: &Policy<'_>,
    ) -> Result<(), Problem> {
        let Some(mut active) = self.active.take() else {
            return self.stop(io).await;
        };
        let Some(call) =
            call.filter(|call| call.key == active.key && policy.present(active.target, call))
        else {
            return self.stop(io).await;
        };
        if let Err(err) = self.apply(io, &mut active, call, policy).await {
            return self.stop(io).await.and(Err(err));
        }
        self.active = Some(active);
        Ok(())
    }

    async fn apply(
        &mut self,
        io: &mut impl LocalVolume,
        active: &mut Active,
        call: &Call,
        policy: &Policy<'_>,
    ) -> Result<(), Problem> {
        let departed = self
            .changed
            .keys()
            .filter(|user| !call.peers.contains(user))
            .copied()
            .collect::<Vec<_>>();
        for user in departed {
            if !self.release(io, user).await? {
                active.manual.insert(user);
            }
        }
        active.limits.retain(|user, _| call.peers.contains(user));
        let guard = policy.guard(active.target, call.key);
        for &user in &call.peers {
            let limit = policy.limit(active.target, user);
            let previous = active.limits.insert(user, limit);
            if active.manual.contains(&user)
                || (previous == Some(limit) && !self.changed.contains_key(&user))
            {
                continue;
            }
            self.adjust(io, active, user, limit, &guard).await?;
        }
        io.validate(&guard, None).await
    }

    async fn adjust(
        &mut self,
        io: &mut impl LocalVolume,
        active: &mut Active,
        user: u64,
        limit: Option<u32>,
        guard: &Guard,
    ) -> Result<(), Problem> {
        let owned = self.changed.get(&user).copied();
        if owned.is_none() && limit.is_none() {
            return Ok(());
        }
        let current = io.read(user).await?;
        if let Some(change) = owned
            && current != change.applied
        {
            active.manual.insert(user);
            self.remember(user, None);
            return self.flush(io);
        }
        // The SDK clamps at 200, so the exact original might be higher.
        let before = owned.map_or(current, |change| change.before);
        if before >= 200 {
            active.manual.insert(user);
            return Ok(());
        }
        let applied = limit.map_or(before, |limit| limit.min(before));
        if current == applied {
            return Ok(());
        }
        if applied == before {
            if !self.release(io, user).await? {
                active.manual.insert(user);
            }
            return Ok(());
        }
        let change = Change {
            before,
            applied,
            previous: owned.map(|change| change.applied),
        };
        self.remember(user, Some(change));
        if let Err(err) = self.flush(io) {
            self.remember(user, owned);
            return Err(err);
        }

        // Recheck the call and both sides of the mix after the final volume read.
        let checked = match io.read(user).await {
            Ok(latest) if latest == current => io.validate(guard, Some(user)).await.map(|()| true),
            Ok(_) => Ok(false),
            Err(err) => Err(err),
        };
        match checked {
            Ok(false) => {
                active.manual.insert(user);
                self.remember(user, None);
                self.flush(io)
            }
            Err(err) => {
                self.remember(user, owned);
                self.flush(io).and(Err(err))
            }
            Ok(true) => {
                // Keep both possible values if the setter may have acted before
                // returning an error.
                io.set(user, applied).await?;
                self.remember(
                    user,
                    Some(Change {
                        previous: None,
                        ..change
                    }),
                );
                self.flush(io)?;
                // Refresh stops and restores the mix if the call changed while the
                // write ran.
                io.validate(guard, Some(user)).await
            }
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
