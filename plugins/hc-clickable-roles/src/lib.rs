//! Clickable Roles: lists who else has one of a person's roles.
//!
//! The menu on a person in a server gets a Role members row. It asks which of their roles to
//! look at, then lists who has it, and picking someone types their mention in the message box.

mod logic;

use std::{cell::RefCell, collections::HashMap};

use sunbird::plugin::{
    discord::get,
    host::now,
    stores::{Cell, sql},
    ui::{
        Action, Choice, MenuAction, MenuTarget, add_menu_action, choose, current_place,
        insert_composer, toast,
    },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
    #[setting(
        key = "menuRow",
        title = "Menu row",
        description = "Add a Role members row to the menu on a person in a server",
        default = true
    )]
    menu_row: bool,
    #[setting(
        key = "mention",
        title = "Mention on pick",
        description = "Picking someone from the list types their mention in the message box",
        default = true
    )]
    mention: bool,
}

const ROW: u32 = 1;

/// One person's roles in a server, highest first, by id and name.
const ROLES: &str = "SELECT json_extract(r.value, '$.id'), json_extract(r.value, '$.name')
   FROM guilds g, json_each(CAST(g.v AS TEXT), '$.roles') r
   WHERE g.k = printf('%020d', ?1)
   AND EXISTS (SELECT 1 FROM members m, json_each(CAST(m.v AS TEXT), '$.roles') mr
      WHERE m.k = printf('%020d:%020d', ?1, ?2) AND mr.value = json_extract(r.value, '$.id'))
   ORDER BY json_extract(r.value, '$.position') DESC";

/// Names for a JSON list of ids in one server.
const NAMES: &str = "SELECT j.value,
   json_extract(CAST(m.v AS TEXT), '$.nick'),
   json_extract(CAST(u.v AS TEXT), '$.global_name'),
   json_extract(CAST(u.v AS TEXT), '$.username')
   FROM json_each(?2) j
   LEFT JOIN users u ON u.k = printf('%020d', j.value)
   LEFT JOIN members m ON m.k = printf('%020d:%020d', ?1, j.value)";

#[derive(Default)]
struct State {
    row: Option<Action>,
    /// Discord's answer per server and role, with when it came.
    cache: HashMap<(u64, u64), (Vec<u64>, u64)>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn text(cell: Option<&Cell>) -> Option<String> {
    match cell {
        Some(Cell::Text(text)) => Some(text.clone()),
        Some(Cell::Blob(bytes)) => String::from_utf8(bytes.clone()).ok(),
        Some(Cell::Integer(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn choice(label: String) -> Choice {
    Choice {
        label,
        icon: None,
        danger: false,
    }
}

async fn roles_of(guild: u64, user: u64) -> Result<Vec<(u64, String)>, String> {
    let rows = sql(ROLES.to_owned(), vec![guild.to_string(), user.to_string()])
        .await?
        .rows;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let id = text(row.first())?.parse().ok()?;
            Some((id, text(row.get(1)).unwrap_or_else(|| format!("Role {id}"))))
        })
        .collect())
}

async fn members_of(guild: u64, role: u64) -> Result<Vec<u64>, String> {
    let cached = STATE.with_borrow(|state| {
        let (ids, at) = state.cache.get(&(guild, role))?;
        (now().saturating_sub(*at) < logic::KEEP_MS).then(|| ids.clone())
    });
    if let Some(ids) = cached {
        return Ok(ids);
    }
    let response = get(logic::member_ids_path(guild, role))
        .await
        .map_err(|err| err.name().to_owned())?;
    if response.status != 200 {
        return Err(format!("Discord answered {}", response.status));
    }
    let ids = logic::parse_ids(&response.body).ok_or("Discord's answer made no sense")?;
    STATE.with_borrow_mut(|state| state.cache.insert((guild, role), (ids.clone(), now())));
    Ok(ids)
}

async fn names(guild: u64, ids: &[u64]) -> Vec<String> {
    let list = format!(
        "[{}]",
        ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
    );
    let found: HashMap<u64, String> = sql(NAMES.to_owned(), vec![guild.to_string(), list])
        .await
        .map(|rows| {
            rows.rows
                .iter()
                .filter_map(|row| {
                    let id: u64 = text(row.first())?.parse().ok()?;
                    let (nick, global, username) =
                        (text(row.get(1)), text(row.get(2)), text(row.get(3)));
                    Some((
                        id,
                        logic::shown_name(
                            id,
                            nick.as_deref(),
                            global.as_deref(),
                            username.as_deref(),
                        ),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    ids.iter()
        .map(|id| {
            found
                .get(id)
                .cloned()
                .unwrap_or_else(|| format!("User {id}"))
        })
        .collect()
}

async fn show(guild: u64, user: u64) -> Result<(), String> {
    let roles = roles_of(guild, user).await?;
    if roles.is_empty() {
        toast("Clickable Roles: Discord has not loaded any roles for them here");
        return Ok(());
    }
    let (role, role_name) = if roles.len() == 1 {
        roles[0].clone()
    } else {
        let options = roles
            .iter()
            .map(|(_, name)| choice(format!("@{name}")))
            .collect();
        let Some(picked) = choose(Some("Which role?".to_owned()), None, options).await else {
            return Ok(());
        };
        let Some(role) = roles.get(picked as usize) else {
            return Ok(());
        };
        role.clone()
    };
    let ids = members_of(guild, role).await?;
    let shown: Vec<u64> = ids.iter().copied().take(logic::SHOWN).collect();
    let labels = names(guild, &shown).await;
    let picked = choose(
        Some(logic::heading(&role_name, ids.len())),
        Some(logic::note(ids.len())),
        labels.into_iter().map(choice).collect(),
    )
    .await;
    if let Some(person) = picked.and_then(|at| shown.get(at as usize))
        && Options::load().mention
    {
        insert_composer(&format!("<@{person}> ")).map_err(|err| err.name().to_owned())?;
    }
    Ok(())
}

fn place_row(on: bool) {
    STATE.with_borrow_mut(|state| state.row = None);
    if !on {
        return;
    }
    let row = MenuAction {
        row: choice("Role members".to_owned()),
        priority: 0,
        conditional: true,
        children: Vec::new(),
    };
    if let Ok(action) = add_menu_action(ROW, MenuTarget::User, &row) {
        STATE.with_borrow_mut(|state| state.row = Some(action));
    }
}

struct ClickableRoles;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   grants: [gateway, discord_read],
   description: "Lists who else has one of a person's roles, from the menu on them",
   version: "0.1.0",
   author: "HaloCord (from TestCord's ClickableRoles)",
)]
impl Plugin for ClickableRoles {
    async fn init() -> Result<(), String> {
        place_row(Options::load().menu_row);
        Ok(())
    }

    async fn setting_changed(key: OptionsKey, settings: Options) {
        if key == OptionsKey::MenuRow {
            place_row(settings.menu_row);
        }
    }

    fn menu_action_visible(_tag: u32, target: MenuTarget, _id: u64) -> bool {
        target == MenuTarget::User && current_place().guild.is_some()
    }

    fn menu_children(_tag: u32, _target: MenuTarget, _id: u64) -> Vec<Choice> {
        Vec::new()
    }

    async fn menu_action(_tag: u32, _child: Option<u32>, target: MenuTarget, id: u64) {
        let Some(guild) = current_place().guild.filter(|_| target == MenuTarget::User) else {
            return;
        };
        if let Err(err) = show(guild, id).await {
            toast(&format!("Clickable Roles: {err}"));
        }
    }
}
