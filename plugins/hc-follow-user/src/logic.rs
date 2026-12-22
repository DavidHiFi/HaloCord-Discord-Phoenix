use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Scope {
    pub(crate) owner: u64,
    pub(crate) guild: Option<u64>,
    pub(crate) channel: u64,
}

impl Scope {
    pub(crate) fn new(owner: u64, guild: Option<u64>, channel: Option<u64>) -> Option<Self> {
        let channel = channel.filter(|channel| *channel != 0)?;
        Some(Self {
            owner,
            guild,
            channel,
        })
    }
}

pub(crate) struct CallWatch {
    pub(crate) tag: u32,
    pub(crate) owner: u64,
    scope: Option<Scope>,
}

impl CallWatch {
    pub(crate) fn new(tag: u32, owner: u64) -> Self {
        Self {
            tag,
            owner,
            scope: None,
        }
    }

    pub(crate) fn matches(&self, tag: u32, owner: u64) -> bool {
        self.tag == tag && self.owner == owner
    }

    // The first connected update can arrive before the first voice-state read.
    pub(crate) fn observe(&mut self, scope: Option<Scope>) -> bool {
        if scope.is_none() || self.scope.is_some_and(|previous| Some(previous) != scope) {
            return true;
        }
        self.scope = scope;
        false
    }

    pub(crate) fn voice_changed(
        &mut self,
        tag: u32,
        owner: u64,
        guild: Option<u64>,
        channel: Option<u64>,
    ) -> bool {
        self.matches(tag, owner) && self.observe(Scope::new(owner, guild, channel))
    }
}

#[derive(Debug)]
pub(crate) struct Roster {
    pub(crate) scope: Scope,
    pub(crate) names: BTreeMap<u64, String>,
}

impl Roster {
    pub(crate) fn new(
        scope: Scope,
        names: BTreeMap<u64, String>,
        current_people: &BTreeSet<u64>,
    ) -> Self {
        let mut names = names;
        names.retain(|&id, name| {
            id != 0 && id != scope.owner && current_people.contains(&id) && !name.trim().is_empty()
        });
        Self { scope, names }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Problem {
    Disconnected,
    Changed,
    Read,
}

impl Problem {
    pub(crate) fn clears_call(self) -> bool {
        matches!(self, Self::Disconnected | Self::Changed)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Refresh,
    Follow(u64),
    Unfollow(u64),
    Pin(u64),
    Unpin(u64),
}

pub(crate) struct ShortcutVisibility {
    pub(crate) account: bool,
    pub(crate) header: bool,
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) roster: Option<Roster>,
    pub(crate) following: Option<u64>,
    pub(crate) pinned: BTreeSet<u64>,
}

impl Session {
    pub(crate) fn scope(&self) -> Option<Scope> {
        self.roster.as_ref().map(|roster| roster.scope)
    }

    #[must_use]
    pub(crate) fn shortcut_visibility(&self, show_panel_button: bool) -> ShortcutVisibility {
        ShortcutVisibility {
            account: show_panel_button,
            header: self.following.is_some(),
        }
    }

    pub(crate) fn refresh(&mut self, roster: Option<Roster>) {
        if self.scope() != roster.as_ref().map(|roster| roster.scope) {
            *self = Self::default();
        }
        if let Some(roster) = &roster {
            self.following = self.following.filter(|id| roster.names.contains_key(id));
            self.pinned.retain(|id| roster.names.contains_key(id));
        }
        self.roster = roster;
    }

    pub(crate) fn allows(&self, action: Action) -> bool {
        let Some(roster) = &self.roster else {
            return false;
        };
        let visible = |id| roster.names.contains_key(&id);
        match action {
            Action::Refresh => true,
            Action::Follow(id) => visible(id) && self.following != Some(id),
            Action::Unfollow(id) => visible(id) && self.following == Some(id),
            Action::Pin(id) => visible(id) && !self.pinned.contains(&id),
            Action::Unpin(id) => visible(id) && self.pinned.contains(&id),
        }
    }

    pub(crate) fn apply(&mut self, expected: Option<Scope>, action: Action) -> bool {
        if expected.is_none() || expected != self.scope() || !self.allows(action) {
            return false;
        }
        match action {
            Action::Refresh => {}
            Action::Follow(id) => self.following = Some(id),
            Action::Unfollow(_) => self.following = None,
            Action::Pin(id) => {
                self.pinned.insert(id);
            }
            Action::Unpin(id) => {
                self.pinned.remove(&id);
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "logic_tests.rs"]
mod tests;
