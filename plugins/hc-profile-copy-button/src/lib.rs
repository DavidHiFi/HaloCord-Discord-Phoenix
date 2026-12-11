mod logic;

use std::cell::{
   Cell,
   RefCell,
};

use exports::sunbird::plugin::ui_handler::Event;
use logic::{
   Images,
   Pick,
   Profile,
};
use sunbird::plugin::{
   discord::get,
   discord_write::{
      Write,
      WriteMethod,
      send,
   },
   host::{
      current_user,
      now,
   },
   http::{
      Method,
      Request,
      fetch,
   },
   json::Value,
   log::{
      Level,
      write,
   },
   storage,
   types::{
      Icon,
      Place,
   },
   ui::{
      Action,
      Button,
      ButtonStyle,
      Choice,
      Component,
      MenuAction,
      MenuTarget,
      Mounted,
      Node,
      add_menu_action,
      choose,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

const COPY: u32 = 1;
const UNDO: u32 = 2;
const BACKUP: &str = "backup";
const UNDO_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M9 5 3 10l6 5v-3.5h5.5a4.5 4.5 0 0 1 0 9H8v2h6.5a6.5 6.5 0 0 0 0-13H9V5Z"/></svg>"#;

#[derive(sunbird_sdk::Settings)]
#[expect(clippy::struct_excessive_bools, reason = "one switch per profile part")]
struct Options {
   #[setting(key = "copyName", title = "Copy the display name", description = "", default = true)]
   name:     bool,
   #[setting(key = "copyAvatar", title = "Copy the avatar", description = "", default = true)]
   avatar:   bool,
   #[setting(
      key = "copyBanner",
      title = "Copy the banner",
      description = "Discord only takes a banner from Nitro accounts",
      default = true
   )]
   banner:   bool,
   #[setting(key = "copyBio", title = "Copy the bio", description = "", default = true)]
   bio:      bool,
   #[setting(key = "copyPronouns", title = "Copy the pronouns", description = "", default = true)]
   pronouns: bool,
   #[setting(
      key = "copyColors",
      title = "Copy the profile colours",
      description = "Accent and theme colours. Theme colours need Nitro",
      default = true
   )]
   colors:   bool,
   #[setting(
      key = "clearMissingFields",
      title = "Clear what they don't have",
      description = "When they have no banner, bio and so on, clear yours too",
      default = true
   )]
   clear:    bool,
   #[setting(
      key = "confirm",
      title = "Ask first",
      description = "Ask before changing your profile",
      default = true
   )]
   confirm:  bool,
   #[setting(
      key = "undoButton",
      title = "Undo button",
      description = "A button by mute and deafen that puts your old profile back, shown while a backup is saved",
      default = true
   )]
   undo:     bool,
}

impl Options {
   fn pick(&self) -> Pick {
      Pick {
         name:     self.name,
         avatar:   self.avatar,
         banner:   self.banner,
         bio:      self.bio,
         pronouns: self.pronouns,
         colors:   self.colors,
         clear:    self.clear,
      }
   }
}

#[derive(Default)]
struct Held {
   rows:   Vec<Action>,
   button: Option<Mounted>,
}

thread_local! {
   static HELD: RefCell<Held> = RefCell::new(Held::default());
   static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn has_backup() -> bool {
   storage::get(BACKUP).is_some()
}

fn row(tag: u32, label: &str, danger: bool) -> Option<Action> {
   let row = MenuAction {
      row:         Choice {
         label: label.to_owned(),
         icon: None,
         danger,
      },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   };
   add_menu_action(tag, MenuTarget::User, &row)
      .inspect_err(|err| write(Level::Warn, &format!("hc-profile-copy-button: row: {}", err.name())))
      .ok()
}

fn sync(options: &Options) {
   let show = options.undo && has_backup();
   HELD.with_borrow_mut(|held| {
      if held.rows.is_empty() {
         held.rows = [row(COPY, "Copy their profile", false), row(UNDO, "Put my old profile back", false)]
            .into_iter()
            .flatten()
            .collect();
      }
      if show != held.button.is_some() {
         held.button = show
            .then(|| {
               Node::create(UNDO, &Component::Button(Button {
                  label:    "Put my old profile back".to_owned(),
                  icon:     Some(Icon::Svg(UNDO_ICON.to_owned())),
                  style:    ButtonStyle::Icon,
                  active:   false,
                  disabled: false,
               }))
               .and_then(|node| mount(Slot::AccountActions.name(), &node))
               .ok()
            })
            .flatten();
      }
   });
}

fn text(value: &Value, key: &str) -> Option<String> {
   value.get(key).and_then(|value| value.text()).filter(|text| !text.is_empty())
}

async fn profile(user: u64) -> Result<Profile, String> {
   let path = format!("/users/{user}/profile?with_mutual_guilds=false&with_mutual_friends=false");
   let reply = get(path).await.map_err(|err| format!("read profile: {err:?}"))?;
   if reply.status != 200 {
      return Err(format!("read profile: status {}", reply.status));
   }
   let json = Value::parse(&reply.body).ok_or("read profile: bad reply")?;
   let account = json.get("user").ok_or("read profile: no user")?;
   let shown = json.get("user_profile");
   let shown = shown.as_ref();
   Ok(Profile {
      name:     text(&account, "global_name"),
      avatar:   text(&account, "avatar"),
      banner:   shown.and_then(|shown| text(shown, "banner")).or_else(|| text(&account, "banner")),
      bio:      shown.and_then(|shown| text(shown, "bio")),
      pronouns: shown.and_then(|shown| text(shown, "pronouns")),
      accent:   shown
         .and_then(|shown| shown.get("accent_color"))
         .or_else(|| account.get("accent_color"))
         .and_then(|color| color.integer()),
      theme:    shown
         .and_then(|shown| shown.get("theme_colors"))
         .map(|colors| colors.items().iter().filter_map(Value::integer).collect::<Vec<_>>())
         .filter(|colors| !colors.is_empty()),
   })
}

async fn picture(kind: &str, user: u64, hash: Option<&str>) -> Result<Option<String>, String> {
   let Some(hash) = hash else { return Ok(None) };
   let reply = fetch(Request {
      method:  Method::Get,
      url:     logic::cdn(kind, user, hash),
      headers: Vec::new(),
      body:    None,
   })
   .await
   .map_err(|err| format!("{kind}: {err:?}"))?;
   if reply.status != 200 {
      return Err(format!("{kind}: status {}", reply.status));
   }
   Ok(Some(logic::data_uri(hash, &reply.body)))
}

async fn images(user: u64, from: &Profile, pick: Pick) -> Result<Images, String> {
   Ok(Images {
      avatar: if pick.avatar { picture("avatars", user, from.avatar.as_deref()).await? } else { None },
      banner: if pick.banner { picture("banners", user, from.banner.as_deref()).await? } else { None },
   })
}

async fn patch(path: &str, body: Option<String>) -> Result<(), String> {
   let Some(body) = body else { return Ok(()) };
   let reply = send(Write { method: WriteMethod::Patch, path: path.to_owned(), body: Some(body) })
      .await
      .map_err(|err| format!("{path}: {err:?}"))?;
   if reply.status >= 300 {
      let why = Value::parse(&reply.body).and_then(|json| text(&json, "message")).unwrap_or_default();
      return Err(format!("{path}: status {} {why}", reply.status));
   }
   Ok(())
}

/// Saves the signed-in profile so Undo can put it back. An older backup is kept, so Undo
/// always goes back to the profile from before the first copy.
async fn save_backup(me: u64) -> Result<(), String> {
   if has_backup() {
      return Ok(());
   }
   let own = profile(me).await?;
   let pictures = images(me, &own, Pick::ALL).await.map_err(|err| format!("backup {err}"))?;
   let user = logic::user_patch(&own, Pick::ALL, &pictures);
   let shown = logic::profile_patch(&own, Pick::ALL, &pictures);
   storage::set(BACKUP, &logic::backup(user.as_deref(), shown.as_deref(), now()))
      .map_err(|err| format!("backup: {err:?}"))
}

async fn ask(title: &str, text: &str, yes: &str) -> bool {
   let rows = [
      Choice {
         label:  yes.to_owned(),
         icon:   None,
         danger: true,
      },
      Choice {
         label:  "Cancel".to_owned(),
         icon:   None,
         danger: false,
      },
   ];
   choose(Some(title.to_owned()), Some(text.to_owned()), Vec::from(rows)).await == Some(0)
}

async fn copy_from(user: u64) -> Result<(), String> {
   let options = Options::load();
   let me = current_user().ok_or("not signed in")?;
   if me == user {
      toast("That's your own profile");
      return Ok(());
   }
   let from = profile(user).await?;
   let label = from.name.clone().unwrap_or_else(|| "their".to_owned());
   if options.confirm
      && !ask(
         "Copy this profile?",
         &format!("Your profile becomes {label}'s. Yours is saved first, so you can put it back."),
         "Copy it",
      )
      .await
   {
      return Ok(());
   }
   save_backup(me).await?;
   sync(&options);
   let pick = options.pick();
   let pictures = images(user, &from, pick).await?;
   let first = patch("/users/@me", logic::user_patch(&from, pick, &pictures)).await;
   let second = patch("/users/@me/profile", logic::profile_patch(&from, pick, &pictures)).await;
   match (first, second) {
      (Ok(()), Ok(())) => toast("Profile copied. Undo puts yours back"),
      (first, second) => {
         for err in [first.err(), second.err()].into_iter().flatten() {
            write(Level::Warn, &format!("hc-profile-copy-button: {err}"));
         }
         toast("Part of the profile didn't copy. Undo puts yours back");
      },
   }
   Ok(())
}

async fn undo() -> Result<(), String> {
   let Some(saved) = storage::get(BACKUP) else {
      toast("No saved profile to put back");
      return Ok(());
   };
   if !ask("Put your old profile back?", "Your profile goes back to how it was before the copy.", "Put it back")
      .await
   {
      return Ok(());
   }
   let saved = Value::parse(&saved).ok_or("backup: bad JSON")?;
   let body = |key: &str| saved.get(key).map(|value| value.to_text()).filter(|text| text != "null");
   patch("/users/@me", body("user")).await?;
   patch("/users/@me/profile", body("profile")).await?;
   storage::delete(BACKUP);
   sync(&Options::load());
   toast("Your old profile is back");
   Ok(())
}

async fn run(tag: u32, user: u64) {
   if BUSY.replace(true) {
      return;
   }
   let done = if tag == UNDO { undo().await } else { copy_from(user).await };
   if let Err(err) = done {
      write(Level::Warn, &format!("hc-profile-copy-button: {err}"));
      toast("Couldn't change your profile. Nothing was lost");
   }
   BUSY.set(false);
}

struct ProfileCopyButton;

#[sunbird_sdk::plugin(
   name: "Profile Copy",
   platform: "desktop",
   settings: Options,
   grants: [discord_read, discord_write, http],
   description: "Right-click a person to copy their avatar, name, bio, pronouns, banner and colours onto your profile. Saves yours first so Undo puts it back",
   warning: "Changes your own profile. Your current one is saved first and Undo puts it back",
   version: "0.1.0",
   author: "DavidHiFi",
   enabled: false,
)]
impl Plugin for ProfileCopyButton {
   async fn init() -> Result<(), String> {
      sync(&Options::load());
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      sync(&options);
   }

   fn menu_action_visible(tag: u32, target: MenuTarget, user: u64) -> bool {
      target == MenuTarget::User
         && match tag {
            COPY => current_user() != Some(user),
            UNDO => has_backup(),
            _ => false,
         }
   }

   async fn menu_action(tag: u32, _child: Option<u32>, _target: MenuTarget, user: u64) {
      run(tag, user).await;
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if tag == UNDO && matches!(event, Event::Press) {
         run(UNDO, 0).await;
      }
   }
}
