//! What the mute rows on a person's menu say and do.

/// A row on the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub tag:   u32,
    pub label: String,
    /// The mute state the row sets.
    pub muted: bool,
}

/// The rows the settings ask for: a mute row and an unmute row are separate, since one sets the
/// state the other clears.
pub fn rows(unmute: bool, mute: bool, unmute_label: &str, mute_label: &str) -> Vec<Row> {
    let mut rows = Vec::with_capacity(2);
    if unmute {
        rows.push(Row { tag: 1, label: unmute_label.to_owned(), muted: false });
    }
    if mute {
        rows.push(Row { tag: 2, label: mute_label.to_owned(), muted: true });
    }
    rows
}

/// What to say after a change.
pub const fn note(muted: bool) -> &'static str {
    if muted { "Muted for you" } else { "Unmuted for you" }
}

/// What to say when the voice engine refused.
pub const fn failed(muted: bool) -> &'static str {
    if muted { "Could not mute them" } else { "Could not unmute them" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_the_settings() {
        assert_eq!(rows(false, false, "Unmute", "Mute"), Vec::new());
        let both = rows(true, true, "Unmute", "Mute");
        assert_eq!(both.len(), 2);
        assert_eq!(both[0], Row { tag: 1, label: "Unmute".to_owned(), muted: false });
        assert_eq!(both[1], Row { tag: 2, label: "Mute".to_owned(), muted: true });
    }

    #[test]
    fn one_row_each() {
        let unmute = rows(true, false, "Hear them", "Mute");
        assert_eq!(unmute.len(), 1);
        assert_eq!(unmute[0].label, "Hear them");
        assert!(!unmute[0].muted);
        let mute = rows(false, true, "Hear them", "Hush them");
        assert_eq!(mute.len(), 1);
        assert_eq!(mute[0].label, "Hush them");
        assert!(mute[0].muted);
    }

    #[test]
    fn notes_name_the_change() {
        assert_eq!(note(true), "Muted for you");
        assert_eq!(note(false), "Unmuted for you");
        assert_eq!(failed(true), "Could not mute them");
        assert_eq!(failed(false), "Could not unmute them");
    }
}
