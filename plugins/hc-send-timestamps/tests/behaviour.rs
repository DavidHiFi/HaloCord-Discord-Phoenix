use super::{FORMATS, next, picker_time, stamp, tag, typed};

fn new_york(at: i64) -> i64 {
   // The March and November 2026 transitions used by the V8 fixtures.
   if (1_772_953_200..1_793_512_800).contains(&at) { -14_400 } else { -18_000 }
}

#[test]
fn shortcuts_match_original_v8_fixtures() {
   for row in include_str!("../shortcuts.tsv").lines() {
      let [iso, epoch, input, expected]: [&str; 4] =
         row.split('\t').collect::<Vec<_>>().try_into().unwrap();
      let epoch = epoch.parse().unwrap();
      let actual = stamp(input, |minutes| next(minutes, epoch, new_york));
      assert_eq!(actual.as_deref().unwrap_or(input), expected, "{iso} {input}");
   }
}

#[test]
fn picker_clear_returns_to_current_time_and_rounds_like_original() {
   let now = 1_797_699_600_500;
   assert_eq!(picker_time(None, now, new_york), 1_797_699_601);
   let selected = typed("2026-12-19T12:00");
   assert_eq!(picker_time(selected, now, new_york), 1_797_699_600);
   assert_eq!(picker_time(typed(""), now, new_york), 1_797_699_601);
}

#[test]
fn every_picker_format_writes_the_selected_tag() {
   let at = picker_time(typed("2026-11-01T01:30"), 0, new_york);
   assert_eq!(at, 1_793_511_000);
   assert_eq!(FORMATS.map(|format| tag(at, format)), [
      "<t:1793511000>", "<t:1793511000:t>", "<t:1793511000:T>", "<t:1793511000:d>",
      "<t:1793511000:D>", "<t:1793511000:f>", "<t:1793511000:F>", "<t:1793511000:s>",
      "<t:1793511000:S>", "<t:1793511000:R>",
   ]);
}
