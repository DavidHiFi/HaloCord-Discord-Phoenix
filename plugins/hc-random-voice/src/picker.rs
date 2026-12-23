//! Random Voice's paged server checklist.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

use crate::{
    Event, cache,
    logic::{Servers, server_page, server_page_count},
    options, reserve_tags,
    sunbird::plugin::{
        host::current_user,
        ui::{
            Align, Button, ButtonStyle, Checkbox, Component, Dialog, DialogSize, Mounted, Node,
            Scroll, Space, Stack, Text, TextStyle, UiError, open_dialog, toast,
        },
    },
};

const PREVIOUS: u32 = 1;
const NEXT: u32 = 2;
const ALL: u32 = 3;
const CLEAR: u32 = 4;
const CANCEL: u32 = 5;
const SAVE: u32 = 6;
const ROW: u32 = 7;

struct Picker {
    base: u32,
    user: u64,
    listed: Vec<(u64, String)>,
    original: Option<String>,
    selection: Servers,
    page: usize,
    page_label: Node,
    previous: Node,
    next: Node,
    list: Node,
    rows: Vec<Node>,
    _mounted: Mounted,
}

thread_local! {
   static LOADING: Cell<Option<u32>> = const { Cell::new(None) };
   static OPEN: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

pub fn active() -> bool {
    LOADING.get().is_some() || OPEN.with_borrow(Option::is_some)
}

pub fn close() {
    LOADING.set(None);
    OPEN.set(None);
}

fn stack(align: Align) -> Stack {
    Stack {
        gap: Space::Sm,
        align,
        wrap: false,
    }
}

fn button(label: &str, style: ButtonStyle, disabled: bool) -> Component {
    Component::Button(Button {
        label: label.to_owned(),
        icon: None,
        style,
        active: false,
        disabled,
    })
}

fn page_label(label: String) -> Component {
    Component::Text(Text {
        value: label,
        style: TextStyle::Muted,
        color: None,
    })
}

fn build(base: u32, user: u64, listed: Vec<(u64, String)>) -> Result<Picker, UiError> {
    let original = options::server_setting(user);
    let saved = options::saved_servers(original.as_deref());
    let subtitle = if saved.is_some() {
        "Tick the servers to include when picking a channel."
    } else {
        "Choose the servers to include for this account, then save your selection."
    };
    let root = Node::create(base, &Component::Column(stack(Align::Stretch)))?;
    let bulk = Node::create(base, &Component::Row(stack(Align::Center)))?;
    bulk.insert(
        &Node::create(
            base + ALL,
            &button("Use all servers", ButtonStyle::Secondary, false),
        )?,
        None,
    );
    bulk.insert(
        &Node::create(
            base + CLEAR,
            &button("Clear all", ButtonStyle::Secondary, false),
        )?,
        None,
    );
    root.insert(&bulk, None);

    let list = Node::create(
        base,
        &Component::Scroll(Scroll {
            max_height: Some(320),
            columns: 1,
        }),
    )?;
    root.insert(&list, None);

    let previous = Node::create(
        base + PREVIOUS,
        &button("Previous", ButtonStyle::Secondary, true),
    )?;
    let next = Node::create(base + NEXT, &button("Next", ButtonStyle::Secondary, true))?;
    let page_label = Node::create(base, &page_label(String::new()))?;
    if server_page_count(listed.len()) > 1 {
        let nav = Node::create(base, &Component::Row(stack(Align::Center)))?;
        nav.insert(&previous, None);
        nav.insert(&page_label, None);
        nav.insert(&next, None);
        root.insert(&nav, None);
    }

    let footer = Node::create(base, &Component::Row(stack(Align::End)))?;
    // The host sends Enter to the primary footer button. Default to cancelling.
    footer.insert(
        &Node::create(
            base + CANCEL,
            &button("Cancel", ButtonStyle::Primary, false),
        )?,
        None,
    );
    footer.insert(
        &Node::create(base + SAVE, &button("Save", ButtonStyle::Secondary, false))?,
        None,
    );
    let selected = saved.unwrap_or_else(|| Servers::Only(Vec::new()));
    let rows = page_rows(base, &listed, &selected, 0)?;
    for row in &rows {
        list.insert(row, None);
    }
    let mounted = open_dialog(
        &Dialog {
            title: "Random Voice servers".to_owned(),
            subtitle: Some(subtitle.to_owned()),
            size: DialogSize::Medium,
        },
        &root,
        Some(&footer),
    )?;

    let picker = Picker {
        base,
        user,
        listed,
        original,
        selection: selected,
        page: 0,
        page_label,
        previous,
        next,
        list,
        rows,
        _mounted: mounted,
    };
    picker.update_nav();
    Ok(picker)
}

fn page_rows(
    base: u32,
    listed: &[(u64, String)],
    selection: &Servers,
    page: usize,
) -> Result<Vec<Node>, UiError> {
    server_page(listed.len(), page)
        .map(|index| {
            let (id, label) = &listed[index];
            let offset = u32::try_from(index).map_err(|_| UiError::Invalid)?;
            Node::create_checkbox(
                base + ROW + offset,
                &Checkbox {
                    label: label.clone(),
                    checked: selection.allows(*id),
                },
            )
        })
        .collect()
}

impl Picker {
    fn set_page(&mut self, page: usize) -> Result<(), UiError> {
        if page >= server_page_count(self.listed.len()) {
            return Ok(());
        }
        let rows = page_rows(self.base, &self.listed, &self.selection, page)?;
        for row in self.rows.drain(..) {
            self.list.remove(&row);
        }
        for row in &rows {
            self.list.insert(row, None);
        }
        self.rows = rows;
        self.page = page;
        self.update_nav();
        Ok(())
    }

    fn update_nav(&self) {
        let pages = server_page_count(self.listed.len());
        let _ = self
            .page_label
            .update(&page_label(format!("Page {} of {pages}", self.page + 1)));
        let _ = self
            .previous
            .update(&button("Previous", ButtonStyle::Secondary, self.page == 0));
        let _ = self.next.update(&button(
            "Next",
            ButtonStyle::Secondary,
            self.page + 1 >= pages,
        ));
    }

    fn set_selected(&mut self, index: u32, checked: bool) {
        let index = index as usize;
        if server_page(self.listed.len(), self.page).contains(&index) {
            self.selection.set_selected(
                self.listed[index].0,
                checked,
                self.listed.iter().map(|row| row.0),
            );
        }
    }

    fn save(&self) -> bool {
        if options::server_setting(self.user) != self.original {
            toast("Your saved servers changed. Reopen the list to edit them.");
            return true;
        }
        if !options::save_servers(self.user, &self.selection) {
            toast("Random Voice could not save your servers.");
            return false;
        }
        true
    }
}

pub async fn open() {
    if active() {
        return;
    }
    let Some(user) = current_user() else {
        toast("Sign in to choose your servers.");
        return;
    };
    let Some(load) = reserve_tags(1) else {
        toast("Random Voice could not open the server list.");
        return;
    };
    LOADING.set(Some(load));
    let names = cache::guild_names(user).await;
    if LOADING.get() != Some(load) {
        return;
    }
    LOADING.set(None);
    if current_user() != Some(user) {
        return;
    }
    let Ok(mut names) = names else {
        toast("Random Voice could not read your servers.");
        return;
    };
    if names.is_empty() {
        toast("Your server list is empty. Try again once your servers have loaded.");
        return;
    }
    let Some(base) = u32::try_from(names.len())
        .ok()
        .and_then(|count| ROW.checked_add(count))
        .and_then(reserve_tags)
    else {
        toast("Random Voice could not open the server list.");
        return;
    };
    names.sort_by_cached_key(|(id, name)| (name.to_lowercase(), *id));
    let mut counts = HashMap::new();
    for (_, name) in &names {
        *counts.entry(name.to_lowercase()).or_insert(0) += 1;
    }
    for (id, name) in &mut names {
        if counts[&name.to_lowercase()] > 1 {
            *name = format!("{name} ({id})");
        }
    }
    match build(base, user, names) {
        Ok(picker) => OPEN.set(Some(picker)),
        Err(_) => toast("Random Voice could not open the server checklist."),
    }
}

pub fn event(tag: u32, event: Event) {
    OPEN.with_borrow_mut(|slot| {
        let Some(picker) = slot.as_mut() else {
            return;
        };
        if current_user() != Some(picker.user) {
            *slot = None;
            return;
        }
        let Some(tag) = tag.checked_sub(picker.base) else {
            return;
        };
        let result = match (tag, event) {
            (0, Event::Dismissed) | (CANCEL, Event::Press) => {
                *slot = None;
                return;
            }
            (SAVE, Event::Press) => {
                if picker.save() {
                    *slot = None;
                }
                return;
            }
            (PREVIOUS, Event::Press) => picker.set_page(picker.page.saturating_sub(1)),
            (NEXT, Event::Press) => picker.set_page(picker.page + 1),
            (ALL | CLEAR, Event::Press) => {
                picker.selection = if tag == ALL {
                    Servers::All
                } else {
                    Servers::Only(Vec::new())
                };
                picker.set_page(picker.page)
            }
            (ROW.., Event::Toggled(checked)) => {
                picker.set_selected(tag - ROW, checked);
                return;
            }
            _ => return,
        };
        if result.is_err() {
            *slot = None;
            toast("The server checklist could not update. Open it again to retry.");
        }
    });
}
