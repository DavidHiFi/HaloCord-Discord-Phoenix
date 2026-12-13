//! Advanced Permissions: what you can do in the channel on screen, drawn at the
//! top of Discord's Permissions settings page (the `settings-page` decoration).

mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   host::current_user,
   json::Value,
   log::{
      Level,
      write,
   },
   stores::{
      Cell,
      sql,
   },
   tweaks::{
      Held,
      take,
   },
   types::Place,
   ui::{
      Decorator,
      Piece,
      Rendered,
      decorate,
      current_place,
      settings_page_name,
   },
};
use sunbird_sdk::Decoration;

/// Sunbird's switch that opens the permissions page in its advanced view,
/// spelled out so this builds against an SDK that does not list it yet.
const ADVANCED_VIEW: &str = "advanced-permissions";

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "showDenied",
      title = "Show denied",
      description = "List the permissions the channel takes away too",
      default = false
   )]
   denied: bool,
   #[setting(
      key = "mostRows",
      title = "Most rows",
      description = "How many permissions the card lists at most, 1 to 47",
      default = 32.0
   )]
   most:   f64,
}

/// Catppuccin Mocha's mauve, green and red.
const HEADING: u32 = 0xFFCB_A6F7;
const ALLOWED: u32 = 0xFFA6_E3A1;
const DENIED:  u32 = 0xFFF3_8BA8;

const DRAW: u32 = 1;

/// What the card says about one channel.
#[derive(Clone)]
struct Card {
   channel: String,
   perms:   u64,
}

#[derive(Default)]
struct State {
   decorator: Option<Decorator>,
   card:      Option<Card>,
   channel:   u64,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
   /// Sunbird's switch that opens the page in its advanced view, while it has it.
   static ADVANCED: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// A snowflake key in the cache, zero padded to 20 digits.
fn key(id: u64) -> String {
   format!("{id:020}")
}

fn cell_text(cell: Option<&Cell>) -> Option<String> {
   match cell? {
      Cell::Text(text) => Some(text.clone()),
      Cell::Integer(number) => Some(number.to_string()),
      _ => None,
   }
}

fn snowflake(value: &Value) -> Option<u64> {
   value
      .text()
      .and_then(|text| text.parse().ok())
      .or_else(|| value.unsigned())
}

fn overwrites(json: &Value) -> Vec<logic::Overwrite> {
   json.get("permission_overwrites")
      .map(|list| list.items())
      .unwrap_or_default()
      .iter()
      .filter_map(|over| {
         Some(logic::Overwrite {
            id:    over.get("id").as_ref().and_then(snowflake)?,
            kind:  u8::try_from(
               over
                  .get("type")
                  .and_then(|kind| kind.unsigned())
                  .unwrap_or(0),
            )
            .unwrap_or(0),
            allow: over.get("allow").as_ref().and_then(snowflake).unwrap_or(0),
            deny:  over.get("deny").as_ref().and_then(snowflake).unwrap_or(0),
         })
      })
      .collect()
}

async fn row_json(query: &str, args: Vec<String>) -> Result<Option<Value>, String> {
   let rows = sql(query.to_owned(), args)
      .await
      .map_err(|err| err.to_string())?
      .rows;
   Ok(cell_text(rows.first().and_then(|row| row.first())).and_then(|text| Value::parse(&text)))
}

/// Reads channel `channel` from the cache and works out what the signed-in
/// account may do in it.
async fn load(channel: u64) -> Result<Card, String> {
   let me = current_user().ok_or("the signed-in account is not known yet")?;
   let json = row_json(
      "SELECT CAST(v AS TEXT) FROM channels WHERE k LIKE ? LIMIT 1",
      vec![format!("%:{}", key(channel))],
   )
   .await?
   .ok_or("Discord has not loaded this channel yet")?;
   let name = json
      .get("name")
      .and_then(|name| name.text())
      .unwrap_or_else(|| channel.to_string());
   let guild = json.get("guild_id").as_ref().and_then(snowflake);
   let overwrites = overwrites(&json);
   let perms = match guild {
      Some(guild) => server_permissions(guild, me, &overwrites).await?,
      None => logic::dm(me, &overwrites),
   };
   Ok(Card {
      channel: name,
      perms,
   })
}

/// What `me` may do on server `guild`, with `overwrites` of the channel in it.
async fn server_permissions(
   guild: u64,
   me: u64,
   overwrites: &[logic::Overwrite],
) -> Result<u64, String> {
   let json = row_json(
      "SELECT CAST(v AS TEXT) FROM guilds WHERE k = ?",
      vec![key(guild)],
   )
   .await?
   .ok_or("Discord has not loaded this server yet")?;
   let owner = json
      .get("properties")
      .as_ref()
      .and_then(|properties| properties.get("owner_id"))
      .as_ref()
      .and_then(snowflake);
   let mut everyone = 0;
   let mut roles = Vec::new();
   for role in json.get("roles").map(|list| list.items()).unwrap_or_default() {
      let Some(id) = role.get("id").as_ref().and_then(snowflake) else {
         continue;
      };
      let perm = role
         .get("permissions")
         .as_ref()
         .and_then(snowflake)
         .unwrap_or(0);
      if id == guild {
         everyone = perm;
      } else {
         roles.push((id, perm));
      }
   }
   let roles_text = row_json(
      "SELECT json_extract(CAST(v AS TEXT), '$.roles') FROM members WHERE k = ?",
      vec![format!("{}:{}", key(guild), key(me))],
   )
   .await?;
   let my_roles: Vec<u64> = roles_text
      .map(|roles| roles.items().iter().filter_map(snowflake).collect())
      .unwrap_or_default();
   Ok(logic::effective(
      me,
      guild,
      owner,
      &my_roles,
      everyone,
      &roles,
      overwrites,
   ))
}

/// Reloads the card for `channel` and redraws it.
async fn refresh(channel: u64) {
   let card = load(channel).await.ok();
   STATE.with_borrow_mut(|state| {
      state.channel = channel;
      state.card = card;
      if let Some(decorator) = &state.decorator {
         decorator.invalidate(None);
      }
   });
}

fn piece(text: String, color: u32) -> Piece {
   Piece {
      text,
      color: Some(color),
      icons: Vec::new(),
   }
}

/// The card's rows for the page being drawn, none for any other settings page.
fn rows(page: u64) -> Option<Vec<Piece>> {
   let page = u8::try_from(page).ok()?;
   let name = settings_page_name(page)?;
   if !logic::is_permissions_page(&name) {
      return None;
   }
   let card = STATE.with_borrow(|state| state.card.clone())?;
   let options = Options::load();
   #[expect(
      clippy::cast_possible_truncation,
      clippy::cast_sign_loss,
      reason = "clamped to 1..=47"
   )]
   let most = options.most.clamp(1.0, 47.0) as usize;
   let mut pieces = vec![piece(format!("Your permissions in #{}", card.channel), HEADING)];
   if card.perms == u64::MAX {
      pieces.push(piece("\nAdministrator: everything is allowed".to_owned(), ALLOWED));
   } else {
      for (name, allowed) in logic::rows(card.perms, options.denied, most) {
         let text = format!("\n{name}{}", if allowed { "" } else { " (denied)" });
         pieces.push(piece(text, if allowed { ALLOWED } else { DENIED }));
      }
   }
   Some(pieces)
}

struct AdvancedPermissions;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway],
   enabled: false,
   description: "Opens a channel's permissions page in its advanced view, with what you can do there at the top",
   version: "0.1.1",
   author: "HaloCord (from Equicord's AdvancedPermissions)",
)]
impl Plugin for AdvancedPermissions {
   async fn init() -> Result<(), String> {
      // The page opens in its advanced view by default; a build without the
      // switch keeps its own default.
      match take(ADVANCED_VIEW) {
         Ok(held) => ADVANCED.set(Some(held)),
         Err(err) => write(
            Level::Warn,
            &format!("advanced-permissions: the page opens as before: {}", err.name()),
         ),
      }
      let decorator = decorate(DRAW, Decoration::SettingsPage.name(), 0)
         .map_err(|err| format!("settings-page: {}", err.name()))?;
      STATE.with_borrow_mut(|state| state.decorator = Some(decorator));
      if let Some(channel) = current_place().channel {
         refresh(channel).await;
      }
      Ok(())
   }

   async fn place_changed(place: Place) {
      if let Some(channel) = place.channel
         && STATE.with_borrow(|state| state.channel != channel)
      {
         refresh(channel).await;
      }
   }

   async fn setting_changed(_key: OptionsKey, _settings: Options) {
      let channel = STATE.with_borrow(|state| state.channel);
      let channel = if channel == 0 { current_place().channel } else { Some(channel) };
      if let Some(channel) = channel {
         refresh(channel).await;
      }
   }

   fn render(_tag: u32, page: u64) -> Option<Rendered> {
      Some(Rendered {
         pieces: rows(page)?,
         tint:   None,
      })
   }
}
