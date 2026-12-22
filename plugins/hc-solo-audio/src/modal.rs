use std::collections::{BTreeMap, BTreeSet};

use sunbird_sdk::Slot;

use crate::{
    exports::sunbird::plugin::ui_handler::Event,
    logic::{Call, CallKey, Group, Target},
    sunbird::plugin::{
        types::Icon,
        ui::{
            Align, Button, ButtonStyle, Component, Dialog, DialogSize, Input, InputStyle, Mounted,
            Node, Scroll, Slider, Space, Stack, Text, TextStyle, UiError, mount, open_dialog,
            toast,
        },
    },
};

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M3 9v6h4l5 4V5L7 9H3Zm12-.8v7.6a4 4 0 0 0 0-7.6ZM15 4v2a6.2 6.2 0 0 1 0 12v2a8.2 8.2 0 0 0 0-16Z"/></svg>"#;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Frame {
    pub owner: Option<u64>,
    pub call: Option<Call>,
    pub names: BTreeMap<u64, String>,
    pub groups: Vec<Group>,
    pub target: Option<Target>,
    pub restoring: bool,
    pub problem: Option<&'static str>,
}

impl Frame {
    fn person(&self, id: u64) -> String {
        self.names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("User {id}"))
    }

    fn target_name(&self, target: Target) -> String {
        match target {
            Target::Person(id) => self.person(id),
            Target::Group(id) => self
                .groups
                .iter()
                .find(|group| group.id == id)
                .map_or_else(|| "Group".to_owned(), |group| group.name.clone()),
        }
    }

    fn peers(&self) -> BTreeSet<u64> {
        self.call
            .as_ref()
            .map_or_else(BTreeSet::new, |call| call.peers.clone())
    }
}

#[derive(Clone)]
pub enum Action {
    Pick(Target, CallKey),
    Stop,
    Settings,
    Save(Group),
    Delete(u64),
}

#[derive(Clone, Copy)]
enum Control {
    Pick(Target),
    Stop,
    Settings,
    ManageGroups,
    QuickPicks,
    Edit(Option<u64>),
    Member(u64),
    Name,
    Volume,
    CancelEdit,
    Save,
    Delete,
}

enum Page {
    Picker,
    Groups,
    Editor(Group),
}

struct AccountButton {
    _mount: Mounted,
    node: Node,
    tag: u32,
}

struct Open {
    _mount: Mounted,
    tag: u32,
    body: Node,
    content: Option<Node>,
    controls: BTreeMap<u32, Control>,
    page: Page,
    frame: Frame,
}

#[derive(Default)]
pub struct View {
    button: Option<AccountButton>,
    open: Option<Open>,
    tag: u32,
}

fn tag(next: &mut u32) -> u32 {
    *next = next.wrapping_add(1).max(100);
    *next
}

fn button(label: String, style: ButtonStyle, active: bool, disabled: bool) -> Component {
    Component::Button(Button {
        label,
        icon: None,
        style,
        active,
        disabled,
    })
}

fn icon(frame: &Frame) -> Component {
    Component::Button(Button {
        label: if frame.target.is_some() {
            "Solo Audio active"
        } else {
            "Solo Audio"
        }
        .to_owned(),
        icon: Some(Icon::Svg(ICON.to_owned())),
        style: ButtonStyle::Icon,
        active: frame.target.is_some(),
        disabled: false,
    })
}

impl View {
    pub fn set_account_button(&mut self, visible: bool, frame: &Frame) -> Result<(), UiError> {
        if !visible {
            self.button = None;
        } else if self.button.is_none() {
            let tag = tag(&mut self.tag);
            let node = Node::create(tag, &icon(frame))?;
            let mounted = mount(Slot::AccountActions.name(), &node)?;
            self.button = Some(AccountButton {
                _mount: mounted,
                node,
                tag,
            });
        }
        Ok(())
    }

    pub fn is_account_button(&self, tag: u32) -> bool {
        self.button.as_ref().is_some_and(|button| button.tag == tag)
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn show(&mut self, frame: Frame) -> Result<(), UiError> {
        if self.is_open() {
            return self.update(frame);
        }
        let id = tag(&mut self.tag);
        let body = Node::create(id, &column(Space::Sm))?;
        let mount = open_dialog(
            &Dialog {
                title: "Solo Audio".to_owned(),
                subtitle: None,
                size: DialogSize::Medium,
            },
            &body,
            None,
        )?;
        let mut open = Open {
            _mount: mount,
            tag: id,
            body,
            content: None,
            controls: BTreeMap::new(),
            page: Page::Picker,
            frame,
        };
        open.render(&mut self.tag)?;
        self.open = Some(open);
        Ok(())
    }

    pub fn update(&mut self, frame: Frame) -> Result<(), UiError> {
        let button_result = self
            .button
            .as_ref()
            .map_or(Ok(()), |button| button.node.update(&icon(&frame)));
        if let Some(open) = &mut self.open
            && open.frame != frame
        {
            if open.frame.owner != frame.owner {
                self.close();
            } else {
                open.frame = frame;
                open.render(&mut self.tag)?;
            }
        }
        button_result
    }

    pub fn saved(&mut self) {
        if let Some(open) = &mut self.open {
            open.page = Page::Groups;
            if open.render(&mut self.tag).is_err() {
                toast("Solo Audio could not redraw. Reopen it to refresh.");
            }
        }
    }

    pub fn event(&mut self, id: u32, event: Event) -> Option<Action> {
        let open = self.open.as_mut()?;
        if id == open.tag && matches!(event, Event::Dismissed) {
            self.close();
            return None;
        }
        let control = *open.controls.get(&id)?;
        match (control, event) {
            (Control::Pick(target), Event::Press) => {
                let call = open.frame.call.as_ref()?;
                if open.frame.restoring || !call.has_target(target, &open.frame.groups) {
                    return None;
                }
                return Some(Action::Pick(target, call.key));
            }
            (Control::Stop, Event::Press) => return Some(Action::Stop),
            (Control::Settings, Event::Press) => return Some(Action::Settings),
            (Control::Save, Event::Press) => {
                let mut group = open.draft()?.clone();
                group.name = group
                    .name
                    .trim()
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(60)
                    .collect();
                if group.name.is_empty() {
                    toast("Enter a group name.");
                    return None;
                }
                return Some(Action::Save(group));
            }
            (Control::Delete, Event::Press) => {
                let id = open.draft()?.id;
                return (id != 0).then_some(Action::Delete(id));
            }
            (Control::Name, Event::Input(value) | Event::Submit(value)) => {
                open.draft()?.name = value;
                return None;
            }
            (Control::Volume, Event::Input(value)) => {
                let draft = open.draft()?;
                if let Ok(volume) = value.parse::<u32>() {
                    draft.volume = volume.min(200);
                } else if let Ok(volume) = value.parse::<f64>() {
                    draft.volume = percent(volume, 200, 100);
                }
                return None;
            }
            (Control::ManageGroups | Control::CancelEdit, Event::Press) => {
                open.page = Page::Groups;
            }
            (Control::QuickPicks, Event::Press) => open.page = Page::Picker,
            (Control::Edit(id), Event::Press) => {
                let group = match id {
                    Some(id) => open
                        .frame
                        .groups
                        .iter()
                        .find(|group| group.id == id)?
                        .clone(),
                    None => Group {
                        id: 0,
                        name: String::new(),
                        members: BTreeSet::new(),
                        volume: 100,
                    },
                };
                open.page = Page::Editor(group);
            }
            (Control::Member(user), Event::Press) => {
                let members = &mut open.draft()?.members;
                if !members.remove(&user) {
                    members.insert(user);
                }
            }
            _ => return None,
        }
        if open.render(&mut self.tag).is_err() {
            toast("Solo Audio could not redraw. Reopen it to refresh.");
        }
        None
    }
}

pub fn percent(value: f64, max: u32, fallback: u32) -> u32 {
    if !value.is_finite() {
        return fallback;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rounded and clamped"
    )]
    let value = value.round().clamp(0.0, f64::from(max)) as u32;
    value
}

fn column(gap: Space) -> Component {
    Component::Column(Stack {
        gap,
        align: Align::Stretch,
        wrap: false,
    })
}

fn row() -> Result<Node, UiError> {
    Node::create(
        0,
        &Component::Row(Stack {
            gap: Space::Sm,
            align: Align::Center,
            wrap: true,
        }),
    )
}

fn text(parent: &Node, value: impl Into<String>, style: TextStyle) -> Result<(), UiError> {
    parent.insert(
        &Node::create(
            0,
            &Component::Text(Text {
                value: value.into(),
                style,
                color: None,
            }),
        )?,
        None,
    );
    Ok(())
}

struct Content<'a> {
    tag: &'a mut u32,
    controls: BTreeMap<u32, Control>,
}

impl Content<'_> {
    fn register(&mut self, control: Control) -> u32 {
        let id = tag(self.tag);
        self.controls.insert(id, control);
        id
    }

    fn button(
        &mut self,
        parent: &Node,
        control: Control,
        label: impl Into<String>,
        style: ButtonStyle,
        active: bool,
        disabled: bool,
    ) -> Result<(), UiError> {
        let node = Node::create(
            self.register(control),
            &button(label.into(), style, active, disabled),
        )?;
        parent.insert(&node, None);
        Ok(())
    }

    fn status(&mut self, parent: &Node, frame: &Frame) -> Result<(), UiError> {
        let status = if frame.restoring {
            "Previous volumes are waiting to be restored.".to_owned()
        } else if let Some(target) = frame.target {
            format!("Listening to {}", frame.target_name(target))
        } else {
            "No active solo".to_owned()
        };
        let actions = row()?;
        text(&actions, status, TextStyle::Label)?;
        if frame.target.is_some() || frame.restoring {
            let label = if frame.restoring {
                "Retry restore"
            } else {
                "Stop solo"
            };
            self.button(
                &actions,
                Control::Stop,
                label,
                ButtonStyle::Secondary,
                false,
                false,
            )?;
        }
        parent.insert(&actions, None);
        if let Some(problem) = frame.problem {
            text(parent, problem, TextStyle::Muted)?;
        }
        Ok(())
    }

    fn picker(&mut self, parent: &Node, frame: &Frame) -> Result<(), UiError> {
        let actions = row()?;
        self.button(
            &actions,
            Control::ManageGroups,
            "Manage groups",
            ButtonStyle::Secondary,
            false,
            false,
        )?;
        self.button(
            &actions,
            Control::Settings,
            "Settings",
            ButtonStyle::Ghost,
            false,
            false,
        )?;
        parent.insert(&actions, None);

        if let Some(call) = &frame.call {
            let mut groups = frame
                .groups
                .iter()
                .filter(|group| group.in_call(call))
                .peekable();
            if groups.peek().is_some() {
                text(parent, "Groups in this call", TextStyle::Label)?;
                let choices = row()?;
                for group in groups {
                    self.pick(&choices, frame, Target::Group(group.id), true)?;
                }
                parent.insert(&choices, None);
            }
            text(parent, "People in this call", TextStyle::Label)?;
            if call.peers.is_empty() {
                text(parent, "Nobody else is in the call.", TextStyle::Muted)?;
            } else {
                let choices = row()?;
                for &user in &call.peers {
                    self.pick(&choices, frame, Target::Person(user), true)?;
                }
                parent.insert(&choices, None);
            }
        } else if frame.problem.is_none() {
            text(
                parent,
                "Join a voice call to choose someone.",
                TextStyle::Muted,
            )?;
        }
        Ok(())
    }

    fn groups(&mut self, parent: &Node, frame: &Frame) -> Result<(), UiError> {
        let actions = row()?;
        self.button(
            &actions,
            Control::QuickPicks,
            "Back to solo picks",
            ButtonStyle::Ghost,
            false,
            false,
        )?;
        self.button(
            &actions,
            Control::Edit(None),
            "New group",
            ButtonStyle::Secondary,
            false,
            frame.owner.is_none(),
        )?;
        parent.insert(&actions, None);

        text(parent, "Saved groups", TextStyle::Label)?;
        if frame.groups.is_empty() {
            text(parent, "No saved groups.", TextStyle::Muted)?;
        }
        for group in &frame.groups {
            let line = row()?;
            let available = frame.call.as_ref().is_some_and(|call| group.in_call(call));
            self.pick(&line, frame, Target::Group(group.id), available)?;
            self.button(
                &line,
                Control::Edit(Some(group.id)),
                "Edit",
                ButtonStyle::Ghost,
                false,
                false,
            )?;
            parent.insert(&line, None);
        }
        Ok(())
    }

    fn pick(
        &mut self,
        parent: &Node,
        frame: &Frame,
        target: Target,
        available: bool,
    ) -> Result<(), UiError> {
        let name = frame.target_name(target);
        let active = frame.target == Some(target);
        self.button(
            parent,
            Control::Pick(target),
            name,
            ButtonStyle::Secondary,
            active,
            !available || frame.restoring,
        )
    }

    fn editor(&mut self, parent: &Node, draft: &Group, frame: &Frame) -> Result<(), UiError> {
        text(
            parent,
            if draft.id == 0 {
                "New group"
            } else {
                "Edit group"
            },
            TextStyle::Label,
        )?;
        let input = Node::create(
            self.register(Control::Name),
            &Component::Input(Input {
                initial: draft.name.clone(),
                placeholder: "Group name".to_owned(),
                style: InputStyle::Plain,
                multiline: false,
            }),
        )?;
        parent.insert(&input, None);
        text(parent, "Group volume limit", TextStyle::Label)?;
        let slider = Slider {
            min: 0.0,
            max: 200.0,
            step: 5.0,
            value: f32::from(u16::try_from(draft.volume).unwrap_or(100)),
            marks: Vec::new(),
        };
        let slider = Node::create_slider(self.register(Control::Volume), &slider)?;
        parent.insert(&slider, None);

        text(parent, "Group members", TextStyle::Label)?;
        let people: BTreeSet<_> = draft.members.union(&frame.peers()).copied().collect();
        if people.is_empty() {
            text(
                parent,
                "Join a call with other people to add them.",
                TextStyle::Muted,
            )?;
        }
        for user in people {
            let selected = draft.members.contains(&user);
            let action = if selected { "Remove" } else { "Add" };
            let label = format!("{action} {}", frame.person(user));
            self.button(
                parent,
                Control::Member(user),
                label,
                ButtonStyle::Secondary,
                selected,
                false,
            )?;
        }
        let actions = row()?;
        self.button(
            &actions,
            Control::Save,
            "Save group",
            ButtonStyle::Primary,
            false,
            false,
        )?;
        self.button(
            &actions,
            Control::CancelEdit,
            "Cancel",
            ButtonStyle::Secondary,
            false,
            false,
        )?;
        if draft.id != 0 {
            self.button(
                &actions,
                Control::Delete,
                "Delete group",
                ButtonStyle::Danger,
                false,
                false,
            )?;
        }
        parent.insert(&actions, None);
        Ok(())
    }
}

impl Open {
    fn draft(&mut self) -> Option<&mut Group> {
        match &mut self.page {
            Page::Editor(group) => Some(group),
            _ => None,
        }
    }

    fn render(&mut self, next: &mut u32) -> Result<(), UiError> {
        let pane = Node::create(
            0,
            &Component::Scroll(Scroll {
                max_height: Some(430),
                columns: 1,
            }),
        )?;
        let mut content = Content {
            tag: next,
            controls: BTreeMap::new(),
        };
        let root = Node::create(0, &column(Space::Sm))?;
        content.status(&root, &self.frame)?;
        match &self.page {
            Page::Picker => content.picker(&pane, &self.frame)?,
            Page::Groups => content.groups(&pane, &self.frame)?,
            Page::Editor(draft) => content.editor(&pane, draft, &self.frame)?,
        }
        root.insert(&pane, None);
        if let Some(old) = self.content.take() {
            self.body.remove(&old);
        }
        self.body.insert(&root, None);
        self.content = Some(root);
        self.controls = content.controls;
        Ok(())
    }
}
