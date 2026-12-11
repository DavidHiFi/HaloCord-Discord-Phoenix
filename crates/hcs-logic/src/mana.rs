//! The colour tokens Discord's native client paints with, and the Mocha colour
//! each takes. Sunbird replaces only the tokens a theme names, so every
//! surface left out keeps the base theme's colour, which on the light base is
//! white or light grey.

use crate::{
   Palette,
   States,
};

/// One colour from the theme's palette or its state set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
   /// The darkest surface: the window frame, the server list and the tab bar.
   Lowest,
   /// A side panel, the channel list or a field.
   Lower,
   /// The main chat area.
   Low,
   /// A raised surface: menus, popouts, modals and cards.
   High,
   /// Normal text and icons.
   Text,
   /// Muted text, placeholders and quiet icons.
   Muted,
   /// The accent: links, brand fills and selected marks.
   Accent,
   /// Text and icons drawn on the accent.
   OnAccent,
   /// Lines between panels, and the edge of a control at rest.
   Edge,
   /// A button's fill.
   Control,
   /// The edge of a control under the pointer.
   Hover,
   /// The edge of a control while pressed.
   Pressed,
   /// A ticked box, a chosen switch or a selected mark.
   Selected,
   /// The wash behind a row under the pointer.
   RowHover,
   /// The wash behind an open row.
   RowSelected,
   /// Delete, leave and block.
   Danger,
}

/// Every token the theme colours, and the slot it takes. A token not here
/// keeps Discord's own colour, which is right for the terminal colours, the
/// charts, the brand gradients and the semantic colours that read the same in
/// both modes.
const COLOURS: &[(&str, Slot)] = &[
   // Window and panel surfaces
   ("app-frame-background", Slot::Lowest),
   ("background-base-lowest", Slot::Lowest),
   ("background-base-lower", Slot::Lower),
   ("background-base-low", Slot::Low),
   ("background-secondary-alt", Slot::Lower),
   ("background-surface-high", Slot::High),
   ("background-surface-higher", Slot::High),
   ("background-surface-highest", Slot::High),
   ("bg-surface-raised", Slot::High),
   ("background-accent", Slot::High),
   ("background-app-launcher-card-default", Slot::High),
   ("background-app-launcher-row-default", Slot::High),
   ("background-mod-normal", Slot::High),
   ("background-mod-strong", Slot::Edge),
   ("background-mod-subtle", Slot::RowHover),
   ("background-mod-muted", Slot::RowHover),
   ("blur-fallback", Slot::Lower),
   ("blur-fallback-pressed", Slot::Lowest),
   ("theme-locked-blur-fallback", Slot::Lower),
   ("legacy-blur-fallback-default", Slot::Lower),
   ("card-background-default", Slot::High),
   ("card-primary-pressed-bg", Slot::Lower),
   ("card-secondary-pressed-bg", Slot::Lower),
   ("card-secondary-background-active", Slot::RowSelected),
   ("card-border-default", Slot::Edge),
   ("channel-background-default", Slot::Lower),
   ("panel-bg", Slot::Lower),
   ("standalone-channel-content-background", Slot::Lower),
   ("standalone-channel-header-border", Slot::Edge),
   ("tab-bar-background", Slot::Lowest),
   ("voice-channel-user-limit-background", Slot::Lowest),
   ("voice-channel-user-limit-accent-background", Slot::Edge),
   ("voice-channel-user-limit-icon", Slot::Muted),
   ("voice-channel-user-limit-text", Slot::Muted),
   ("home-background", Slot::Lower),

   // Chat, composer and chat inputs
   ("chat-background", Slot::Lower),
   ("chat-background-default", Slot::Low),
   ("chat-banner-bg", Slot::High),
   ("chat-swipe-to-reply-background", Slot::Lower),
   ("chat-border", Slot::Edge),
   ("chat-input-icon-default-tint", Slot::Muted),
   ("chat-input-action-button-icon-default-tint", Slot::Muted),
   ("chat-input-action-icon-active-tint", Slot::Text),
   ("chat-input-send-button-active-background", Slot::Accent),
   ("chat-input-send-button-icon-active-tint", Slot::OnAccent),
   ("chat-text-muted", Slot::Muted),
   ("channeltextarea-background", Slot::Lower),
   ("channel-text-area-placeholder", Slot::Muted),
   ("channel-icon", Slot::Muted),
   ("channels-default", Slot::Muted),
   ("input-background-default", Slot::Lower),
   ("input-icon-default", Slot::Muted),
   ("input-placeholder-text-default", Slot::Muted),
   ("input-text-default", Slot::Text),
   ("input-text-error-default", Slot::Text),
   ("input-border-error-default", Slot::Danger),
   ("input-border-readonly", Slot::Edge),
   ("share-chat-input-background", Slot::Lower),
   ("redesign-input-control-active-bg", Slot::Low),
   ("redesign-button-tertiary-text", Slot::Text),
   ("redesign-button-tertiary-pressed-text", Slot::Text),
   ("redesign-button-tertiary-pressed-background", Slot::RowSelected),
   ("redesign-channel-name-text", Slot::Text),
   ("redesign-channel-name-muted-text", Slot::Muted),
   ("messages-item-channel-text-default", Slot::Muted),
   ("textbox-markdown-syntax", Slot::Muted),

   // Cards, embeds, modals and popouts
   ("embed-background", Slot::High),
   ("embed-background-alternate", Slot::High),
   ("modal-background", Slot::High),
   ("modal-footer-background", Slot::High),
   ("tablerow-icon-color-default", Slot::Muted),
   ("tab-label-text-focused", Slot::Text),
   ("tab-label-text-default", Slot::Muted),
   ("tabs-indicator-overlay", Slot::Text),
   ("custom-status-bubble-bg", Slot::High),
   ("guild-notifications-bottom-sheet-pill-background", Slot::High),
   ("guild-profile-banner-background-default", Slot::High),
   ("user-profile-activity-toolbar-background", Slot::High),
   ("user-profile-gradient-background", Slot::Lower),
   ("user-profile-note-background-focus", Slot::Lower),
   ("user-profile-overlay-background", Slot::High),
   ("user-profile-toolbar-background", Slot::High),
   ("user-profile-border", Slot::Edge),
   ("user-profile-toolbar-border", Slot::Edge),
   ("user-profile-about-me-heading-text", Slot::Text),
   ("profile-gradient-note-background", Slot::High),
   ("profile-gradient-role-pill-background", Slot::High),
   ("profile-gradient-role-pill-border", Slot::Edge),
   ("profile-gradient-section-box", Slot::High),
   ("background-code", Slot::Lower),

   // Text and icons
   ("text-default", Slot::Text),
   ("text-strong", Slot::Text),
   ("text-muted", Slot::Muted),
   ("text-subtle", Slot::Muted),
   ("icon-default", Slot::Text),
   ("icon-strong", Slot::Text),
   ("icon-muted", Slot::Muted),
   ("icon-subtle", Slot::Muted),
   ("icon-link", Slot::Accent),
   ("interactive-text-default", Slot::Text),
   ("interactive-text-active", Slot::Text),
   ("interactive-text-hover", Slot::Text),
   ("interactive-icon-default", Slot::Muted),
   ("interactive-icon-active", Slot::Text),
   ("interactive-icon-hover", Slot::Text),
   ("interactive-muted", Slot::Muted),
   ("mention-foreground", Slot::Accent),
   ("spine-default", Slot::Muted),
   ("thread-channel-spine", Slot::Muted),

   // Code block text
   ("text-code", Slot::Text),
   ("text-code-addition", Slot::Text),
   ("text-code-attribute", Slot::Text),
   ("text-code-builtin", Slot::Text),
   ("text-code-bullet", Slot::Text),
   ("text-code-comment", Slot::Muted),
   ("text-code-decorator", Slot::Text),
   ("text-code-deletion", Slot::Danger),
   ("text-code-error", Slot::Danger),
   ("text-code-escape", Slot::Text),
   ("text-code-keyword", Slot::Text),
   ("text-code-link", Slot::Text),
   ("text-code-namespace", Slot::Text),
   ("text-code-number", Slot::Text),
   ("text-code-operator", Slot::Text),
   ("text-code-property", Slot::Text),
   ("text-code-regexp", Slot::Text),
   ("text-code-section", Slot::Text),
   ("text-code-string", Slot::Text),
   ("text-code-tag", Slot::Text),
   ("text-code-title", Slot::Text),
   ("text-code-type", Slot::Text),
   ("text-code-variable", Slot::Text),

   // Buttons, badges and switches
   ("button-outline-primary-text", Slot::Text),
   ("badge-expressive-background", Slot::Accent),
   ("badge-expressive-border", Slot::Accent),
   ("badge-expressive-text", Slot::OnAccent),
   ("badge-inverted-background", Slot::Text),
   ("badge-inverted-border", Slot::Text),
   ("badge-inverted-text", Slot::Low),
   ("badge-secondary-text", Slot::Text),
   ("badge-common-text", Slot::Text),
   ("control-brand-foreground", Slot::Accent),
   ("control-brand-foreground-new", Slot::Accent),
   ("control-expressive-background-default", Slot::Accent),
   ("control-expressive-background-hover", Slot::Selected),
   ("control-expressive-background-active", Slot::Pressed),
   ("control-expressive-border-default", Slot::Edge),
   ("control-expressive-border-hover", Slot::Edge),
   ("control-expressive-border-active", Slot::Edge),
   ("control-expressive-icon-default", Slot::OnAccent),
   ("control-expressive-icon-hover", Slot::OnAccent),
   ("control-expressive-icon-active", Slot::OnAccent),
   ("control-expressive-text-default", Slot::OnAccent),
   ("control-expressive-text-hover", Slot::OnAccent),
   ("control-expressive-text-active", Slot::OnAccent),
   ("control-overlay-primary-background-default", Slot::High),
   ("control-overlay-primary-background-hover", Slot::High),
   ("control-overlay-primary-background-active", Slot::High),
   ("control-overlay-primary-border-default", Slot::Edge),
   ("control-overlay-primary-border-hover", Slot::Edge),
   ("control-overlay-primary-border-active", Slot::Edge),
   ("control-overlay-primary-icon-default", Slot::Text),
   ("control-overlay-primary-icon-hover", Slot::Text),
   ("control-overlay-primary-icon-active", Slot::Text),
   ("control-overlay-primary-text-default", Slot::Text),
   ("control-overlay-primary-text-hover", Slot::Text),
   ("control-overlay-primary-text-active", Slot::Text),
   ("control-icon-only-background-active", Slot::RowSelected),
   ("control-icon-only-background-hover", Slot::RowHover),
   ("control-icon-only-border-active", Slot::Edge),
   ("control-icon-only-border-hover", Slot::Edge),
   ("control-icon-only-icon-default", Slot::Muted),
   ("control-icon-only-icon-active", Slot::Text),
   ("control-icon-only-icon-hover", Slot::Text),
   ("switch-thumb-background-default", Slot::Text),
   ("switch-thumb-background-selected-default", Slot::Text),
   ("switch-thumb-icon-default", Slot::Low),
   ("checkbox-icon-active", Slot::OnAccent),
   ("radio-thumb-background-active", Slot::OnAccent),
   ("togglebutton-background-selected-active", Slot::RowSelected),

   // List rows, reactions, sliders and marks
   ("reaction-background-active", Slot::RowSelected),
   ("reaction-background-default", Slot::RowHover),
   ("reaction-background-hover", Slot::RowSelected),
   ("reaction-border-active", Slot::Edge),
   ("reaction-border-default", Slot::Edge),
   ("reaction-border-hover", Slot::Edge),
   ("reaction-text-active", Slot::Text),
   ("reaction-text-hover", Slot::Text),
   ("reaction-text-default", Slot::Muted),
   ("reaction-text-reacted-default", Slot::Accent),
   ("togglebutton-icon-active", Slot::Text),
   ("togglebutton-icon-default", Slot::Text),
   ("togglebutton-icon-hover", Slot::Text),
   ("togglebutton-icon-only-icon-active", Slot::Text),
   ("togglebutton-icon-only-icon-default", Slot::Text),
   ("togglebutton-icon-only-icon-hover", Slot::Text),
   ("togglebutton-icon-only-icon-selected", Slot::Text),
   ("togglebutton-icon-only-icon-selected-hover", Slot::Text),
   ("togglebutton-icon-selected", Slot::Text),
   ("togglebutton-icon-selected-hover", Slot::Text),
   ("togglebutton-critical-icon-default", Slot::Text),
   ("togglebutton-critical-icon-hover", Slot::Text),
   ("togglebutton-critical-icon-active", Slot::Danger),
   ("togglebutton-critical-icon-selected", Slot::Danger),
   ("togglebutton-critical-icon-selected-hover", Slot::Danger),
   ("keyword-highlight-background", Slot::RowHover),
   ("message-highlight-background-hover", Slot::RowHover),
   ("spoiler-hidden-background", Slot::High),
   ("spoiler-hidden-background-hover", Slot::Edge),
   ("spoiler-revealed-background", Slot::Lower),
   ("slider-track-background", Slot::Edge),
   ("slider-indicator-background", Slot::Accent),
   ("progressbar-track-background", Slot::Edge),
   ("progressbar-indicator-background", Slot::Accent),
   ("gradient-progress-pill-background", Slot::Edge),
   ("polls-normal-image-background", Slot::Lower),
   ("datepicker-range-background-default", Slot::RowHover),
   ("datepicker-range-background-hover", Slot::RowSelected),
   ("border-muted", Slot::Edge),
   ("border-focus", Slot::Accent),
   ("app-frame-border", Slot::Edge),
   ("navigator-header-tint", Slot::Lowest),
];

impl Slot {
   /// The colour for this slot, or `None` when it needs the state colours and
   /// the user has turned them off.
   #[must_use]
   pub fn colour(self, palette: &Palette, states: Option<&States>) -> Option<String> {
      Some(match self {
         Self::Lowest => palette.bg_tertiary.clone(),
         Self::Lower => palette.bg_secondary.clone(),
         Self::Low => palette.bg_primary.clone(),
         Self::High => palette.bg_elevated.clone(),
         Self::Text => palette.text.clone(),
         Self::Muted => palette.text_muted.clone(),
         Self::Accent => palette.accent.clone(),
         Self::OnAccent => palette.bg_primary.clone(),
         Self::Edge => palette.border.clone(),
         Self::Control => states.map(|s| s.control.clone())?,
         Self::Hover => states.map(|s| s.hover_edge.clone())?,
         Self::Pressed => states.map(|s| s.pressed_edge.clone())?,
         Self::Selected => states.map(|s| s.selected.clone())?,
         Self::RowHover => states.map(|s| s.row_hover.clone())?,
         Self::RowSelected => states.map(|s| s.row_selected.clone())?,
         Self::Danger => states.map(|s| s.danger.clone())?,
      })
   }
}

/// The `--token: colour` pairs for every token in [`COLOURS`], in table order.
#[must_use]
pub fn tokens(palette: &Palette, states: Option<&States>) -> Vec<(String, String)> {
   COLOURS
      .iter()
      .filter_map(|(name, slot)| Some(((*name).to_owned(), slot.colour(palette, states)?)))
      .collect()
}

#[cfg(test)]
mod tests {
   use super::{
      COLOURS,
      tokens,
   };
   use crate::{
      MOCHA_RADIUS,
      States,
      mocha_palette,
   };

   /// Every Mana token in Discord's semantic colour table, from the client's
   /// own theme manifest, one per line (names only).
   const PHOENIX_TOKENS: &str = include_str!("mana-tokens.txt");

   fn is_phoenix_token(name: &str) -> bool {
      PHOENIX_TOKENS.lines().any(|line| line == name)
   }

   #[test]
   fn every_token_is_a_real_phoenix_token() {
      for (name, _) in COLOURS {
         assert!(is_phoenix_token(name), "{name} is not a Discord token");
      }
   }

   #[test]
   fn tokens_are_listed_once() {
      for (i, (name, _)) in COLOURS.iter().enumerate() {
         assert!(
            !COLOURS[..i].iter().any(|(seen, _)| seen == name),
            "{name} is listed twice"
         );
      }
   }

   #[test]
   fn surfaces_are_never_white() {
      let palette = mocha_palette(MOCHA_RADIUS);
      let all = tokens(&palette, Some(&States::mocha()));
      for (name, colour) in &all {
         assert!(
            !matches!(colour.as_str(), "#fff" | "#ffffff" | "#ffffffff"),
            "{name} is white"
         );
      }
      let popout = all.iter().find(|(name, _)| name == "modal-background").map(|(_, c)| c);
      assert_eq!(popout.map(String::as_str), Some("#313244"));
   }

   #[test]
   fn state_slots_follow_the_state_switch() {
      let palette = mocha_palette(MOCHA_RADIUS);
      let off = tokens(&palette, None);
      let on = tokens(&palette, Some(&States::mocha()));
      assert!(off.iter().any(|(name, _)| name == "modal-background"));
      assert!(!off.iter().any(|(name, _)| name == "control-expressive-background-hover"));
      assert!(on.iter().any(|(name, _)| name == "control-expressive-background-hover"));
   }
}
