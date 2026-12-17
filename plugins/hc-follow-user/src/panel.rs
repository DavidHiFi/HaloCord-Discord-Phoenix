//! The "Follow User" panel: who you follow, your pins, and who sits in voice.

use crate::{
   logic,
   sunbird::plugin::ui::{
      Align,
      Button,
      ButtonStyle,
      Component,
      Dialog,
      DialogSize,
      Image,
      Mounted,
      Node,
      Scroll,
      Space,
      Stack,
      Text,
      TextStyle,
      UiError,
      open_dialog,
   },
};

/// Tags of a row's buttons: `ROWS + row * ACTS + act`.
pub const ROWS: u32 = 1000;
const ACTS: u32 = 8;
/// Most people one list draws.
pub const MOST: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
   Join,
   Follow,
   Unfollow,
   Unpin,
}

impl Act {
   const ALL: [Self; 4] = [Self::Join, Self::Follow, Self::Unfollow, Self::Unpin];

   fn look(self) -> (&'static str, ButtonStyle) {
      match self {
         Self::Join => ("Join", ButtonStyle::Primary),
         Self::Follow => ("Follow", ButtonStyle::Secondary),
         Self::Unfollow => ("Unfollow", ButtonStyle::Danger),
         Self::Unpin => ("Unpin", ButtonStyle::Secondary),
      }
   }
}

pub struct Entry {
   pub id:     u64,
   pub name:   String,
   pub avatar: String,
   /// Where they sit, or none when they are out of voice.
   pub place:  Option<String>,
}

pub struct Lists {
   pub target:  Option<u64>,
   pub current: Option<Entry>,
   pub pinned:  Vec<Entry>,
   pub friends: Vec<Entry>,
   /// None while the setting for it is off.
   pub others:  Option<Vec<Entry>>,
   /// How many more non-friends are in voice than `others` holds.
   pub more:    usize,
   pub rules:   [(&'static str, bool); 6],
}

pub struct Panel {
   _dialog: Mounted,
   root:    Node,
   list:    Option<Node>,
   /// Who each drawn row is.
   people:  Vec<u64>,
}

fn stack(gap: Space, align: Align) -> Stack {
   Stack { gap, align, wrap: false }
}

fn line(tag: u32, value: String, style: TextStyle) -> Result<Node, UiError> {
   Node::create(tag, &Component::Text(Text { value, style, color: None }))
}

fn button(tag: u32, label: &str, style: ButtonStyle) -> Result<Node, UiError> {
   Node::create(tag, &Component::Button(Button {
      label: label.to_owned(),
      icon: None,
      style,
      active: false,
      disabled: false,
   }))
}

/// Opens the empty panel. `draw` fills it.
pub fn open(tag: u32, close: u32) -> Result<Panel, UiError> {
   let root = Node::create(tag, &Component::Column(stack(Space::Md, Align::Stretch)))?;
   let footer = Node::create(tag, &Component::Row(stack(Space::Sm, Align::End)))?;
   footer.insert(&button(close, "Close", ButtonStyle::Secondary)?, None);
   let dialog = Dialog {
      title:    "Follow User".to_owned(),
      subtitle: None,
      size:     DialogSize::Medium,
   };
   let mounted = open_dialog(&dialog, &root, Some(&footer))?;
   Ok(Panel {
      _dialog: mounted,
      root,
      list: None,
      people: Vec::new(),
   })
}

impl Panel {
   /// Who and what a row's button is for.
   pub fn pressed(&self, tag: u32) -> Option<(u64, Act)> {
      let at = tag.checked_sub(ROWS)?;
      let person = *self.people.get((at / ACTS) as usize)?;
      Some((person, *Act::ALL.get((at % ACTS) as usize)?))
   }

   pub fn draw(&mut self, tag: u32, lists: &Lists) -> Result<(), UiError> {
      let mut page = Page {
         tag,
         list: Node::create(tag, &Component::Scroll(Scroll { max_height: Some(520), columns: 1 }))?,
         people: Vec::new(),
         target: lists.target,
      };
      page.heading("Currently Following".to_owned())?;
      match &lists.current {
         Some(entry) => page.entry(entry, &[Act::Join, Act::Unfollow])?,
         None => page.muted("Not following anyone. Right-click a user to follow, or pick a friend below.")?,
      }
      page.section("Pinned Users", &lists.pinned, 0, true, r#"No pinned users. Right-click a user and choose "Pin to Follow Panel"."#)?;
      page.section("Friends in Voice", &lists.friends, 0, false, "No friends are currently in voice.")?;
      if let Some(others) = &lists.others {
         page.section("Non-Friends in Voice", others, lists.more, false, "No non-friends are currently in voice.")?;
      }
      page.heading("Active Settings".to_owned())?;
      for (label, on) in lists.rules {
         page.muted(&format!("{label}: {}", if on { "On" } else { "Off" }))?;
      }
      if let Some(old) = self.list.take() {
         self.root.remove(&old);
      }
      self.root.insert(&page.list, None);
      self.people = page.people;
      self.list = Some(page.list);
      Ok(())
   }
}

/// The list being drawn.
struct Page {
   tag:    u32,
   list:   Node,
   people: Vec<u64>,
   target: Option<u64>,
}

impl Page {
   fn heading(&self, text: String) -> Result<(), UiError> {
      self.list.insert(&line(self.tag, text, TextStyle::Label)?, None);
      Ok(())
   }

   fn muted(&self, text: &str) -> Result<(), UiError> {
      self.list.insert(&line(self.tag, text.to_owned(), TextStyle::Muted)?, None);
      Ok(())
   }

   fn section(&mut self, title: &str, entries: &[Entry], more: usize, pinned: bool, empty: &str) -> Result<(), UiError> {
      self.heading(format!("{title} ({})", entries.len() + more))?;
      if entries.is_empty() {
         return self.muted(empty);
      }
      for entry in entries.iter().take(MOST) {
         let follow = if self.target == Some(entry.id) { Act::Unfollow } else { Act::Follow };
         let acts: &[Act] = if pinned { &[Act::Join, follow, Act::Unpin] } else { &[Act::Join, follow] };
         self.entry(entry, acts)?;
      }
      let hidden = more + entries.len().saturating_sub(MOST);
      if hidden > 0 {
         self.muted(&format!("and {hidden} more"))?;
      }
      Ok(())
   }

   fn entry(&mut self, entry: &Entry, acts: &[Act]) -> Result<(), UiError> {
      let row = Node::create(self.tag, &Component::Row(stack(Space::Md, Align::Center)))?;
      let image = Image {
         url:    logic::avatar(entry.id, &entry.avatar, 80),
         width:  40,
         height: 40,
      };
      // The name still shows when the picture can't load.
      if let Ok(picture) = Node::create(self.tag, &Component::Image(image)) {
         row.insert(&picture, None);
      }
      let words = Node::create(self.tag, &Component::Column(stack(Space::Xs, Align::Start)))?;
      words.insert(&line(self.tag, entry.name.clone(), TextStyle::Body)?, None);
      let place = entry.place.clone().unwrap_or_else(|| "Not in voice right now".to_owned());
      words.insert(&line(self.tag, place, TextStyle::Muted)?, None);
      row.insert(&words, None);
      let base = ROWS + self.people.len() as u32 * ACTS;
      for &act in acts.iter().filter(|act| **act != Act::Join || entry.place.is_some()) {
         let (label, style) = act.look();
         row.insert(&button(base + act as u32, label, style)?, None);
      }
      self.people.push(entry.id);
      self.list.insert(&row, None);
      Ok(())
   }
}
