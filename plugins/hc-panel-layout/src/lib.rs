//! PanelLayout from TestCord: the account area's buttons, laid out the way you set them. Moves
//! them above the account card, sizes the icons and buttons, sets the gap, button style, panel
//! colour and hover colour, orders and hides buttons, gives chosen buttons a coloured fill while
//! they are on, and hides the chevrons beside Mute and Deafen.
//!
//! Its own button in the account row opens these settings.

mod logic;

use std::cell::RefCell;

use exports::sunbird::plugin::ui_handler::Event as UiEvent;
use sunbird::plugin::{
   log::{
      Level as LogLevel,
      write,
   },
   types::{
      Icon,
      Place,
   },
   ui::{
      AccountLayout,
      Button,
      ButtonStyle,
      Component,
      Mounted,
      Node,
      mount,
      open_sunbird_settings,
      set_account_layout,
      toast,
   },
};
use sunbird_sdk::Slot;

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Layout {
   #[choice(value = "default", label = "Default")]
   Default,
   #[choice(value = "split_row", label = "Plugins Top (Row)")]
   SplitRow,
   #[choice(value = "all_top", label = "All Buttons Top")]
   AllTop,
}

impl Layout {
   const fn value(self) -> &'static str {
      match self {
         Self::Default => "default",
         Self::SplitRow => "split_row",
         Self::AllTop => "all_top",
      }
   }
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Style {
   #[choice(value = "default", label = "Default (no background)")]
   Default,
   #[choice(value = "filled", label = "Rounded filled")]
   Filled,
   #[choice(value = "outlined", label = "Outlined")]
   Outlined,
   #[choice(value = "pill", label = "Pill")]
   Pill,
   #[choice(value = "square", label = "Square filled")]
   Square,
}

impl Style {
   const fn value(self) -> &'static str {
      match self {
         Self::Default => "default",
         Self::Filled => "filled",
         Self::Outlined => "outlined",
         Self::Pill => "pill",
         Self::Square => "square",
      }
   }
}

#[derive(Clone, Copy, PartialEq, Eq, sunbird_sdk::Choice)]
enum Hover {
   #[choice(value = "default", label = "Default")]
   Default,
   #[choice(value = "scale", label = "Scale up")]
   Scale,
   #[choice(value = "glow", label = "Glow")]
   Glow,
   #[choice(value = "bright", label = "Bright")]
   Bright,
   #[choice(value = "none", label = "None")]
   None,
}

impl Hover {
   const fn value(self) -> &'static str {
      match self {
         Self::Default => "default",
         Self::Scale => "scale",
         Self::Glow => "glow",
         Self::Bright => "bright",
         Self::None => "none",
      }
   }
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "userPanelLayout",
      title = "User panel layout",
      description = "Layout for user panel buttons",
      default = Layout::AllTop
   )]
   layout:           Layout,
   #[setting(key = "iconSize", title = "Icon size", description = "Icon size (px)", default = 22.0)]
   icon_size:        f64,
   #[setting(
      key = "buttonContainerSize",
      title = "Button size",
      description = "Button overall size (px)",
      default = 34.0
   )]
   button_size:      f64,
   #[setting(key = "buttonGap", title = "Button gap", description = "Gap between buttons (px)", default = 10.0)]
   gap:              f64,
   #[setting(
      key = "buttonStyle",
      title = "Button style",
      description = "Visual style of panel buttons",
      default = Style::Filled
   )]
   style:            Style,
   #[setting(
      key = "buttonRadius",
      title = "Button roundness",
      description = "Corner radius of each button (px). 0 uses the style's own",
      default = 8.0
   )]
   radius:           f64,
   #[setting(
      key = "buttonColor",
      title = "Button fill",
      description = "Fill behind each button for the filled styles (#rrggbb)",
      default = "#313244"
   )]
   fill:             String,
   #[setting(
      key = "hoverEffect",
      title = "Hover effect",
      description = "Hover effect on panel buttons",
      default = Hover::Glow
   )]
   hover:            Hover,
   #[setting(key = "glowColor", title = "Glow colour", description = "Glow hover color", default = "#89B4FA")]
   glow:             String,
   #[setting(
      key = "panelBackgroundColor",
      title = "Panel background",
      description = "Panel background color (#rrggbb, empty for Discord's own)",
      default = "#1e1e2e"
   )]
   panel:            String,
   #[setting(
      key = "panelBackgroundOpacity",
      title = "Panel background opacity",
      description = "Panel background color opacity",
      default = 25.0
   )]
   panel_opacity:    f64,
   #[setting(
      key = "hideChevrons",
      title = "Hide chevrons",
      description = "Hide dropdown chevrons next to Mute and Deafen",
      default = true
   )]
   hide_chevrons:    bool,
   #[setting(
      key = "buttonOrder",
      title = "Button order",
      description = "Plugin names in the order their buttons show, separated by commas",
      default = "game-activity-toggle, hc-random-voice, hc-force-mono, hc-lyrics-status, hc-solo-audio, hc-stereo-mode, hc-follow-user, hc-fake-voice, hc-better-user-tools, hc-stereo-guard, hc-mic-spam-guard, hc-panel-layout"
   )]
   order:            String,
   #[setting(
      key = "hiddenButtons",
      title = "Hidden buttons",
      description = "Plugin names whose buttons are hidden, separated by commas",
      default = "hc-anti-move"
   )]
   hidden:           String,
   #[setting(
      key = "colorfulButtons",
      title = "Colorful active buttons",
      description = "Plugin names whose button fills with the active colour while on, separated by commas",
      default = "hc-better-user-tools, hc-follow-user, hc-stereo-mode, hc-force-mono, hc-solo-audio, hc-anti-move"
   )]
   colorful:         String,
   #[setting(key = "activeColor", title = "Active colour", description = "Fill of a colorful button while on", default = "#5865f2")]
   active:           String,
}

const OPEN: u32 = 1;

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><rect x="3" y="3" width="8" height="10" rx="2" fill="currentColor"/><rect x="3" y="15" width="8" height="6" rx="2" fill="currentColor"/><rect x="13" y="3" width="8" height="6" rx="2" fill="currentColor"/><rect x="13" y="11" width="8" height="10" rx="2" fill="currentColor"/></svg>"#;

thread_local! {
   static HELD: RefCell<Option<Mounted>> = const { RefCell::new(None) };
   static BUTTON: RefCell<Option<(Mounted, Node)>> = const { RefCell::new(None) };
}

fn layout(options: &Options) -> AccountLayout {
   let style = options.style.value();
   let size = |value: f64| Some(value.clamp(0.0, 96.0) as f32);
   AccountLayout {
      above:           logic::above(options.layout.value()),
      hidden:          logic::names(&options.hidden),
      order:           logic::names(&options.order),
      icon_size:       size(options.icon_size),
      button_size:     size(options.button_size),
      gap:             size(options.gap),
      radius:          if options.radius > 0.0 { size(options.radius) } else { logic::radius(style) },
      fill:            if logic::filled(style) { logic::argb(&options.fill, 100.0) } else { None },
      active_fill:     logic::argb(&options.active, 100.0),
      colorful:        logic::names(&options.colorful),
      hover:           if logic::hovers(options.hover.value()) { logic::argb(&options.glow, 35.0) } else { None },
      hide_chevrons:   Some(options.hide_chevrons),
      panel_background: logic::argb(&options.panel, options.panel_opacity),
   }
}

fn apply(options: &Options) {
   // The old layout goes first so the row never holds two.
   HELD.with_borrow_mut(|held| *held = None);
   match set_account_layout(&layout(options)) {
      Ok(mounted) => HELD.with_borrow_mut(|held| *held = Some(mounted)),
      Err(err) => write(LogLevel::Warn, &format!("hc-panel-layout: the account row did not take the layout: {}", err.name())),
   }
}

fn place_button() {
   let face = Component::Button(Button {
      label:    "Panel Layout".to_owned(),
      icon:     Some(Icon::Svg(ICON.to_owned())),
      style:    ButtonStyle::Icon,
      active:   false,
      disabled: false,
   });
   let placed = Node::create(OPEN, &face).and_then(|node| Ok((mount(Slot::AccountActions.name(), &node)?, node)));
   match placed {
      Ok(pair) => BUTTON.with_borrow_mut(|held| *held = Some(pair)),
      Err(err) => write(LogLevel::Info, &format!("hc-panel-layout: no account row button: {}", err.name())),
   }
}

struct PanelLayout;

#[sunbird_sdk::plugin(
   platform: "desktop",
   settings: Options,
   description: "Customize the user panel and call control buttons layout",
   version: "0.1.0",
   author: "deracul (from TestCord's PanelLayout)",
   enabled: false,
)]
impl Plugin for PanelLayout {
   async fn init() -> Result<(), String> {
      apply(&Options::load());
      place_button();
      Ok(())
   }

   async fn setting_changed(_key: OptionsKey, options: Options) {
      apply(&options);
   }

   async fn ui_event(tag: u32, event: UiEvent, _place: Place) {
      if tag == OPEN && matches!(event, UiEvent::Press) && open_sunbird_settings(Some("hc-panel-layout")).is_err() {
         toast("Panel Layout: the settings did not open");
      }
   }
}
