use std::{cell::Cell, collections::BTreeMap};

use crate::{
    logic::{Action, Session},
    sunbird::plugin::ui::{
        Align, Button, ButtonStyle, Component, Dialog, DialogSize, Mounted, Node, Scroll, Space,
        Stack, Text, TextStyle, UiError, open_dialog,
    },
};

thread_local! {
   static NEXT_TAG: Cell<u32> = const { Cell::new(100) };
}

fn tag() -> u32 {
    NEXT_TAG.with(|next| next.replace(next.get() + 1))
}

pub(crate) struct Panel {
    pub(crate) tag: u32,
    pub(crate) controls: BTreeMap<u32, Action>,
    _mounted: Mounted,
    root: Node,
    body: Option<Node>,
}

impl Panel {
    pub(crate) fn open() -> Result<Self, UiError> {
        let tag = tag();
        let root = Node::create(tag, &Component::Column(stack(Align::Stretch)))?;
        let mut panel = Self {
            tag,
            controls: BTreeMap::new(),
            _mounted: open_dialog(
                &Dialog {
                    title: "Follow User".to_owned(),
                    subtitle: None,
                    size: DialogSize::Medium,
                },
                &root,
                None,
            )?,
            root,
            body: None,
        };
        panel.draw(&Session::default(), Some("Checking your current call…"))?;
        Ok(panel)
    }

    pub(crate) fn draw(&mut self, session: &Session, status: Option<&str>) -> Result<(), UiError> {
        let body = Node::create(0, &Component::Column(stack(Align::Stretch)))?;
        let mut controls = BTreeMap::new();
        line(
            &body,
            "Select a companion or pin someone to the top of this call’s list.",
            TextStyle::Muted,
        )?;
        let active = session
            .following
            .and_then(|id| session.roster.as_ref()?.names.get(&id));
        let following = active.map_or_else(
            || "No companion selected".to_owned(),
            |name| format!("Companion: {name}"),
        );
        line(&body, &following, TextStyle::Heading)?;
        if let Some(status) = status {
            line(&body, status, TextStyle::Body)?;
        }
        let roster = session
            .roster
            .as_ref()
            .filter(|roster| !roster.names.is_empty());
        if let Some(roster) = roster {
            line(&body, "In this call", TextStyle::Label)?;
            let list = Node::create(
                0,
                &Component::Scroll(Scroll {
                    max_height: Some(340),
                    columns: 1,
                }),
            )?;
            let mut people: Vec<_> = roster.names.iter().collect();
            people.sort_by(|(left_id, left), (right_id, right)| {
                (!session.pinned.contains(left_id), left, left_id).cmp(&(
                    !session.pinned.contains(right_id),
                    right,
                    right_id,
                ))
            });
            for (&id, name) in people {
                let row = Node::create(0, &Component::Row(stack(Align::Center)))?;
                line(&row, name, TextStyle::Body)?;
                let following = session.following == Some(id);
                let (label, action, style) = if following {
                    (
                        "Clear companion",
                        Action::Unfollow(id),
                        ButtonStyle::Secondary,
                    )
                } else {
                    ("Select companion", Action::Follow(id), ButtonStyle::Primary)
                };
                control(&row, &mut controls, label, action, style, following)?;
                let (label, action) = if session.pinned.contains(&id) {
                    ("Unpin", Action::Unpin(id))
                } else {
                    ("Pin", Action::Pin(id))
                };
                control(
                    &row,
                    &mut controls,
                    label,
                    action,
                    ButtonStyle::Ghost,
                    false,
                )?;
                list.insert(&row, None);
            }
            body.insert(&list, None);
        } else if status.is_none() {
            line(
                &body,
                "Nobody else is available in this call.",
                TextStyle::Body,
            )?;
        }
        control(
            &body,
            &mut controls,
            "Refresh",
            Action::Refresh,
            ButtonStyle::Secondary,
            false,
        )?;
        if let Some(previous) = &self.body {
            self.root.remove(previous);
        }
        self.root.insert(&body, None);
        self.body = Some(body);
        self.controls = controls;
        Ok(())
    }
}

fn stack(align: Align) -> Stack {
    Stack {
        gap: Space::Sm,
        align,
        wrap: true,
    }
}

fn line(parent: &Node, value: &str, style: TextStyle) -> Result<(), UiError> {
    let node = Node::create(
        0,
        &Component::Text(Text {
            value: value.to_owned(),
            style,
            color: None,
        }),
    )?;
    parent.insert(&node, None);
    Ok(())
}

fn control(
    parent: &Node,
    controls: &mut BTreeMap<u32, Action>,
    label: &str,
    action: Action,
    style: ButtonStyle,
    active: bool,
) -> Result<(), UiError> {
    let tag = tag();
    let node = Node::create(
        tag,
        &Component::Button(Button {
            label: label.to_owned(),
            icon: None,
            style,
            active,
            disabled: false,
        }),
    )?;
    parent.insert(&node, None);
    controls.insert(tag, action);
    Ok(())
}
