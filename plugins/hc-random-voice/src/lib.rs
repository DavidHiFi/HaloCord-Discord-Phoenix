mod cache;
mod logic;
mod options;
mod picker;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, hash_map::Entry},
};

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
    host::{current_user, now, sleep},
    types::{Icon, Place},
    ui::{
        Align, Button, ButtonStyle, Component, Dialog, DialogSize, Mounted, Node, Space, Stack,
        Text, TextStyle, UiError, mount, open_dialog, open_sunbird_settings, toast,
    },
    voice,
};
use sunbird_sdk::Slot;

use crate::{
    cache::{Channel, Guild},
    logic::{Action, Filters, PickState, PickTicket},
};

const NAME: &str = "hc-random-voice";
const BUTTON_TAG: u32 = 1;
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="4"/><path d="M7.5 7.5h1m7 0h1m-5 4.5h1m-5 4.5h1m7 0h1" stroke-linecap="round"/></svg>"#;

thread_local! {
   static BUTTON: RefCell<Option<(Node, Mounted)>> = const { RefCell::new(None) };
   static NEXT_TAG: Cell<u32> = const { Cell::new(BUTTON_TAG + 1) };
   static PICK_STATE: RefCell<PickState> = const { RefCell::new(PickState::new()) };
   static PROMPT: RefCell<Option<Prompt>> = const { RefCell::new(None) };
}

// The picker and confirmation share one tag space, so queued callbacks cannot
// accidentally act on a newer dialog.
fn reserve_tags(count: u32) -> Option<u32> {
    let first = NEXT_TAG.get();
    NEXT_TAG.set(first.checked_add(count)?);
    Some(first)
}

struct ActivePick {
    ticket: PickTicket,
}

impl ActivePick {
    fn begin(user: u64) -> Option<Self> {
        let ticket = PICK_STATE.with_borrow_mut(|state| state.begin(user))?;
        Self::update_button(true);
        Some(Self { ticket })
    }

    fn current(&self) -> bool {
        PICK_STATE.with_borrow(|state| state.accepts(self.ticket, current_user()))
    }

    fn update_button(busy: bool) {
        BUTTON.with_borrow(|mounted| {
            if let Some((node, _)) = mounted {
                let _ = node.update(&button(busy));
            }
        });
    }
}

impl Drop for ActivePick {
    fn drop(&mut self) {
        if PICK_STATE.with_borrow_mut(|state| state.finish(self.ticket)) {
            Self::update_button(false);
        }
    }
}

fn button(busy: bool) -> Component {
    Component::Button(Button {
        label: if busy {
            "Random Voice is picking a channel"
        } else {
            "Random Voice"
        }
        .to_owned(),
        icon: Some(Icon::Svg(ICON.to_owned())),
        style: ButtonStyle::Icon,
        active: false,
        disabled: busy,
    })
}

fn show_button(show: bool) -> Result<(), UiError> {
    BUTTON.with_borrow_mut(|mounted| {
        if !show {
            *mounted = None;
        } else if mounted.is_none() {
            let node = Node::create(BUTTON_TAG, &button(PICK_STATE.with_borrow(PickState::busy)))?;
            let registration = mount(Slot::AccountActions.name(), &node)?;
            *mounted = Some((node, registration));
        }
        Ok(())
    })
}

fn permitted(channel: &Channel, guild: &Guild, filters: &Filters, user: u64) -> bool {
    filters.allows_channel(channel.guild, channel.id, guild.afk)
        && guild
            .membership
            .may_join(user, channel.guild, &channel.overwrites)
}

async fn available(channel: &Channel, filters: &Filters, user: u64) -> Result<bool, ()> {
    let people = voice::participants(Some(channel.id))
        .await
        .map_err(|_| ())?;
    if people.iter().any(|person| person.user == user) {
        return Ok(false);
    }
    Ok(filters.fits(people.len() as u64, channel.limit))
}

struct Pick {
    channel: Channel,
    guild: String,
}

async fn pick(
    filters: &Filters,
    busy: &ActivePick,
    current: Option<u64>,
) -> Result<Option<Pick>, ()> {
    let user = busy.ticket.user;
    let mut channels = cache::channels(user).await?;
    if !busy.current() {
        return Err(());
    }
    channels.retain(|channel| filters.servers.allows(channel.guild) && current != Some(channel.id));
    logic::shuffle(&mut channels, now());
    let mut guilds = HashMap::new();
    let mut incomplete = false;
    for channel in channels {
        let guild = match guilds.entry(channel.guild) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(cache::guild(user, channel.guild).await),
        };
        if !busy.current() {
            return Err(());
        }
        let Some(guild) = guild else {
            incomplete = true;
            continue;
        };
        if permitted(&channel, guild, filters, user) {
            let availability = available(&channel, filters, user).await;
            if !busy.current() {
                return Err(());
            }
            match availability {
                Ok(true) => {
                    return Ok(Some(Pick {
                        channel,
                        guild: guild.name.clone(),
                    }));
                }
                Ok(false) => {}
                Err(()) => incomplete = true,
            }
        }
    }
    if incomplete { Err(()) } else { Ok(None) }
}

fn settings() {
    if open_sunbird_settings(Some(NAME)).is_err() {
        toast("Random Voice filters could not open.");
    }
}

struct Proposal {
    original: Option<u64>,
    pick: Pick,
}

struct Prompt {
    tag: u32,
    busy: ActivePick,
    proposal: Option<Proposal>,
    mounted: Mounted,
}

impl Prompt {
    fn show(busy: ActivePick, message: String, proposal: Option<Proposal>) -> Result<(), UiError> {
        if !busy.current() {
            return Ok(());
        }
        let tag = reserve_tags(logic::PROMPT_TAGS).ok_or(UiError::Invalid)?;
        let root = Node::create(
            tag,
            &Component::Text(Text {
                value: message,
                style: TextStyle::Muted,
                color: None,
            }),
        )?;
        let footer = Node::create(
            tag,
            &Component::Row(Stack {
                gap: Space::Sm,
                align: Align::End,
                wrap: false,
            }),
        )?;
        // The primary footer button also handles Enter.
        let cancel = if proposal.is_some() {
            "Cancel"
        } else {
            "Close"
        };
        Self::add_button(
            &footer,
            tag + logic::PROMPT_CANCEL,
            cancel,
            ButtonStyle::Primary,
        )?;
        if let Some(proposal) = &proposal {
            let join = if proposal.original.is_some() {
                "Switch channels"
            } else {
                "Join channel"
            };
            Self::add_button(
                &footer,
                tag + logic::PROMPT_JOIN,
                join,
                ButtonStyle::Secondary,
            )?;
        }
        Self::add_button(
            &footer,
            tag + logic::PROMPT_FILTERS,
            "Filters",
            ButtonStyle::Secondary,
        )?;
        let mounted = open_dialog(
            &Dialog {
                title: "Random Voice".to_owned(),
                subtitle: None,
                size: DialogSize::Medium,
            },
            &root,
            Some(&footer),
        )?;
        PROMPT.set(Some(Self {
            tag,
            busy,
            proposal,
            mounted,
        }));
        Ok(())
    }

    fn add_button(footer: &Node, tag: u32, label: &str, style: ButtonStyle) -> Result<(), UiError> {
        footer.insert(
            &Node::create(
                tag,
                &Component::Button(Button {
                    label: label.to_owned(),
                    icon: None,
                    style,
                    active: false,
                    disabled: false,
                }),
            )?,
            None,
        );
        Ok(())
    }

    fn take_action(tag: u32, event: &Event) -> Option<(Self, Action)> {
        let dismissed = match event {
            Event::Press => false,
            Event::Dismissed => true,
            _ => return None,
        };
        PROMPT.with_borrow_mut(|slot| {
            let action = logic::prompt_action(slot.as_ref()?.tag, tag, dismissed)?;
            Some((slot.take()?, action))
        })
    }
}

fn show_prompt(busy: ActivePick, message: String, proposal: Option<Proposal>) {
    if Prompt::show(busy, message, proposal).is_err() {
        toast("Random Voice could not open the dialog.");
    }
}

async fn current_channel() -> Result<Option<u64>, voice::VoiceError> {
    match voice::state().await {
        Ok(state) => Ok(state.channel),
        Err(voice::VoiceError::NotConnected) => Ok(None),
        Err(error) => Err(error),
    }
}

async fn select_and_confirm() {
    if picker::active() {
        return;
    }
    let Some(user) = current_user() else {
        toast("Sign in to pick a voice channel.");
        return;
    };
    let Some(busy) = ActivePick::begin(user) else {
        return;
    };
    let Some(filters) = options::filters(user) else {
        show_prompt(
            busy,
            "Choose servers for this account and use whole numbers from 0 to 99 in Filters."
                .to_owned(),
            None,
        );
        return;
    };
    let original = current_channel().await;
    if !busy.current() {
        return;
    }
    let Ok(original) = original else {
        show_prompt(
            busy,
            "Discord’s voice connection could not be checked.".to_owned(),
            None,
        );
        return;
    };
    let result = pick(&filters, &busy, original).await;
    if !busy.current() {
        return;
    }
    match result {
        Ok(Some(pick)) => {
            let message = format!("{} in {}", pick.channel.name, pick.guild);
            show_prompt(busy, message, Some(Proposal { original, pick }));
        }
        Ok(None) => show_prompt(
            busy,
            "Random Voice couldn’t find an occupied channel with room that matches your filters."
                .to_owned(),
            None,
        ),
        Err(()) => show_prompt(
            busy,
            "Random Voice could not check all channels. Try again or review your filters."
                .to_owned(),
            None,
        ),
    }
}

async fn recheck(busy: &ActivePick, pick: &Pick, filters: &Filters) -> bool {
    let user = busy.ticket.user;
    let (guild, id) = (pick.channel.guild, pick.channel.id);
    let Some(channel) = cache::channel_by_id(user, guild, id).await else {
        return false;
    };
    if !busy.current() || channel.name != pick.channel.name {
        return false;
    }
    let Some(server) = cache::guild(user, guild).await else {
        return false;
    };
    busy.current()
        && server.name == pick.guild
        && permitted(&channel, &server, filters, user)
        && available(&channel, filters, user).await == Ok(true)
}

async fn join_confirmed(busy: ActivePick, Proposal { original, pick }: Proposal) {
    let user = busy.ticket.user;
    let (guild, id) = (pick.channel.guild, pick.channel.id);
    let Some(filters) = options::filters(user) else {
        if busy.current() {
            toast("Check your Random Voice filters and pick a channel again.");
        }
        return;
    };
    let fresh = recheck(&busy, &pick, &filters).await;
    if !busy.current() {
        return;
    }
    if !fresh {
        toast("That channel changed or could not be checked. Pick another channel.");
        return;
    }
    let current = current_channel().await;
    if !busy.current() {
        return;
    }
    let Ok(current) = current else {
        toast("Discord’s voice connection could not be checked.");
        return;
    };
    if !logic::still_intended(user, current_user(), original, current, id)
        || options::filters(user).as_ref() != Some(&filters)
    {
        if busy.current() {
            toast("Your call or filters changed. Pick a channel again.");
        }
        return;
    }
    if !busy.current() {
        return;
    }
    let joined = voice::join(Some(guild), id).await;
    if !busy.current() {
        return;
    }
    if joined.is_err() {
        toast("Discord could not join that channel.");
        return;
    }
    for _ in 0..10 {
        let state = voice::state().await;
        if !busy.current() {
            return;
        }
        if state.is_ok_and(|state| state.connected && state.channel == Some(id)) {
            toast("Joined the voice channel.");
            return;
        }
        sleep(400).await;
        if !busy.current() {
            return;
        }
    }
    toast("Discord has yet to confirm that you joined. Check your voice panel.");
}

struct RandomVoice;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [gateway, voice],
   enabled: false,
   version: "0.3.0",
   description: "Pick a random voice channel with room and confirm before joining.",
   author: "HaloCord (from RandomVoice by xijexo, omaw and thororen)",
)]
impl Plugin for RandomVoice {
    async fn init() -> Result<(), String> {
        options::define();
        show_button(options::button()).map_err(|err| err.name().to_owned())
    }

    async fn setting_changed(key: String, _value: sunbird::plugin::settings::Value) {
        if key == options::BUTTON && show_button(options::button()).is_err() {
            toast("Random Voice could not show the dice button.");
        }
    }

    async fn setting_pressed(key: String) {
        match key.as_str() {
            options::PICK_CHANNEL => select_and_confirm().await,
            options::EDIT_SERVERS if !PICK_STATE.with_borrow(PickState::busy) => {
                picker::open().await
            }
            _ => {}
        }
    }

    async fn account_switched(_user: u64) {
        PICK_STATE.with_borrow_mut(PickState::invalidate);
        drop(PROMPT.take());
        picker::close();
        ActivePick::update_button(false);
    }

    async fn ui_event(tag: u32, event: Event, _place: Place) {
        if tag == BUTTON_TAG {
            if matches!(event, Event::Press) && options::button() {
                select_and_confirm().await;
            }
        } else if let Some((
            Prompt {
                busy,
                proposal,
                mounted,
                ..
            },
            action,
        )) = Prompt::take_action(tag, &event)
        {
            drop(mounted);
            if !busy.current() {
                return;
            }
            match (action, proposal) {
                (Action::Join, Some(proposal)) => join_confirmed(busy, proposal).await,
                (Action::Filters, _) => settings(),
                _ => {}
            }
        } else {
            picker::event(tag, event);
        }
    }
}
