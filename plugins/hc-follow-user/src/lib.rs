mod logic;
mod panel;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
};

use sunbird_sdk::Slot;

use crate::{
    exports::sunbird::plugin::ui_handler::Event,
    logic::{Action, CallWatch, Problem, Roster, Scope, Session},
    panel::Panel,
    sunbird::plugin::{
        gateway::{Filter, Payload, Subscription, subscribe},
        host::current_user,
        settings::{self, Kind, Spec, SwitchSpec, Value},
        stores::{self, Cell as StoreCell},
        types::{Icon, Place},
        ui::{
            self, Button, ButtonStyle, Choice, Component, MenuAction, MenuTarget, Mounted, Node,
            add_menu_action, mount, toast,
        },
        voice,
    },
};

const OPEN_PANEL: u32 = 1;
const FOLLOW_USER: u32 = 3;
const UNFOLLOW_USER: u32 = 4;
const PIN_USER: u32 = 5;
const UNPIN_USER: u32 = 6;
const OPEN_HEADER: u32 = 7;
const OPEN_SETTING: &str = "openFollowUser";
const SHOW_PANEL_BUTTON: &str = "showPanelButton";
const CALL_BUSY: &str = "Follow User is checking the call. Try again in a moment.";
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="7" r="3"/><path d="M3 20v-2a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v2m1-12 2 2 4-4"/></svg>"#;

fn define_settings() {
    settings::define(&[
        Spec {
            key: OPEN_SETTING.to_owned(),
            title: "Open Follow User".to_owned(),
            description: Some("Select or pin someone in your current call.".to_owned()),
            kind: Kind::Button(None),
        },
        Spec {
            key: SHOW_PANEL_BUTTON.to_owned(),
            title: "Follow User button in the account panel".to_owned(),
            description: Some(
                "Show the Follow User shortcut beside the account controls.".to_owned(),
            ),
            kind: Kind::Switch(SwitchSpec {
                default: true,
                holds: None,
            }),
        },
    ]);
}

fn show_panel_button() -> bool {
    !matches!(settings::get(SHOW_PANEL_BUTTON), Value::Switch(false))
}

struct Shortcut {
    _mounted: Mounted,
    node: Node,
    active: bool,
}

#[derive(Default)]
struct Runtime {
    session: Session,
    panel: Option<Panel>,
    own_voice: Option<(CallWatch, Subscription)>,
    next_watch_tag: u32,
    show_panel_button: bool,
    account_button: Option<Shortcut>,
    header_button: Option<Shortcut>,
    _menus: Vec<ui::Action>,
}

thread_local! {
   static RUNTIME: RefCell<Runtime> = RefCell::new(Runtime::default());
   static BUSY: Cell<bool> = const { Cell::new(false) };
}

struct Busy;

impl Busy {
    fn enter() -> Option<Self> {
        if BUSY.replace(true) { None } else { Some(Self) }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.set(false);
    }
}

impl Problem {
    fn text(self) -> &'static str {
        match self {
            Self::Disconnected => "Join a voice call, then press Refresh.",
            Self::Changed => "That call or companion changed. Pick again from the current call.",
            Self::Read => "Couldn’t check the current call. Try Refresh.",
        }
    }
}

fn sync_shortcut(held: &mut Option<Shortcut>, slot: Slot, tag: u32, visible: bool, active: bool) {
    if !visible {
        *held = None;
        return;
    }
    if held.as_ref().is_some_and(|button| button.active == active) {
        return;
    }

    let in_header = matches!(slot, Slot::TitleBar);
    let (label, icon) = if in_header {
        // The channel toolbar fallback accepts Mana icons only.
        ("Select companion", Icon::Mana("EmojiPeople".to_owned()))
    } else {
        ("Follow User", Icon::Svg(ICON.to_owned()))
    };
    let face = Component::Button(Button {
        label: label.to_owned(),
        icon: Some(icon),
        style: ButtonStyle::Icon,
        active,
        disabled: false,
    });
    if let Some(button) = held
        && button.node.update(&face).is_ok()
    {
        button.active = active;
        return;
    }

    drop(held.take());
    *held = Node::create(tag, &face)
        .and_then(|node| {
            let mounted = match slot {
                Slot::TitleBar => {
                    mount(slot.name(), &node).or_else(|_| mount(Slot::HeaderActions.name(), &node))
                }
                _ => mount(slot.name(), &node),
            }?;
            Ok(Shortcut {
                _mounted: mounted,
                node,
                active,
            })
        })
        .ok();
}

impl Runtime {
    fn sync_shortcuts(&mut self) {
        let visibility = self.session.shortcut_visibility(self.show_panel_button);
        sync_shortcut(
            &mut self.account_button,
            Slot::AccountActions,
            OPEN_PANEL,
            visibility.account,
            visibility.header,
        );
        sync_shortcut(
            &mut self.header_button,
            Slot::TitleBar,
            OPEN_HEADER,
            visibility.header,
            true,
        );
    }

    fn redraw(&mut self, status: Option<&str>) {
        self.sync_shortcuts();
        if let Some(panel) = &mut self.panel
            && panel.draw(&self.session, status).is_err()
        {
            self.panel = None;
            toast("Couldn’t redraw Follow User. Open the panel again.");
        }
    }

    fn clear_call(&mut self) {
        self.own_voice = None;
        self.session = Session::default();
        self.sync_shortcuts();
    }

    fn watch(&mut self, owner: u64) -> Result<u32, Problem> {
        if let Some((watch, _)) = &self.own_voice
            && watch.owner == owner
        {
            return Ok(watch.tag);
        }
        self.clear_call();
        self.next_watch_tag += 1;
        let tag = self.next_watch_tag;
        // The tag distinguishes callbacks queued before a previous watch was
        // dropped.
        let subscription = subscribe(
            tag,
            "VOICE_STATE_UPDATE",
            Filter {
                channel: None,
                guild: None,
                author: Some(owner),
            },
        )
        .map_err(|_| Problem::Read)?;
        self.own_voice = Some((CallWatch::new(tag, owner), subscription));
        Ok(tag)
    }

    fn watching(&self, tag: u32, owner: u64) -> bool {
        self.own_voice
            .as_ref()
            .is_some_and(|(watch, _)| watch.matches(tag, owner))
    }
}

fn check_account(owner: u64, tag: u32) -> Result<(), Problem> {
    let stable = RUNTIME.with_borrow(|runtime| runtime.watching(tag, owner));
    if current_user() == Some(owner) && stable {
        Ok(())
    } else {
        Err(Problem::Changed)
    }
}

fn voice_problem(error: voice::VoiceError) -> Problem {
    match error {
        voice::VoiceError::NotConnected => Problem::Disconnected,
        _ => Problem::Read,
    }
}

async fn current_call(owner: u64) -> Result<Scope, Problem> {
    let state = voice::state().await.map_err(voice_problem)?;
    if !state.connected {
        return Err(Problem::Disconnected);
    }
    Scope::new(owner, state.guild, state.channel).ok_or(Problem::Disconnected)
}

async fn confirm_call(owner: u64, tag: u32) -> Result<Scope, Problem> {
    let scope = current_call(owner).await?;
    check_account(owner, tag)?;
    RUNTIME.with_borrow_mut(|runtime| {
        let (watch, _) = runtime.own_voice.as_mut().ok_or(Problem::Changed)?;
        if watch.observe(Some(scope)) {
            return Err(Problem::Changed);
        }
        Ok(scope)
    })
}

async fn current_people() -> Result<BTreeSet<u64>, Problem> {
    // An omitted channel only reads the roster of the account's active call.
    voice::participants(None)
        .await
        .map_err(voice_problem)
        .map(|people| people.into_iter().map(|person| person.user).collect())
}

async fn display_names(
    people: &BTreeSet<u64>,
    owner: u64,
) -> Result<BTreeMap<u64, String>, Problem> {
    let keys: Vec<_> = people
        .iter()
        .filter(|&&id| id != 0 && id != owner)
        .map(|id| format!("{id:020}"))
        .collect();
    if keys.is_empty() {
        return Ok(BTreeMap::new());
    }
    let parameters = std::iter::repeat_n("?", keys.len())
        .collect::<Vec<_>>()
        .join(", ");
    // Look up display names only for IDs already returned by the active-call
    // roster.
    let query = format!(
        "SELECT k, json_extract(CAST(v AS TEXT), '$.username'), json_extract(CAST(v AS TEXT), \
       '$.global_name') FROM users WHERE k IN ({parameters}) AND COALESCE(json_extract(CAST(v AS \
       TEXT), '$.bot'), 0) = 0"
    );
    let result = stores::sql(query, keys).await.map_err(|_| Problem::Read)?;
    Ok(result
        .rows
        .into_iter()
        .filter_map(|row| {
            let [StoreCell::Text(key), StoreCell::Text(username), global] = row.as_slice() else {
                return None;
            };
            if username.trim().is_empty() {
                return None;
            }
            let label = match global {
                StoreCell::Text(name) if !name.trim().is_empty() && name != username => {
                    format!("{name} (@{username})")
                }
                _ => username.clone(),
            };
            Some((key.parse().ok()?, label))
        })
        .collect())
}

async fn read_roster(owner: u64, tag: u32) -> Result<Roster, Problem> {
    let scope = confirm_call(owner, tag).await?;
    let people = current_people().await?;
    confirm_call(owner, tag).await?;
    let names = display_names(&people, owner).await?;
    check_account(owner, tag)?;
    let still_here = current_people().await?;
    confirm_call(owner, tag).await?;
    Ok(Roster::new(scope, names, &still_here))
}

async fn run(action: Action, panel_tag: Option<u32>) {
    let Some(_busy) = Busy::enter() else {
        toast(CALL_BUSY);
        return;
    };
    let Some(owner) = current_user() else {
        RUNTIME.with_borrow_mut(|runtime| {
            runtime.clear_call();
            runtime.redraw(Some("Sign in and join a voice call to pick a companion."));
        });
        return;
    };
    let request = RUNTIME.with_borrow_mut(|runtime| {
        let tag = runtime.watch(owner)?;
        Ok((runtime.session.scope(), tag))
    });
    let roster = match request {
        Ok((_, tag)) => {
            let result = read_roster(owner, tag).await;
            if matches!(result, Err(Problem::Read))
                && check_account(owner, tag).is_ok()
                && let Err(problem) = confirm_call(owner, tag).await
                && problem.clears_call()
            {
                Err(problem)
            } else {
                result
            }
        }
        Err(problem) => Err(problem),
    };
    RUNTIME.with_borrow_mut(|runtime| {
        if current_user() != Some(owner)
            || request.is_ok_and(|(_, tag)| !runtime.watching(tag, owner))
        {
            return;
        }
        if let Err(problem) = roster
            && problem.clears_call()
        {
            runtime.clear_call();
        }
        if panel_tag.is_some_and(|tag| runtime.panel.as_ref().is_none_or(|panel| panel.tag != tag))
        {
            return;
        }
        let expected = request.ok().and_then(|(scope, _)| scope);
        let status = match roster {
            Ok(roster) => {
                runtime.session.refresh(Some(roster));
                if action == Action::Refresh || runtime.session.apply(expected, action) {
                    None
                } else {
                    Some(Problem::Changed.text())
                }
            }
            Err(problem) => Some(problem.text()),
        };
        if panel_tag.is_none() {
            if let Some(status) = status {
                toast(status);
            } else {
                toast(match action {
                    Action::Follow(_) => "Companion selected for this call.",
                    Action::Unfollow(_) => "Companion cleared.",
                    Action::Pin(_) => "Pinned to Follow User for this call.",
                    Action::Unpin(_) => "Removed the pin.",
                    Action::Refresh => return,
                });
            }
        }
        runtime.redraw(status);
    });
}

fn menu_action_for(tag: u32, user: u64) -> Option<Action> {
    match tag {
        FOLLOW_USER => Some(Action::Follow(user)),
        UNFOLLOW_USER => Some(Action::Unfollow(user)),
        PIN_USER => Some(Action::Pin(user)),
        UNPIN_USER => Some(Action::Unpin(user)),
        _ => None,
    }
}

async fn open_panel() {
    if BUSY.get() {
        toast(CALL_BUSY);
        return;
    }
    let panel_tag: Result<u32, ui::UiError> = RUNTIME.with_borrow_mut(|runtime| {
        // Another settings page may have replaced the previous dialog.
        runtime.panel = None;
        let panel = Panel::open()?;
        let tag = panel.tag;
        runtime.panel = Some(panel);
        Ok(tag)
    });
    match panel_tag {
        Ok(tag) => run(Action::Refresh, Some(tag)).await,
        Err(_) => toast("Couldn’t open the Follow User panel."),
    }
}

struct FollowUser;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [gateway, voice],
   enabled: false,
   version: "0.1.0",
   description: "Pick and pin a companion in your current voice call.",
   author: "HaloCord",
)]
impl Plugin for FollowUser {
    async fn init() -> Result<(), String> {
        define_settings();
        let mut menus = Vec::new();
        for (tag, label) in [
            (FOLLOW_USER, "Select companion"),
            (UNFOLLOW_USER, "Clear companion"),
            (PIN_USER, "Pin to Follow Panel"),
            (UNPIN_USER, "Unpin from Follow Panel"),
        ] {
            menus.push(
                add_menu_action(
                    tag,
                    MenuTarget::User,
                    &MenuAction {
                        row: Choice {
                            label: label.to_owned(),
                            icon: None,
                            danger: false,
                        },
                        priority: 0,
                        conditional: true,
                        children: Vec::new(),
                    },
                )
                .map_err(|err| err.name().to_owned())?,
            );
        }
        RUNTIME.with_borrow_mut(|runtime| {
            runtime._menus = menus;
            runtime.show_panel_button = show_panel_button();
            runtime.sync_shortcuts();
        });
        Ok(())
    }

    async fn setting_changed(key: String, _value: Value) {
        if key == SHOW_PANEL_BUTTON {
            RUNTIME.with_borrow_mut(|runtime| {
                runtime.show_panel_button = show_panel_button();
                runtime.sync_shortcuts();
            });
        }
    }

    async fn setting_pressed(key: String) {
        if key == OPEN_SETTING {
            open_panel().await;
        }
    }

    async fn account_switched(_user: u64) {
        RUNTIME.with_borrow_mut(|runtime| {
            runtime.clear_call();
            runtime.panel = None;
        });
    }

    async fn gateway_event(tag: u32, payload: &Payload) {
        let Some(owner) = payload.author().filter(|id| Some(*id) == current_user()) else {
            return;
        };
        let (guild, channel) = (payload.guild(), payload.channel());
        RUNTIME.with_borrow_mut(|runtime| {
            if let Some((watch, _)) = &mut runtime.own_voice
                && watch.voice_changed(tag, owner, guild, channel)
            {
                runtime.clear_call();
                runtime.redraw(Some(
                    "Your call changed. Refresh to choose someone in this call.",
                ));
            }
        });
    }

    async fn ui_event(tag: u32, event: Event, _place: Place) {
        if matches!(event, Event::Dismissed) {
            RUNTIME.with_borrow_mut(|runtime| {
                if runtime.panel.as_ref().is_some_and(|panel| panel.tag == tag) {
                    runtime.panel = None;
                }
            });
            return;
        }
        if !matches!(event, Event::Press) {
            return;
        }
        if matches!(tag, OPEN_PANEL | OPEN_HEADER) {
            let mounted = RUNTIME.with_borrow(|runtime| {
                if tag == OPEN_PANEL {
                    runtime.account_button.is_some()
                } else {
                    runtime.header_button.is_some()
                }
            });
            if mounted {
                open_panel().await;
            }
            return;
        }
        let requested = RUNTIME.with_borrow(|runtime| {
            let panel = runtime.panel.as_ref()?;
            Some((panel.tag, *panel.controls.get(&tag)?))
        });
        if let Some((panel_tag, action)) = requested {
            run(action, Some(panel_tag)).await;
        }
    }

    fn menu_action_visible(tag: u32, target: MenuTarget, user: u64) -> bool {
        if !matches!(target, MenuTarget::User) {
            return false;
        }
        let owner = current_user();
        RUNTIME.with_borrow(|runtime| {
            runtime
                .session
                .scope()
                .is_some_and(|scope| Some(scope.owner) == owner)
                && menu_action_for(tag, user).is_some_and(|action| runtime.session.allows(action))
        })
    }

    async fn menu_action(tag: u32, child: Option<u32>, target: MenuTarget, user: u64) {
        if child.is_some() || !matches!(target, MenuTarget::User) {
            return;
        }
        let Some(action) = menu_action_for(tag, user) else {
            return;
        };
        if !Self::menu_action_visible(tag, target, user) {
            toast(Problem::Changed.text());
            return;
        }
        run(action, None).await;
    }
}
