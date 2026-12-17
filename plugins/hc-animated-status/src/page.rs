//! The "Animated Status" window: statuses, presets, settings and help.

use crate::{
   Options,
   logic::{
      self,
      Emoji,
      Kind,
      Preset,
      Status,
   },
   sunbird::plugin::ui::{
      Align,
      Button,
      ButtonStyle,
      Component,
      Dialog,
      DialogSize,
      Image,
      Input,
      InputStyle,
      Mounted,
      Node,
      Scroll,
      Select,
      SelectEntry,
      Space,
      Stack,
      Text,
      TextStyle,
      Toggle,
      UiError,
      open_dialog,
   },
};

const ROOT: u32 = 20;
pub const CLOSE: u32 = 21;
pub const TABS: u32 = 22;
pub const TEXT: u32 = 23;
pub const PRESET: u32 = 24;
pub const ADD: u32 = 25;
pub const UNFILTER: u32 = 26;
pub const RUN: u32 = 27;
pub const SAVE: u32 = 28;
pub const CANCEL: u32 = 29;
pub const NAME: u32 = 30;
pub const CREATE: u32 = 31;
pub const RENAMED: u32 = 32;
pub const INTERVAL: u32 = 33;
pub const SHUFFLE: u32 = 34;
pub const AUTO: u32 = 35;
pub const CLEAR: u32 = 36;
pub const EDIT_TEXT: u32 = 37;
pub const EDIT_PRESET: u32 = 38;
/// The four status types, in `Kind::ALL` order.
pub const KINDS: u32 = 40;
pub const EDIT_KINDS: u32 = 50;
/// Buttons on a row: the base, `ACTS` per row, and the act.
pub const STATUSES: u32 = 1_000;
pub const PRESETS: u32 = 1_000_000;
pub const ACTS: u32 = 8;
pub const EDIT: u32 = 0;
pub const DELETE: u32 = 1;
pub const EXPAND: u32 = 2;
pub const PLAY: u32 = 3;

/// The entry that means no preset.
pub const NONE: &str = "";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
   #[default]
   Statuses,
   Presets,
   Settings,
   Info,
}

impl Tab {
   const ALL: [(Self, &'static str); 4] = [
      (Self::Statuses, "Statuses"),
      (Self::Presets, "Presets"),
      (Self::Settings, "Settings"),
      (Self::Info, "Info"),
   ];

   fn label(self) -> &'static str {
      Self::ALL.iter().find(|(tab, _)| *tab == self).map_or("", |(_, label)| label)
   }

   pub fn read(label: &str) -> Option<Self> {
      Self::ALL.iter().find(|(_, each)| *each == label).map(|(tab, _)| *tab)
   }
}

/// A status being typed, new or edited.
#[derive(Clone, Default)]
pub struct Draft {
   pub text:   String,
   pub preset: String,
   pub kind:   Kind,
}

impl Draft {
   pub fn of(status: &Status) -> Self {
      Self {
         text:   logic::typed(status),
         preset: status.preset.clone().unwrap_or_default(),
         kind:   status.kind.unwrap_or_default(),
      }
   }

   /// None while there is neither text nor an emoji.
   pub fn status(&self) -> Option<Status> {
      let (text, emoji) = logic::parse_emoji(self.text.trim());
      (!text.is_empty() || emoji.is_some()).then(|| Status {
         text,
         emoji,
         preset: (!self.preset.is_empty()).then(|| self.preset.clone()),
         kind: Some(self.kind),
      })
   }
}

/// What the window shows besides the saved lists.
#[derive(Default)]
pub struct View {
   pub tab:      Tab,
   pub draft:    Draft,
   pub edit:     Option<(usize, Draft)>,
   /// Only statuses of this preset are listed.
   pub filter:   Option<String>,
   pub name:     String,
   pub rename:   Option<(String, String)>,
   pub expanded: Option<String>,
   pub me:       (String, String),
}

pub struct Data {
   pub statuses: Vec<Status>,
   pub presets:  Vec<Preset>,
   pub options:  Options,
   /// The preset that is running, or none inside for all of them.
   pub running:  Option<Option<String>>,
}

pub struct Window {
   _dialog: Mounted,
   root:    Node,
   tabs:    Node,
   body:    Option<Node>,
   /// The preview's holder and what is in it.
   preview: Option<(Node, Node)>,
   pub view: View,
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack { gap, align, wrap: false }
}

fn row(gap: Space) -> Result<Node, UiError> {
   Node::create(ROOT, &Component::Row(Stack { wrap: true, ..stack(gap, Align::Center) }))
}

fn column(gap: Space) -> Result<Node, UiError> {
   Node::create(ROOT, &Component::Column(stack(gap, Align::Stretch)))
}

fn line(value: &str, style: TextStyle) -> Result<Node, UiError> {
   tinted(value, style, None)
}

fn tinted(value: &str, style: TextStyle, color: Option<u32>) -> Result<Node, UiError> {
   Node::create(ROOT, &Component::Text(Text { value: value.to_owned(), style, color }))
}

fn button(tag: u32, label: &str, style: ButtonStyle, active: bool) -> Result<Node, UiError> {
   Node::create(tag, &Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style,
      active,
      disabled: false,
   }))
}

fn input(tag: u32, initial: &str, placeholder: &str) -> Result<Node, UiError> {
   Node::create(tag, &Component::Input(Input {
      initial:     initial.to_owned(),
      placeholder: placeholder.to_owned(),
      style:       InputStyle::Plain,
      multiline:   false,
   }))
}

fn toggle(tag: u32, label: &str, on: bool) -> Result<Node, UiError> {
   Node::create(tag, &Component::Toggle(Toggle { label: label.to_owned(), on }))
}

/// A picture, left out when it can't load.
fn picture(into: &Node, url: String, size: u32) {
   if let Ok(image) = Node::create(ROOT, &Component::Image(Image { url, width: size, height: size })) {
      into.insert(&image, None);
   }
}

fn emoji(into: &Node, emoji: Option<&Emoji>) -> Result<(), UiError> {
   if let Some(emoji) = emoji {
      match emoji.url() {
         Some(url) => picture(into, url, 20),
         None => into.insert(&line(&emoji.name, TextStyle::Body)?, None),
      }
   }
   Ok(())
}

fn preset_select(tag: u32, presets: &[Preset], selected: &str) -> Result<Node, UiError> {
   let none = SelectEntry { value: NONE.to_owned(), label: "None".to_owned() };
   let entries = presets.iter().map(|preset| SelectEntry { value: preset.name.clone(), label: preset.name.clone() });
   Node::create_select(tag, &Select {
      entries:  std::iter::once(none).chain(entries).collect(),
      selected: Some(selected.to_owned()),
   })
}

fn kinds(base: u32, on: Kind) -> Result<Node, UiError> {
   let holder = row(Space::Sm)?;
   for (at, kind) in (0u32..).zip(Kind::ALL) {
      holder.insert(&tinted("\u{25CF}", TextStyle::Body, Some(kind.colour()))?, None);
      holder.insert(&button(base + at, kind.label(), ButtonStyle::Pill, kind == on)?, None);
   }
   Ok(holder)
}

/// Opens the empty window. `draw` fills it.
pub fn open(me: (String, String)) -> Result<Window, UiError> {
   let root = column(Space::Md)?;
   let tabs = Node::create_segmented(TABS, &tabs(Tab::Statuses))?;
   root.insert(&tabs, None);
   let footer = Node::create(ROOT, &Component::Row(stack(Space::Sm, Align::End)))?;
   footer.insert(&button(CLOSE, "Close", ButtonStyle::Secondary, false)?, None);
   let dialog = Dialog {
      title:    "Animated Status".to_owned(),
      subtitle: None,
      size:     DialogSize::Large,
   };
   let mounted = open_dialog(&dialog, &root, Some(&footer))?;
   Ok(Window {
      _dialog: mounted,
      root,
      tabs,
      body: None,
      preview: None,
      view: View { me, ..View::default() },
   })
}

fn tabs(on: Tab) -> Select {
   Select {
      entries:  Tab::ALL.iter().map(|(_, label)| SelectEntry { value: (*label).to_owned(), label: (*label).to_owned() }).collect(),
      selected: Some(on.label().to_owned()),
   }
}

/// Whether `tag` is the window itself, which Discord tells when it closes.
pub const fn is_root(tag: u32) -> bool {
   tag == ROOT
}

/// Which row and act `tag` is, for rows that start at `base`.
pub fn at(base: u32, tag: u32) -> Option<(usize, u32)> {
   let rest = tag.checked_sub(base)?;
   Some(((rest / ACTS) as usize, rest % ACTS))
}

impl Window {
   pub fn draw(&mut self, data: &Data) -> Result<(), UiError> {
      self.tabs.update_segmented(&tabs(self.view.tab))?;
      let body = Node::create(ROOT, &Component::Scroll(Scroll { max_height: Some(560), columns: 1 }))?;
      self.preview = None;
      match self.view.tab {
         Tab::Statuses => self.statuses(&body, data)?,
         Tab::Presets => self.presets(&body, data)?,
         Tab::Settings => settings(&body, data)?,
         Tab::Info => info(&body)?,
      }
      if let Some(old) = self.body.take() {
         self.root.remove(&old);
      }
      self.root.insert(&body, None);
      self.body = Some(body);
      Ok(())
   }

   /// Redraws only the preview, so the text field keeps its cursor.
   pub fn redraw_preview(&mut self) -> Result<(), UiError> {
      let card = self.card()?;
      if let Some((holder, old)) = &mut self.preview {
         holder.remove(old);
         holder.insert(&card, None);
         *old = card;
      }
      Ok(())
   }

   fn card(&self) -> Result<Node, UiError> {
      let draft = self.view.edit.as_ref().map_or(&self.view.draft, |(_, draft)| draft);
      let (text, shown) = logic::parse_emoji(&draft.text);
      let card = row(Space::Md)?;
      picture(&card, self.view.me.1.clone(), 40);
      let words = column(Space::Xs)?;
      let name = row(Space::Xs)?;
      name.insert(&tinted("\u{25CF}", TextStyle::Body, Some(draft.kind.colour()))?, None);
      name.insert(&line(&self.view.me.0, TextStyle::Label)?, None);
      words.insert(&name, None);
      let status = row(Space::Xs)?;
      emoji(&status, shown.as_ref())?;
      if text.is_empty() {
         status.insert(&line("Set a status...", TextStyle::Muted)?, None);
      } else {
         status.insert(&line(&text, TextStyle::Body)?, None);
      }
      words.insert(&status, None);
      card.insert(&words, None);
      Ok(card)
   }

   fn statuses(&mut self, body: &Node, data: &Data) -> Result<(), UiError> {
      let holder = column(Space::Xs)?;
      holder.insert(&line("LIVE PREVIEW", TextStyle::Label)?, None);
      let card = self.card()?;
      holder.insert(&card, None);
      body.insert(&holder, None);
      self.preview = Some((holder, card));

      let view = &self.view;
      body.insert(&line("Add New Status", TextStyle::Heading)?, None);
      body.insert(
         &line("Enter your status text or paste a Discord emoji (e.g., <:emoji:123456789>)", TextStyle::Muted)?,
         None,
      );
      body.insert(&input(TEXT, &view.draft.text, "Enter status text or paste emoji...")?, None);
      if !data.presets.is_empty() {
         body.insert(&line("Preset (optional)", TextStyle::Label)?, None);
         body.insert(&preset_select(PRESET, &data.presets, &view.draft.preset)?, None);
      }
      body.insert(&line("Discord Status Type", TextStyle::Label)?, None);
      body.insert(&kinds(KINDS, view.draft.kind)?, None);
      body.insert(&button(ADD, "Add Status", ButtonStyle::Primary, false)?, None);

      if let Some(filter) = &view.filter {
         let bar = row(Space::Sm)?;
         bar.insert(&line(&format!("Filtered by preset: {filter}"), TextStyle::Body)?, None);
         bar.insert(&button(UNFILTER, "Clear Filter", ButtonStyle::Secondary, false)?, None);
         body.insert(&bar, None);
      }
      let shown: Vec<(u32, &Status)> = (0u32..)
         .zip(&data.statuses)
         .filter(|(_, status)| view.filter.is_none() || status.preset == view.filter)
         .collect();
      let title = row(Space::Sm)?;
      title.insert(&line(&format!("Your Statuses ({})", shown.len()), TextStyle::Heading)?, None);
      let (label, style) = if data.running.is_some() { ("Stop", ButtonStyle::Danger) } else { ("Start", ButtonStyle::Primary) };
      title.insert(&button(RUN, label, style, false)?, None);
      body.insert(&title, None);
      if shown.is_empty() {
         body.insert(&line("No statuses yet", TextStyle::Label)?, None);
         body.insert(&line("Add your first status above to get started!", TextStyle::Muted)?, None);
      }
      for (at, status) in shown {
         match &view.edit {
            Some((edited, draft)) if *edited == at as usize => {
               let form = column(Space::Sm)?;
               form.insert(&input(EDIT_TEXT, &draft.text, "Status text...")?, None);
               if !data.presets.is_empty() {
                  form.insert(&preset_select(EDIT_PRESET, &data.presets, &draft.preset)?, None);
               }
               form.insert(&kinds(EDIT_KINDS, draft.kind)?, None);
               let acts = row(Space::Sm)?;
               acts.insert(&button(SAVE, "Save", ButtonStyle::Primary, false)?, None);
               acts.insert(&button(CANCEL, "Cancel", ButtonStyle::Secondary, false)?, None);
               form.insert(&acts, None);
               body.insert(&form, None);
            },
            _ => {
               let item = status_row(status, true)?;
               let base = STATUSES + at * ACTS;
               item.insert(&button(base + EDIT, "Edit", ButtonStyle::Ghost, false)?, None);
               item.insert(&button(base + DELETE, "Delete", ButtonStyle::Danger, false)?, None);
               body.insert(&item, None);
            },
         }
      }
      Ok(())
   }

   fn presets(&self, body: &Node, data: &Data) -> Result<(), UiError> {
      let view = &self.view;
      body.insert(&line("Presets", TextStyle::Heading)?, None);
      body.insert(
         &line(
            "Create presets to organize your statuses. Add statuses to presets through the optional Preset field when adding/editing statuses in the Statuses tab. Click Run to cycle through all statuses in a preset.",
            TextStyle::Muted,
         )?,
         None,
      );
      body.insert(&input(NAME, &view.name, "New preset name...")?, None);
      body.insert(&button(CREATE, "Create", ButtonStyle::Primary, false)?, None);
      if data.presets.is_empty() {
         body.insert(&line("No presets yet", TextStyle::Label)?, None);
         body.insert(&line("Create a preset above, then add statuses to it in the Statuses tab", TextStyle::Muted)?, None);
      }
      for (at, preset) in (0u32..).zip(&data.presets) {
         if let Some((id, name)) = &view.rename
            && *id == preset.id
         {
            body.insert(&input(RENAMED, name, "Preset name...")?, None);
            let acts = row(Space::Sm)?;
            acts.insert(&button(SAVE, "Save", ButtonStyle::Primary, false)?, None);
            acts.insert(&button(CANCEL, "Cancel", ButtonStyle::Secondary, false)?, None);
            body.insert(&acts, None);
            continue;
         }
         let base = PRESETS + at * ACTS;
         let inside: Vec<(u32, &Status)> = (0u32..).zip(&data.statuses).filter(|(_, status)| status.preset.as_ref() == Some(&preset.name)).collect();
         let runs = data.running.as_ref().is_some_and(|running| running.as_ref() == Some(&preset.name));
         let open = view.expanded.as_ref() == Some(&preset.id);
         let item = row(Space::Sm)?;
         emoji(&item, preset.emoji.as_ref())?;
         let name = if runs { format!("{} \u{2022} Running", preset.name) } else { preset.name.clone() };
         item.insert(&line(&name, TextStyle::Label)?, None);
         let count = format!("{} status{}", inside.len(), if inside.len() == 1 { "" } else { "es" });
         item.insert(&button(base + EXPAND, &count, ButtonStyle::Pill, open)?, None);
         let (label, style) = if runs { ("Stop", ButtonStyle::Danger) } else { ("Run", ButtonStyle::Primary) };
         item.insert(&button(base + PLAY, label, style, false)?, None);
         item.insert(&button(base + EDIT, "Rename", ButtonStyle::Ghost, false)?, None);
         item.insert(&button(base + DELETE, "Delete", ButtonStyle::Danger, false)?, None);
         body.insert(&item, None);
         if open {
            for (at, status) in inside {
               let item = status_row(status, false)?;
               item.insert(&button(STATUSES + at * ACTS + DELETE, "Delete", ButtonStyle::Danger, false)?, None);
               body.insert(&item, None);
            }
         }
      }
      Ok(())
   }
}

fn status_row(status: &Status, tagged: bool) -> Result<Node, UiError> {
   let item = row(Space::Sm)?;
   item.insert(&tinted("\u{25CF}", TextStyle::Body, Some(status.kind.unwrap_or_default().colour()))?, None);
   emoji(&item, status.emoji.as_ref())?;
   if status.text.is_empty() {
      item.insert(&line("No text", TextStyle::Muted)?, None);
   } else {
      item.insert(&line(&status.text, TextStyle::Body)?, None);
   }
   if tagged && let Some(preset) = &status.preset {
      item.insert(&line(preset, TextStyle::Label)?, None);
   }
   Ok(item)
}

fn settings(body: &Node, data: &Data) -> Result<(), UiError> {
   let seconds = data.options.wait();
   body.insert(&line("Animation Settings", TextStyle::Heading)?, None);
   body.insert(&line("Cycle Interval", TextStyle::Label)?, None);
   body.insert(
      &line("How long to wait before changing to the next status (5s - 5min, default 10s)", TextStyle::Muted)?,
      None,
   );
   body.insert(&input(INTERVAL, &logic::format_interval(seconds), "10s or 1m 30s")?, None);
   if seconds < 10 {
      body.insert(
         &line(
            "Warning: Intervals below 10 seconds may not display correctly on all clients and could trigger rate limits.",
            TextStyle::Body,
         )?,
         None,
      );
   }
   body.insert(&toggle(SHUFFLE, "Shuffle Statuses", data.options.shuffle)?, None);
   body.insert(&line("Randomize the order in which statuses appear", TextStyle::Muted)?, None);
   body.insert(&toggle(AUTO, "Auto-start on Discord Load", data.options.auto)?, None);
   body.insert(&line("Automatically start cycling when Discord launches", TextStyle::Muted)?, None);
   let count = data.statuses.len();
   if count > 0 {
      body.insert(&line("Danger Zone", TextStyle::Heading)?, None);
      let word = if count == 1 { "status" } else { "statuses" };
      body.insert(&line(&format!("This will permanently delete all {count} configured {word}."), TextStyle::Muted)?, None);
      body.insert(&button(CLEAR, "Clear All Statuses", ButtonStyle::Danger, false)?, None);
   }
   Ok(())
}

fn info(body: &Node) -> Result<(), UiError> {
   for (value, style) in [
      ("About Animated Status", TextStyle::Heading),
      ("Animated Status automatically cycles through custom status messages at a set interval. You can add emojis, organize statuses into presets, and even set your Discord status type (Online, Idle, DND, Invisible) for each status.", TextStyle::Muted),
      ("How to add Discord emojis", TextStyle::Heading),
      ("Paste the full code of a Nitro or custom Discord emoji, like <:emoji:123>, in front of your text. Standard emojis go straight in the text.", TextStyle::Muted),
      ("Examples:", TextStyle::Label),
      ("<:thonk:802706903324743690> My status text", TextStyle::Code),
      ("<a:pepe_spin:805406289152989204> Animated emoji", TextStyle::Code),
      ("Cycle Interval", TextStyle::Heading),
      ("Set how often statuses change (5s minimum, 5min maximum). Default is 10 seconds.", TextStyle::Muted),
      ("Warning: Short Intervals", TextStyle::Heading),
      ("Intervals below 10 seconds are not recommended. Rapid status changes may not display correctly on all Discord clients and could trigger rate limits.", TextStyle::Muted),
      ("Presets", TextStyle::Heading),
      ("Create presets to organize your statuses. Add statuses to presets through the optional Preset field when adding/editing statuses in the Statuses tab. Click Run on a preset to cycle through all its statuses.", TextStyle::Muted),
      ("Made by shxdes69 \u{2022} Ver 2.1", TextStyle::Muted),
   ] {
      body.insert(&line(value, style)?, None);
   }
   Ok(())
}
