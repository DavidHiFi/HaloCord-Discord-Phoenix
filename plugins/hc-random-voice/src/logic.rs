//! Random Voice filters and permission checks, independent of the client.

use std::{collections::BTreeMap, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    More,
    Less,
    Equal,
}

impl Operation {
    const fn holds(self, value: u64, threshold: u64) -> bool {
        match self {
            Self::More => value > threshold,
            Self::Less => value < threshold,
            Self::Equal => value == threshold,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Servers {
    All,
    Only(Vec<u64>),
}

impl Servers {
    /// Each stored list belongs to one account. An old profile-wide restriction
    /// has no known owner, so a missing account list needs a fresh choice.
    #[must_use]
    pub fn saved(selection: Option<&str>, legacy_restricted: bool) -> Option<Self> {
        match selection {
            Some(json) => Self::parse(json.strip_prefix('"')?.strip_suffix('"')?),
            None if legacy_restricted => None,
            None => Some(Self::All),
        }
    }

    #[must_use]
    pub fn stored(&self) -> String {
        // setting() emits only digits, commas, the none marker or an empty
        // string.
        format!("\"{}\"", self.setting())
    }

    /// Empty means all; a saved empty selection means none, as in the original.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return Some(Self::All);
        }
        if text == "__NONE__" {
            return Some(Self::Only(Vec::new()));
        }
        let ids = text
            .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<u64>().ok().filter(|&id| id != 0))
            .collect::<Option<Vec<_>>>()?;
        (!ids.is_empty()).then_some(Self::Only(ids))
    }

    #[must_use]
    pub fn allows(&self, guild: u64) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => ids.contains(&guild),
        }
    }

    /// Edits one visible server without dropping saved IDs that are missing from
    /// the cache.
    pub fn set_selected(&mut self, id: u64, on: bool, listed: impl Iterator<Item = u64>) {
        if self.allows(id) == on {
            return;
        }
        match self {
            Self::All => *self = Self::Only(listed.filter(|&listed_id| listed_id != id).collect()),
            Self::Only(ids) if on => ids.push(id),
            Self::Only(ids) => ids.retain(|&selected| selected != id),
        }
    }

    #[must_use]
    pub fn setting(&self) -> String {
        match self {
            Self::All => String::new(),
            Self::Only(ids) if ids.is_empty() => "__NONE__".to_owned(),
            Self::Only(ids) => ids.iter().map(u64::to_string).collect::<Vec<_>>().join(","),
        }
    }
}

pub fn server_key(user: u64) -> String {
    format!("servers-v1-{user}")
}

pub const SERVERS_PER_PAGE: usize = 8;

#[must_use]
pub const fn server_page_count(total: usize) -> usize {
    total.div_ceil(SERVERS_PER_PAGE)
}

/// An out-of-range page has no rows and cannot resolve a checkbox.
#[must_use]
pub fn server_page(total: usize, page: usize) -> Range<usize> {
    let first = page.saturating_mul(SERVERS_PER_PAGE).min(total);
    first..first.saturating_add(SERVERS_PER_PAGE).min(total)
}

#[derive(PartialEq, Eq)]
pub struct Filters {
    pub servers: Servers,
    pub people: (Operation, u64),
    pub spaces: (Operation, u64),
    pub limit: (Operation, u64),
    pub avoid_afk: bool,
}

impl Filters {
    #[must_use]
    pub fn allows_channel(&self, guild: u64, channel: u64, afk: Option<u64>) -> bool {
        self.servers.allows(guild) && (!self.avoid_afk || afk != Some(channel))
    }

    #[must_use]
    pub fn fits(&self, people: u64, user_limit: u64) -> bool {
        if people == 0 || (user_limit != 0 && people >= user_limit) {
            return false;
        }
        // Keep the original's numeric filters for channels without a limit.
        let limit = if user_limit == 0 { 99 } else { user_limit };
        self.people.0.holds(people, self.people.1)
            && self
                .spaces
                .0
                .holds(limit.saturating_sub(people), self.spaces.1)
            && self.limit.0.holds(limit, self.limit.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Cancel,
    Join,
    Filters,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PickTicket {
    sequence: u64,
    pub user: u64,
}

pub struct PickState {
    sequence: u64,
    active: Option<PickTicket>,
}

impl PickState {
    pub const fn new() -> Self {
        Self {
            sequence: 0,
            active: None,
        }
    }

    pub const fn busy(&self) -> bool {
        self.active.is_some()
    }

    pub fn begin(&mut self, user: u64) -> Option<PickTicket> {
        if self.busy() {
            return None;
        }
        self.sequence = self.sequence.checked_add(1)?;
        let ticket = PickTicket {
            sequence: self.sequence,
            user,
        };
        self.active = Some(ticket);
        Some(ticket)
    }

    pub fn accepts(&self, ticket: PickTicket, user: Option<u64>) -> bool {
        self.active == Some(ticket) && user == Some(ticket.user)
    }

    pub fn finish(&mut self, ticket: PickTicket) -> bool {
        if self.active != Some(ticket) {
            return false;
        }
        self.invalidate();
        true
    }

    pub fn invalidate(&mut self) {
        self.active = None;
    }
}

pub const PROMPT_JOIN: u32 = 1;
pub const PROMPT_FILTERS: u32 = 2;
pub const PROMPT_CANCEL: u32 = 3;
pub const PROMPT_TAGS: u32 = 4;

#[must_use]
pub const fn prompt_action(base: u32, tag: u32, dismissed: bool) -> Option<Action> {
    match (tag.checked_sub(base), dismissed) {
        (Some(0), true) | (Some(PROMPT_CANCEL), false) => Some(Action::Cancel),
        (Some(PROMPT_JOIN), false) => Some(Action::Join),
        (Some(PROMPT_FILTERS), false) => Some(Action::Filters),
        _ => None,
    }
}

const VIEW_CHANNEL: u64 = 1 << 10;
const CONNECT: u64 = 1 << 20;
const ADMINISTRATOR: u64 = 1 << 3;
const REQUIRED: u64 = VIEW_CHANNEL | CONNECT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Role,
    Member,
}

#[derive(Clone, Copy, Debug)]
pub struct Overwrite {
    pub id: u64,
    pub scope: Scope,
    pub allow: u64,
    pub deny: u64,
}

pub struct Membership {
    pub owner: u64,
    pub my_roles: Vec<u64>,
    pub roles: BTreeMap<u64, u64>,
    pub blocked: bool,
}

impl Membership {
    /// Mirrors Discord's view and connect checks. Unknown assigned roles fail
    /// closed.
    #[must_use]
    pub fn may_join(&self, user: u64, guild: u64, overwrites: &[Overwrite]) -> bool {
        if self.blocked {
            return false;
        }
        let Some(mut allowed) = self.roles.get(&guild).copied() else {
            return false;
        };
        for role in &self.my_roles {
            let Some(bits) = self.roles.get(role) else {
                return false;
            };
            allowed |= bits;
        }
        if self.owner == user || allowed & ADMINISTRATOR != 0 {
            return true;
        }
        let (mut role_allow, mut role_deny) = (0, 0);
        let mut personal = None;
        for over in overwrites {
            match over.scope {
                Scope::Role if over.id == guild => allowed = (allowed & !over.deny) | over.allow,
                Scope::Role if self.my_roles.contains(&over.id) => {
                    role_allow |= over.allow;
                    role_deny |= over.deny;
                }
                Scope::Member if over.id == user => personal = Some(over),
                _ => {}
            }
        }
        allowed = (allowed & !role_deny) | role_allow;
        if let Some(over) = personal {
            allowed = (allowed & !over.deny) | over.allow;
        }
        allowed & REQUIRED == REQUIRED
    }
}

/// Shuffle so the first eligible channel is picked without giving busy channels
/// extra chances.
pub fn shuffle<T>(items: &mut [T], mut seed: u64) {
    for at in (1..items.len()).rev() {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = seed;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the remainder is at most at"
        )]
        let other = (mixed % (at as u64 + 1)) as usize;
        items.swap(at, other);
    }
}

/// Reject another user's account, another call, and the call already open when
/// the user chose.
#[must_use]
pub fn still_intended(
    user: u64,
    signed_in: Option<u64>,
    original: Option<u64>,
    current: Option<u64>,
    target: u64,
) -> bool {
    signed_in == Some(user) && original == current && current != Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filters() -> Filters {
        Filters {
            servers: Servers::All,
            people: (Operation::More, 3),
            spaces: (Operation::More, 3),
            limit: (Operation::More, 5),
            avoid_afk: true,
        }
    }

    fn membership() -> Membership {
        Membership {
            owner: 99,
            my_roles: vec![5, 6],
            roles: [(1, REQUIRED), (5, 0), (6, 0)].into(),
            blocked: false,
        }
    }

    #[test]
    fn server_lists_fail_closed_and_preserve_old_delimiters() {
        assert_eq!(Servers::parse(" "), Some(Servers::All));
        assert_eq!(
            Servers::parse(" /12/34, 56 "),
            Some(Servers::Only(vec![12, 34, 56]))
        );
        assert!(!Servers::parse("12,34").unwrap().allows(56));
        assert!(!Servers::parse("__NONE__").unwrap().allows(12));
        for invalid in ["0", "12,invalid", "/ , /", "server123"] {
            assert_eq!(Servers::parse(invalid), None);
        }
    }

    #[test]
    fn checklist_edits_preserve_other_pages_and_unlisted_saved_servers() {
        let listed = [12, 34, 56];
        let mut selection = Servers::parse(" /12/99 ").unwrap();
        selection.set_selected(34, true, listed.into_iter());
        selection.set_selected(12, false, listed.into_iter());
        selection.set_selected(34, true, listed.into_iter());
        assert!(!selection.allows(12));
        assert!(selection.allows(34));
        assert!(!selection.allows(56));
        assert!(selection.allows(99));
        assert_eq!(Servers::parse(&selection.setting()), Some(selection));
    }

    #[test]
    fn checklist_saves_all_none_and_a_restriction_from_the_default() {
        let mut selection = Servers::All;
        assert_eq!(selection.setting(), "");
        selection.set_selected(12, false, [12, 34].into_iter());
        assert_eq!(selection, Servers::Only(vec![34]));
        assert!(!selection.allows(56));
        selection.set_selected(34, false, [12, 34].into_iter());
        assert_eq!(selection.setting(), "__NONE__");
        assert_eq!(Servers::parse(&selection.setting()), Some(selection));
    }

    #[test]
    fn checklist_pages_cover_each_row_once_and_ignore_out_of_range_rows() {
        let size = SERVERS_PER_PAGE;
        let total = size * 2 + 1;
        assert_eq!(server_page_count(total), 3);
        assert_eq!(server_page_count(size * 2), 2);
        assert_eq!(server_page_count(0), 0);
        assert_eq!(server_page(total, 0), 0..size);
        assert_eq!(server_page(total, 1), size..size * 2);
        assert_eq!(server_page(total, 2), size * 2..total);
        assert!(!server_page(total, 1).contains(&0));
        assert!(server_page(total, 3).is_empty());
        assert!(server_page(total, usize::MAX).is_empty());
        assert!(server_page(0, 0).is_empty());
    }

    #[test]
    fn default_filters_keep_original_boundaries() {
        assert!(filters().fits(4, 0));
        assert!(filters().fits(4, 8));
        assert!(!filters().fits(3, 0));
        assert!(!filters().fits(4, 7));
    }

    #[test]
    fn afk_and_server_filters_gate_the_channel() {
        let mut filters = filters();
        filters.servers = Servers::Only(vec![12]);
        assert!(!filters.allows_channel(13, 40, None));
        assert!(!filters.allows_channel(12, 40, Some(40)));
        assert!(filters.allows_channel(12, 40, Some(41)));
        filters.avoid_afk = false;
        assert!(filters.allows_channel(12, 40, Some(40)));
    }

    #[test]
    fn empty_and_full_are_never_eligible_even_with_permissive_filters() {
        let mut filters = filters();
        filters.people = (Operation::Less, 8);
        filters.spaces = (Operation::Equal, 0);
        filters.limit = (Operation::Equal, 4);
        assert!(!filters.fits(4, 4));
        assert!(!filters.fits(5, 4));
        filters.spaces = (Operation::Equal, 4);
        assert!(!filters.fits(0, 4));
        filters.spaces = (Operation::Equal, 1);
        assert!(filters.fits(3, 4));
    }

    #[test]
    fn both_visibility_and_connect_must_be_granted() {
        for denied in [VIEW_CHANNEL, CONNECT] {
            let deny = Overwrite {
                id: 1,
                scope: Scope::Role,
                allow: 0,
                deny: denied,
            };
            assert!(membership().may_join(2, 1, &[]));
            assert!(!membership().may_join(2, 1, &[deny]));
        }
    }

    #[test]
    fn role_allows_combine_and_the_member_overwrite_wins_last() {
        let everyone = Overwrite {
            id: 1,
            scope: Scope::Role,
            allow: 0,
            deny: REQUIRED,
        };
        let allow = Overwrite {
            id: 5,
            scope: Scope::Role,
            allow: REQUIRED,
            deny: 0,
        };
        let deny = Overwrite {
            id: 6,
            scope: Scope::Role,
            allow: 0,
            deny: CONNECT,
        };
        let own = Overwrite {
            id: 2,
            scope: Scope::Member,
            allow: 0,
            deny: VIEW_CHANNEL,
        };
        assert!(membership().may_join(2, 1, &[allow, deny, everyone]));
        assert!(!membership().may_join(2, 1, &[own, allow, deny, everyone]));
    }

    #[test]
    fn incomplete_or_blocked_membership_is_ineligible() {
        let mut member = membership();
        member.roles.remove(&6);
        assert!(!member.may_join(2, 1, &[]));
        member.roles.insert(6, ADMINISTRATOR);
        let deny = Overwrite {
            id: 2,
            scope: Scope::Member,
            allow: 0,
            deny: REQUIRED,
        };
        assert!(member.may_join(2, 1, &[deny]));
        member.blocked = true;
        assert!(!member.may_join(2, 1, &[deny]));
        assert!(!member.may_join(99, 1, &[deny]));
    }

    #[test]
    fn shuffle_keeps_each_channel_once_and_varies_the_first() {
        let mut first = [false; 3];
        for seed in 0..30 {
            let mut options = [0, 1, 2];
            shuffle(&mut options, seed);
            first[options[0]] = true;
            options.sort_unstable();
            assert_eq!(options, [0, 1, 2]);
        }
        assert_eq!(first, [true; 3]);
    }

    #[test]
    fn confirmation_cannot_carry_over_to_another_account_or_call() {
        assert!(still_intended(2, Some(2), None, None, 40));
        assert!(still_intended(2, Some(2), Some(30), Some(30), 40));
        assert!(!still_intended(2, Some(2), Some(40), Some(40), 40));
        assert!(!still_intended(2, Some(2), Some(30), None, 40));
        assert!(!still_intended(2, Some(3), None, None, 40));
        assert!(!still_intended(2, None, None, None, 40));
    }

    #[test]
    fn account_round_trip_rejects_old_pick_and_its_completion() {
        let mut state = PickState::new();
        let old = state.begin(2).unwrap();
        assert!(state.accepts(old, Some(2)));
        assert!(!state.accepts(old, Some(3)));
        assert!(!state.accepts(old, None));

        state.invalidate();
        let other = state.begin(3).unwrap();
        state.invalidate();
        assert!(!state.accepts(old, Some(2)));
        let fresh = state.begin(2).unwrap();
        assert!(!state.accepts(old, Some(2)));
        assert!(!state.finish(old));
        assert!(!state.finish(other));
        assert!(state.accepts(fresh, Some(2)));
        assert!(state.finish(fresh));
        assert!(!state.busy());
    }

    #[test]
    fn only_pressing_join_on_the_current_prompt_confirms() {
        let old = 8;
        let current = old + PROMPT_TAGS;
        assert_eq!(
            prompt_action(current, current + PROMPT_JOIN, false),
            Some(Action::Join)
        );
        assert_eq!(
            prompt_action(current, current + PROMPT_FILTERS, false),
            Some(Action::Filters)
        );
        assert_eq!(
            prompt_action(current, current + PROMPT_CANCEL, false),
            Some(Action::Cancel)
        );
        assert_eq!(prompt_action(current, current, true), Some(Action::Cancel));
        for tag in [old, old + PROMPT_JOIN, current + PROMPT_TAGS, u32::MAX] {
            assert_eq!(prompt_action(current, tag, false), None);
            assert_eq!(prompt_action(current, tag, true), None);
        }
        assert_eq!(prompt_action(current, current, false), None);
        assert_eq!(prompt_action(current, current + PROMPT_JOIN, true), None);
    }

    #[test]
    fn legacy_server_restriction_needs_a_fresh_selection_for_each_account() {
        assert_eq!(Servers::saved(None, false), Some(Servers::All));
        assert_eq!(Servers::saved(None, true), None);
        let account_a = Servers::Only(vec![21, 55]);
        let account_b = Servers::Only(Vec::new());
        let storage = BTreeMap::from([
            (server_key(2), account_a.stored()),
            (server_key(3), account_b.stored()),
        ]);
        let saved = |user| Servers::saved(storage.get(&server_key(user)).map(String::as_str), true);
        assert_eq!(saved(2), Some(account_a));
        assert_eq!(saved(3), Some(account_b));
        assert_eq!(saved(4), None);
        assert_eq!(
            Servers::saved(Some(&Servers::All.stored()), true),
            Some(Servers::All)
        );
        assert_eq!(Servers::saved(None, true), None);
        for invalid in ["42", "null", "\"0\"", "\"broken\""] {
            assert_eq!(Servers::saved(Some(invalid), false), None);
        }
    }
}
