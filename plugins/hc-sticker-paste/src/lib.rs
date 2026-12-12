mod logic;

use std::{
   cell::RefCell,
   collections::{
      HashMap,
      VecDeque,
   },
};

use exports::sunbird::plugin::{
   messages_handler::Verdict,
   ui_handler,
};
use sunbird::plugin::{
   discord_write::{
      Write,
      WriteMethod,
      send as post,
   },
   host::{
      defer,
      now,
      sleep,
   },
   messages::{
      PickHook,
      SendHook,
      hook_send,
      hook_sticker_picks,
   },
   types::{
      Icon,
      Place,
   },
   ui::{
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      copy,
      current_place,
      mount,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "together",
      title = "Send with your next message",
      description = "Put staged stickers on your next message. Off sends your message as usual and the stickers right after it, which keeps replies as replies",
      default = true
   )]
   together:   bool,
   #[setting(key = "most", title = "Stickers per message", description = "How many stickers can wait at once, from 1 to 3", default = 3.0)]
   most:       f64,
   #[setting(key = "rollOver", title = "Swap out the oldest", description = "When the list is full, a new pick replaces the oldest one", default = false)]
   roll:       bool,
   #[setting(key = "button", title = "Show the button", description = "Put a button by the message box while stickers wait", default = true)]
   button:     bool,
   #[setting(key = "buttonSends", title = "Button sends", description = "Pressing the button sends the stickers alone. Off makes it clear them instead", default = true)]
   sends:      bool,
   #[setting(key = "clearAfter", title = "Forget after", description = "Minutes before staged stickers are dropped unsent, or 0 to keep them", default = 0.0)]
   clear_after: f64,
   #[setting(key = "announce", title = "Say what happened", description = "Show a toast when a sticker is staged or taken off", default = true)]
   announce:   bool,
}

const PICK: u32 = 1;
const SEND: u32 = 2;
const BUTTON: u32 = 3;
const LATER: u32 = 4;

const ICON: &str = concat!(
   r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" "#,
   r#"stroke-linecap="round" stroke-linejoin="round"><path d="M15 3H6a3 3 0 0 0-3 3v12a3 3 0 0 0 3 3h7l8-8V6a3 3 0 0 0-3-3z"/>"#,
   r#"<path d="M13 21v-5a3 3 0 0 1 3-3h5"/><path d="M8.5 10h.01M14.5 10h.01M9 14.5c1.6 1.3 3.4 1.3 5 0"/></svg>"#
);

/// Discord's first second, for building a nonce like the client's own.
const DISCORD_EPOCH: u64 = 1_420_070_400_000;

struct Staged {
   stickers: Vec<u64>,
   at:       u64,
}

struct Outgoing {
   channel:  u64,
   text:     String,
   stickers: Vec<u64>,
   /// Milliseconds to wait first, so Discord's own send of the text lands before the stickers.
   wait:     u32,
}

#[derive(Default)]
struct State {
   staged:   HashMap<u64, Staged>,
   outgoing: VecDeque<Outgoing>,
   button:   Option<(Node, Mounted)>,
   _picks:   Option<PickHook>,
   _send:    Option<SendHook>,
}

thread_local! {
   static STATE: RefCell<State> = RefCell::new(State::default());
}

fn nonce() -> u64 {
   now().saturating_sub(DISCORD_EPOCH) << 22
}

/// The stickers staged for `channel`, dropping them first when they waited too long.
fn staged(channel: u64, options: &Options) -> Vec<u64> {
   STATE.with_borrow_mut(|state| {
      let old = state.staged.get(&channel).is_some_and(|staged| logic::expired(staged.at, now(), options.clear_after));
      if old {
         state.staged.remove(&channel);
      }
      state.staged.get(&channel).map(|staged| staged.stickers.clone()).unwrap_or_default()
   })
}

fn look(count: usize, sends: bool) -> Component {
   Component::Button(Button {
      label:    logic::label(count, sends),
      icon:     Some(Icon::Svg(ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   count > 0,
      disabled: count == 0,
   })
}

/// Shows the button while `count` stickers wait in the channel on screen, and hides it after.
fn show_button(count: usize, options: &Options) {
   STATE.with_borrow_mut(|state| {
      if !options.button || count == 0 {
         state.button = None;
         return;
      }
      if let Some((node, _)) = &state.button {
         let _ = node.update(&look(count, options.sends));
         return;
      }
      if let Ok(node) = Node::create(BUTTON, &look(count, options.sends))
         && let Ok(mounted) = mount(Slot::ComposerActions.name(), &node)
      {
         state.button = Some((node, mounted));
      }
   });
}

fn take(channel: u64) -> Vec<u64> {
   STATE.with_borrow_mut(|state| state.staged.remove(&channel).map(|staged| staged.stickers).unwrap_or_default())
}

async fn deliver(outgoing: Outgoing) {
   if outgoing.wait > 0 {
      sleep(outgoing.wait).await;
   }
   let write = Write {
      method: WriteMethod::Post,
      path:   format!("/channels/{}/messages", outgoing.channel),
      body:   Some(logic::body(&outgoing.text, &outgoing.stickers, nonce())),
   };
   let why = match post(write).await {
      Ok(response) if (200..300).contains(&response.status) => return,
      Ok(response) => format!("Discord said {}", response.status),
      Err(err) => format!("{err:?}"),
   };
   let back = STATE.with_borrow_mut(|state| {
      if state.staged.contains_key(&outgoing.channel) {
         return false;
      }
      state.staged.insert(outgoing.channel, Staged { stickers: outgoing.stickers.clone(), at: now() });
      true
   });
   if !outgoing.text.trim().is_empty() {
      copy(&outgoing.text);
   }
   let kept = if back { " The stickers are staged again." } else { "" };
   let copied = if outgoing.text.trim().is_empty() { "" } else { " Your message is copied, so you can paste it back." };
   toast(&format!("Sticker Paste could not send ({why}).{copied}{kept}"));
}

struct StickerPaste;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [messages, discord_write],
   enabled: false,
   description: "Picking a sticker stages it for your next message instead of sending it at once",
   version: "0.1.0",
   author: "HaloCord (from Equicord's StickerPaste)",
)]
impl Plugin for StickerPaste {
   async fn init() -> Result<(), String> {
      STATE.with_borrow_mut(|state| {
         state._picks = Some(hook_sticker_picks(PICK));
         state._send = Some(hook_send(SEND));
      });
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      let count = current_place().channel.map_or(0, |channel| staged(channel, &options).len());
      show_button(count, &options);
   }

   fn sticker_picked(_tag: u32, sticker: u64, place: Place) -> bool {
      let Some(channel) = place.channel else {
         return false;
      };
      let options = Options::load();
      let mut stickers = staged(channel, &options);
      let picked = logic::pick(&mut stickers, sticker, logic::most(options.most), options.roll);
      let count = stickers.len();
      STATE.with_borrow_mut(|state| {
         if stickers.is_empty() {
            state.staged.remove(&channel);
         } else {
            state.staged.insert(channel, Staged { stickers, at: now() });
         }
      });
      show_button(count, &options);
      if options.announce {
         match picked {
            logic::Pick::Added if options.together => toast("Sticker staged. It goes with your next message"),
            logic::Pick::Added => toast("Sticker staged. It goes right after your next message"),
            logic::Pick::Removed => toast("Sticker taken off"),
            logic::Pick::Full => toast("That is as many stickers as one message takes. Pick a staged one to take it off"),
         }
      } else if picked == logic::Pick::Full {
         toast("Sticker list is full");
      }
      true
   }

   fn send(_tag: u32, text: String, place: Place) -> Verdict {
      let Some(channel) = place.channel else {
         return Verdict::Keep;
      };
      let options = Options::load();
      if staged(channel, &options).is_empty() {
         return Verdict::Keep;
      }
      let stickers = take(channel);
      show_button(0, &options);
      if options.together {
         STATE.with_borrow_mut(|state| state.outgoing.push_back(Outgoing { channel, text, stickers, wait: 0 }));
         defer(LATER, channel);
         return Verdict::Drop;
      }
      STATE.with_borrow_mut(|state| state.outgoing.push_back(Outgoing { channel, text: String::new(), stickers, wait: 800 }));
      defer(LATER, channel);
      Verdict::Keep
   }

   async fn deferred(_tag: u32, _channel: u64) {
      while let Some(outgoing) = STATE.with_borrow_mut(|state| state.outgoing.pop_front()) {
         deliver(outgoing).await;
      }
   }

   async fn ui_event(_tag: u32, event: ui_handler::Event, place: Place) {
      if !matches!(event, ui_handler::Event::Press) {
         return;
      }
      let Some(channel) = place.channel else {
         return;
      };
      let options = Options::load();
      if staged(channel, &options).is_empty() {
         show_button(0, &options);
         toast("No stickers are staged here");
         return;
      }
      let stickers = take(channel);
      show_button(0, &options);
      if options.sends {
         deliver(Outgoing { channel, text: String::new(), stickers, wait: 0 }).await;
      } else if options.announce {
         toast("Staged stickers cleared");
      }
   }
}
