//! Temporarily limits incoming voice volumes on this device.

mod host;
mod logic;
mod modal;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
};

use sunbird_sdk::Event;

use crate::{
    exports::sunbird::plugin::ui_handler::Event as UiEvent,
    host::Audio,
    logic::{Account, Call, CallTracker, Group, Mixer, Policy, Problem, Target},
    modal::{Action, Frame, View},
    sunbird::plugin::{
        gateway::{Filter, Payload, Subscription, subscribe},
        host::{current_user, defer, sleep},
        log::{Level, write},
        settings::{self, Kind, Spec, SwitchSpec, Value},
        types::Place,
        ui::{
            Action as MenuHandle, Choice, MenuAction, MenuTarget, add_menu_action,
            open_sunbird_settings, toast,
        },
    },
};

const NAME: &str = "hc-solo-audio";
const REFRESH: u32 = 4;
const POLL: u32 = 5;
const POLL_MS: u32 = 1_000;
const BACKGROUND: &str = "backgroundVolume";
const FRIENDS: &str = "friendsOnly";
const TOGGLE: &str = "unmuteOnDeselect";
const SHOW_BUTTON: &str = "showAccountButton";
const SHOW_BUTTON_DEFAULT: bool = true;
const OPEN_SETTING: &str = "openSoloAudio";
const STOP_SETTING: &str = "stopSoloAudio";
const STOP_TITLE: &str = "Stop Solo Audio";

struct Options {
    background: f64,
    friends: bool,
    toggle: bool,
}

impl Options {
    const DEFAULT: Self = Self {
        background: 0.0,
        friends: false,
        toggle: true,
    };

    fn define() {
        let spec = |key: &str, title: &str, description: &str, kind| Spec {
            key: key.to_owned(),
            title: title.to_owned(),
            description: Some(description.to_owned()),
            kind,
        };
        let switch = |default| {
            Kind::Switch(SwitchSpec {
                default,
                holds: None,
            })
        };
        let mut specs = vec![
            spec(
                BACKGROUND,
                "Background volume limit",
                "Lower other people to this percentage while soloing. Zero makes them silent.",
                Kind::Number(Self::DEFAULT.background),
            ),
            spec(
                FRIENDS,
                "Keep friends audible",
                "Keep the usual volume for friends outside the solo selection.",
                switch(Self::DEFAULT.friends),
            ),
            spec(
                TOGGLE,
                "Stop when the same target is selected again",
                "Select the active person or group again to restore the previous mix.",
                switch(Self::DEFAULT.toggle),
            ),
        ];
        specs.push(spec(
            SHOW_BUTTON,
            "Show Solo Audio button",
            "Show Solo Audio beside your account controls.",
            switch(SHOW_BUTTON_DEFAULT),
        ));
        specs.extend([
            spec(
                OPEN_SETTING,
                "Open Solo Audio",
                "Choose a person or group and manage your saved groups.",
                Kind::Button(None),
            ),
            spec(
                STOP_SETTING,
                STOP_TITLE,
                "Restore your volumes, even after a call. Use before turning off Solo Audio.",
                Kind::Button(None),
            ),
        ]);
        settings::define(&specs);
    }

    fn load() -> Self {
        let switch = |key, default| match settings::get(key) {
            Value::Switch(on) => on,
            _ => default,
        };
        Self {
            background: match settings::get(BACKGROUND) {
                Value::Number(percent) => percent,
                _ => Self::DEFAULT.background,
            },
            friends: switch(FRIENDS, Self::DEFAULT.friends),
            toggle: switch(TOGGLE, Self::DEFAULT.toggle),
        }
    }
}

struct Session {
    mixer: Mixer,
    groups: Result<Vec<Group>, Problem>,
}

impl Session {
    fn load(owner: u64) -> Result<Self, Problem> {
        Ok(Self {
            mixer: Mixer::recover(host::journal(owner)?),
            groups: host::groups(owner),
        })
    }

    fn save_group(&mut self, owner: u64, action: Action) -> Result<(), Problem> {
        let mut groups = self.groups.clone()?;
        match action {
            Action::Save(mut group) => {
                if group.id == 0 {
                    group.id = groups
                        .iter()
                        .map(|group| group.id)
                        .max()
                        .unwrap_or(0)
                        .checked_add(1)
                        .ok_or(Problem::Storage)?;
                    groups.push(group);
                } else {
                    let slot = groups
                        .iter_mut()
                        .find(|other| group.id == other.id)
                        .ok_or(Problem::StaleTarget)?;
                    *slot = group;
                }
            }
            Action::Delete(id) => groups.retain(|group| group.id != id),
            _ => return Ok(()),
        }
        host::save_groups(owner, &groups)?;
        self.groups = Ok(groups);
        Ok(())
    }
}

#[derive(Default)]
struct Runtime {
    _hooks: Vec<Subscription>,
    menus: Vec<MenuHandle>,
    menu_tag: u32,
    sessions: BTreeMap<u64, Session>,
    frame: Frame,
    view: View,
}

thread_local! {
   static RUNTIME: RefCell<Runtime> = RefCell::new(Runtime::default());
   static BUSY: Cell<bool> = const { Cell::new(false) };
   static REFRESH_NEEDED: Cell<bool> = const { Cell::new(false) };
   static REFRESH_QUEUED: Cell<bool> = const { Cell::new(false) };
   static ACCOUNT_EPOCH: Cell<u64> = const { Cell::new(0) };
   static VOICE: RefCell<CallTracker> = RefCell::new(CallTracker::default());
}

struct Busy;

impl Busy {
    fn start() -> Option<Self> {
        if BUSY.with(|busy| busy.replace(true)) {
            return None;
        }
        Some(Self)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.with(|busy| busy.set(false));
        schedule_refresh();
    }
}

fn schedule_refresh() {
    if !BUSY.with(Cell::get)
        && REFRESH_NEEDED.with(Cell::get)
        && !REFRESH_QUEUED.with(|queued| queued.replace(true))
    {
        defer(REFRESH, 0);
    }
}

fn refresh_soon() {
    REFRESH_NEEDED.with(|needed| needed.set(true));
    schedule_refresh();
}

fn account(owner: u64) -> Account {
    Account {
        owner,
        epoch: ACCOUNT_EPOCH.with(Cell::get),
    }
}

fn message(problem: Problem) -> &'static str {
    match problem {
        Problem::StaleTarget => "That person or group is no longer in this call.",
        Problem::Voice => "Solo Audio could not read or change voice audio.",
        Problem::Storage => "Solo Audio could not read or save its settings or recovery record.",
        Problem::AccountChanged => "The account changed. Open Solo Audio again.",
        Problem::RestorePending => "Previous volumes could not be restored yet.",
    }
}

fn publish(frame: Frame) {
    RUNTIME.with_borrow_mut(|runtime| {
        if runtime.frame != frame
            && let Err(err) = runtime.view.update(frame.clone())
        {
            write(
                Level::Warn,
                &format!("Solo Audio could not redraw ({})", err.name()),
            );
        }
        runtime.frame = frame;
    });
}

fn sync_account_button() {
    let result = RUNTIME.with_borrow_mut(|runtime| {
        let visible = runtime.frame.owner.is_some()
            && match settings::get(SHOW_BUTTON) {
                Value::Switch(visible) => visible,
                _ => SHOW_BUTTON_DEFAULT,
            };
        runtime.view.set_account_button(visible, &runtime.frame)
    });
    if let Err(err) = result {
        write(
            Level::Warn,
            &format!("Solo Audio account button could not mount ({})", err.name()),
        );
    }
}

fn changed_account(owner: Option<u64>, notified: bool) {
    if !notified && RUNTIME.with_borrow(|runtime| runtime.frame.owner == owner) {
        return;
    }
    // A switch notice still cancels old work if a synchronous read already saw
    // the return.
    ACCOUNT_EPOCH.with(|epoch| epoch.set(epoch.get().wrapping_add(1)));
    VOICE.with_borrow_mut(CallTracker::clear);
    let tag = RUNTIME.with_borrow_mut(|runtime| {
        runtime.view.close();
        let _ = runtime.view.set_account_button(false, &runtime.frame);
        runtime.menus.clear();
        runtime.menu_tag = runtime.menu_tag.wrapping_add(2).max(2);
        for session in runtime.sessions.values_mut() {
            session.mixer.deactivate();
        }
        runtime.menu_tag
    });
    publish(Frame {
        owner,
        ..Frame::default()
    });
    Options::define();
    if owner.is_some() {
        let menus = [menu(tag, "Solo Audio"), menu(tag + 1, STOP_TITLE)]
            .into_iter()
            .filter_map(Result::ok)
            .collect();
        RUNTIME.with_borrow_mut(|runtime| runtime.menus = menus);
    }
    sync_account_button();
}

fn menu(tag: u32, label: &str) -> Result<MenuHandle, String> {
    let action = MenuAction {
        row: Choice {
            label: label.to_owned(),
            icon: None,
            danger: false,
        },
        priority: 0,
        conditional: true,
        children: Vec::new(),
    };
    add_menu_action(tag, MenuTarget::User, &action).map_err(|err| err.name().to_owned())
}

fn menu_action_for(runtime: &Runtime, tag: u32, id: u64) -> Option<Action> {
    let frame = &runtime.frame;
    if frame.owner.is_none() || frame.owner != current_user() {
        return None;
    }
    if tag == runtime.menu_tag && !frame.restoring {
        let call = frame.call.as_ref()?;
        let target = Target::Person(id);
        if VOICE.with_borrow(CallTracker::key) == Some(call.key)
            && call.peers.contains(&id)
            && frame.target != Some(target)
        {
            return Some(Action::Pick(target, call.key));
        }
    }
    if tag == runtime.menu_tag + 1 && (frame.target.is_some() || frame.restoring) {
        return Some(Action::Stop);
    }
    None
}

async fn update_mix(
    session: &mut Session,
    audio: &mut Audio,
    call: &Result<Option<Call>, Problem>,
    action: Option<Action>,
) -> Result<(), Problem> {
    if let Some(ref editing @ (Action::Save(_) | Action::Delete(_))) = action {
        audio.check()?;
        session.save_group(audio.account.owner, editing.clone())?;
        RUNTIME.with_borrow_mut(|runtime| runtime.view.saved());
    }
    if session.mixer.pending() {
        session
            .mixer
            .stop(audio)
            .await
            .map_err(|_| Problem::RestorePending)?;
    }
    if session.mixer.target().is_none() && !matches!(action, Some(Action::Pick(..))) {
        return Ok(());
    }
    let call = match call {
        Ok(call) => call.as_ref(),
        Err(err) => {
            session.mixer.stop(audio).await?;
            return Err(*err);
        }
    };
    let options = Options::load();
    let friends = if options.friends
        && let Some(call) = call
    {
        match host::friends(&call.peers).await {
            Ok(friends) => friends,
            Err(err) => {
                session.mixer.stop(audio).await?;
                return Err(err);
            }
        }
    } else {
        BTreeSet::new()
    };
    let policy = Policy {
        background: modal::percent(options.background, 100, 0),
        friends: &friends,
        groups: session.groups.as_deref().unwrap_or_default(),
        toggle: options.toggle,
    };
    if let Some(Action::Pick(target, expected_call)) = action {
        if let Some(call) =
            call.filter(|call| call.key == expected_call && policy.present(target, call))
        {
            return session.mixer.select(audio, target, call, &policy).await;
        }
        session.mixer.refresh(audio, call, &policy).await?;
        return Err(Problem::StaleTarget);
    }
    session.mixer.refresh(audio, call, &policy).await
}

async fn run(action: Option<(Account, Action)>) {
    let interactive = action.is_some();
    let Some(_busy) = Busy::start() else {
        if interactive {
            toast("Solo Audio is refreshing. Try again in a moment.");
        }
        return;
    };
    let owner = current_user();
    changed_account(owner, false);
    if action
        .as_ref()
        .is_some_and(|(expected, _)| !expected.matches(owner, ACCOUNT_EPOCH.with(Cell::get)))
    {
        toast(message(Problem::AccountChanged));
        return;
    }
    let Some(owner) = owner else {
        publish(Frame::default());
        return;
    };
    let stored = RUNTIME.with_borrow_mut(|runtime| runtime.sessions.remove(&owner));
    let mut session = match stored.map_or_else(|| Session::load(owner), Ok) {
        Ok(session) => session,
        Err(err) => {
            if interactive {
                toast(message(err));
            }
            publish(Frame {
                owner: Some(owner),
                problem: Some(message(err)),
                ..Frame::default()
            });
            return;
        }
    };
    let mut audio = Audio {
        account: account(owner),
    };
    let action = action.map(|(_, action)| action);
    let stopping = matches!(action, Some(Action::Stop));
    let (call, mut result) = if stopping {
        let result = session.mixer.stop(&mut audio).await;
        (audio.call().await, result)
    } else {
        let call = audio.call().await;
        let result = update_mix(&mut session, &mut audio, &call, action).await;
        (call, result)
    };
    let group_error = session.groups.as_ref().err().copied();
    let groups = session.groups.clone().unwrap_or_default();
    let call_error = call.as_ref().err().copied();
    let mut call = call.ok().flatten();
    let mut names = if let Some(call) = &call {
        let (open, cached) = RUNTIME.with_borrow(|runtime| {
            let cached = (runtime.frame.owner == Some(owner)
                && runtime.frame.call.as_ref() == Some(call)
                && runtime.frame.names.len() == call.peers.len())
            .then(|| runtime.frame.names.clone());
            (runtime.view.is_open(), cached)
        });
        if let Some(cached) = cached {
            cached
        } else if open && audio.check().is_ok() {
            host::names(&call.peers).await
        } else {
            BTreeMap::new()
        }
    } else {
        BTreeMap::new()
    };
    if audio.check().is_ok()
        && call
            .as_ref()
            .is_some_and(|call| audio.check_call(call.key).is_err())
    {
        call = None;
        names.clear();
        let restored = session.mixer.stop(&mut audio).await;
        if result.is_ok() {
            result = restored.and(if stopping {
                Ok(())
            } else {
                Err(Problem::StaleTarget)
            });
        }
        refresh_soon();
    }
    let target = session.mixer.target();
    let restoring = session.mixer.pending();
    let same_account = audio.check().is_ok();
    if !same_account {
        session.mixer.deactivate();
    }
    RUNTIME.with_borrow_mut(|runtime| {
        runtime.sessions.insert(owner, session);
    });
    if !same_account {
        if interactive {
            toast(message(Problem::AccountChanged));
        }
        refresh_soon();
        return;
    }
    if interactive {
        match result {
            Err(problem) => toast(message(problem)),
            Ok(()) if stopping => toast("Solo Audio stopped."),
            Ok(()) => {}
        }
    }
    publish(Frame {
        owner: Some(owner),
        call,
        names,
        groups,
        target,
        restoring,
        problem: result.err().or(call_error).or(group_error).map(message),
    });
}

async fn show_panel() {
    let owner = current_user();
    changed_account(owner, false);
    let result = RUNTIME.with_borrow_mut(|runtime| runtime.view.show(runtime.frame.clone()));
    if result.is_ok() {
        run(None).await;
    } else {
        toast("Solo Audio could not open.");
    }
}

struct SoloAudio;

#[sunbird_sdk::plugin(
   platform: "desktop",
   grants: [gateway, voice],
   enabled: false,
   description: "Solo Audio: listen to one person or a group in your current call",
   version: "0.1.0",
   author: "TestCord contributors",
)]
impl Plugin for SoloAudio {
    async fn init() -> Result<(), String> {
        let mut hooks = Vec::new();
        for event in [
            Event::VoiceStateUpdate,
            Event::VoiceStateUpdateBatch,
            Event::Ready,
        ] {
            let filter = Filter {
                channel: None,
                guild: None,
                author: None,
            };
            if let Ok(hook) = subscribe(REFRESH, event.name(), filter) {
                hooks.push(hook);
            }
        }
        RUNTIME.with_borrow_mut(|runtime| runtime._hooks = hooks);
        changed_account(current_user(), true);
        refresh_soon();
        defer(POLL, 0);
        Ok(())
    }

    async fn gateway_event(_tag: u32, payload: &Payload) {
        if let Some(owner) = current_user()
            && RUNTIME.with_borrow(|runtime| runtime.frame.owner == Some(owner))
        {
            let event = payload.event();
            if event == Event::VoiceStateUpdate.name() {
                host::observe_voice(owner, &payload.json());
            } else if event == Event::VoiceStateUpdateBatch.name() {
                let data = payload.json();
                for key in ["voice_states", "states"] {
                    if let Some(states) = data.get(key) {
                        for state in states.items() {
                            host::observe_voice(owner, &state);
                        }
                    }
                }
                if let Some(guilds) = data.get("guilds") {
                    for guild in guilds.items() {
                        if let Some(states) = guild.get("voice_states") {
                            for state in states.items() {
                                host::observe_voice(owner, &state);
                            }
                        }
                    }
                }
            }
        }
        refresh_soon();
    }

    async fn account_switched(_user: u64) {
        changed_account(current_user(), true);
        refresh_soon();
    }

    async fn setting_changed(key: String, _value: Value) {
        if key == SHOW_BUTTON {
            sync_account_button();
        } else if matches!(key.as_str(), BACKGROUND | FRIENDS | TOGGLE) {
            refresh_soon();
        }
    }

    async fn setting_pressed(key: String) {
        match key.as_str() {
            OPEN_SETTING => show_panel().await,
            STOP_SETTING => {
                if let Some(owner) = current_user() {
                    run(Some((account(owner), Action::Stop))).await;
                } else {
                    toast("Sign in to restore your Solo Audio volumes.");
                }
            }
            _ => {}
        }
    }

    async fn deferred(tag: u32, _id: u64) {
        if tag == REFRESH {
            REFRESH_QUEUED.with(|queued| queued.set(false));
            if !BUSY.with(Cell::get) && REFRESH_NEEDED.with(|needed| needed.replace(false)) {
                run(None).await;
            }
        } else if tag == POLL {
            sleep(POLL_MS).await;
            let tracking = RUNTIME.with_borrow(|runtime| {
                runtime.view.is_open()
                    || runtime.frame.target.is_some()
                    || runtime.frame.restoring
                    || current_user() != runtime.frame.owner
            });
            if tracking {
                run(None).await;
            }
            defer(POLL, 0);
        }
    }

    async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
        if matches!(event, UiEvent::Press)
            && RUNTIME.with_borrow(|runtime| runtime.view.is_account_button(tag))
        {
            show_panel().await;
            return;
        }
        let action = RUNTIME.with_borrow_mut(|runtime| {
            let account = runtime.frame.owner.map(account);
            runtime
                .view
                .event(tag, event)
                .map(|action| (account, action))
        });
        match action {
            Some((_, Action::Settings)) => {
                RUNTIME.with_borrow_mut(|runtime| runtime.view.close());
                if open_sunbird_settings(Some(NAME)).is_err() {
                    toast("Solo Audio settings could not open.");
                }
            }
            Some((Some(account), action)) => run(Some((account, action))).await,
            _ => {}
        }
    }

    fn menu_action_visible(tag: u32, target: MenuTarget, id: u64) -> bool {
        matches!(target, MenuTarget::User)
            && RUNTIME.with_borrow(|runtime| menu_action_for(runtime, tag, id).is_some())
    }

    async fn menu_action(tag: u32, _child: Option<u32>, target: MenuTarget, id: u64) {
        if !matches!(target, MenuTarget::User) {
            return;
        }
        let action = RUNTIME.with_borrow(|runtime| {
            Some((
                account(runtime.frame.owner?),
                menu_action_for(runtime, tag, id)?,
            ))
        });
        if action.is_some() {
            run(action).await;
        }
    }
}
