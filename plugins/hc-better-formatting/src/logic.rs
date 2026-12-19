//! The letter styles Better formatting writes between a pair of marks, with no
//! Sunbird calls, so it tests on the host.

/// The letters the styles below replace, in their order.
const PLAIN: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}";
const SUPERSCRIPT: &str = " !\"#$%&'⁽⁾*⁺,⁻./⁰¹²³⁴⁵⁶⁷⁸⁹:;<⁼>?@ᴬᴮᶜᴰᴱᶠᴳᴴᴵᴶᴷᴸᴹᴺᴼᴾQᴿˢᵀᵁᵛᵂˣʸᶻ[\\]^_`ᵃᵇᶜᵈᵉᶠᵍʰĩʲᵏˡᵐⁿᵒᵖᑫʳˢᵗᵘᵛʷˣʸᶻ{|}";
const SMALL_CAPS: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ᴀʙᴄᴅᴇғɢʜɪᴊᴋʟᴍɴᴏᴘǫʀsᴛᴜᴠᴡxʏᴢ[\\]^_`ᴀʙᴄᴅᴇғɢʜɪᴊᴋʟᴍɴᴏᴘǫʀsᴛᴜᴠᴡxʏᴢ{|}";
const FULLWIDTH: &str = "　！＂＃＄％＆＇（）＊＋，－．／０１２３４５６７８９：；＜＝＞？＠ＡＢＣＤＥＦＧＨＩＪＫＬＭＮＯＰＱＲＳＴＵＶＷＸＹＺ［＼］＾＿｀ａｂｃｄｅｆｇｈｉｊｋｌｍｎｏｐｑｒｓｔｕｖｗｘｙｚ｛｜｝";
const UPSIDE_DOWN: &str = " ¡\"#$%℘,)(*+'-˙/0ƖᄅƐㄣϛ9ㄥ86:;>=<¿@∀qƆpƎℲפHIſʞ˥WNOԀQɹS┴∩ΛMXλZ]\\[^‾,ɐqɔpǝɟƃɥᴉɾʞlɯuodbɹsʇnʌʍxʎz}|{";
const LEET: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@48CD3FG#IJK1MN0PQЯ57UVWXY2[\\]^_`48cd3fg#ijk1mn0pqЯ57uvwxy2{|}";
const THICK: &str = "　!\"#$%&'()*+,-./0123456789:;<=>?@卂乃匚刀乇下厶卄工丁长乚从ん口尸㔿尺丂丅凵リ山乂丫乙[\\]^_`卂乃匚刀乇下厶卄工丁长乚从ん口尸㔿尺丂丅凵リ山乂丫乙{|}";

/// One letter style, in the order of `MARKS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
   Superscript,
   SmallCaps,
   Fullwidth,
   UpsideDown,
   Mixed,
   Leet,
   Thick,
   FirstCaps,
   Upper,
   Lower,
}

/// Each style and the pair of marks that asks for it.
pub const MARKS: [(Style, &str); 10] = [
   (Style::Superscript, "^^"),
   (Style::SmallCaps, "%%"),
   (Style::Fullwidth, "##"),
   (Style::UpsideDown, "&&"),
   (Style::Mixed, "=="),
   (Style::Leet, "++"),
   (Style::Thick, "$$"),
   (Style::FirstCaps, "--"),
   (Style::Upper, ">>"),
   (Style::Lower, "<<"),
];

/// What the rewrite may touch.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
   /// Which styles are on, in the order of `MARKS`.
   pub on:        [bool; 10],
   /// Leave anything inside backticks as typed.
   pub skip_code: bool,
   /// A backslash in front of a pair keeps the marks as typed.
   pub escapes:   bool,
}

impl Default for Rules {
   fn default() -> Self {
      Self {
         on:        [true; 10],
         skip_code: true,
         escapes:   true,
      }
   }
}

/// `text` with each run between a pair of marks restyled, or `None` when
/// nothing changed.
#[must_use]
pub fn rewrite(text: &str, rules: &Rules) -> Option<String> {
   let marks: Vec<(Style, &str)> = MARKS
      .iter()
      .zip(rules.on)
      .filter_map(|(pair, on)| on.then_some(*pair))
      .collect();
   if marks.is_empty() {
      return None;
   }
   let mut done = String::with_capacity(text.len());
   let mut rest = text;
   while let Some(first) = rest.chars().next() {
      if first == '`' && rules.skip_code {
         let ticks = rest.len() - rest.trim_start_matches('`').len();
         let fence = &rest[..ticks];
         // A code span or block ends at the same run of backticks; one with no
         // end is plain text to Discord, so the rest stays as typed.
         let Some(end) = rest[ticks..].find(fence).map(|at| ticks + at + ticks) else {
            done.push_str(rest);
            break;
         };
         done.push_str(&rest[..end]);
         rest = &rest[end..];
      } else if first == '\\'
         && rules.escapes
         && let Some((_, pair)) = marks.iter().find(|(_, pair)| rest[1..].starts_with(pair))
      {
         done.push_str(pair);
         rest = &rest[1 + pair.len()..];
      } else if let Some((style, pair)) = marks.iter().find(|(_, pair)| rest.starts_with(pair))
         && let Some(inner) = between(&rest[pair.len()..], pair)
      {
         done.push_str(&restyle(*style, inner));
         rest = &rest[pair.len() * 2 + inner.len()..];
      } else {
         done.push(first);
         rest = &rest[first.len_utf8()..];
      }
   }
   (done != text).then_some(done)
}

/// The words before the next `pair` on the same line, when there are some.
fn between<'a>(after: &'a str, pair: &str) -> Option<&'a str> {
   let line = after.find('\n').map_or(after, |end| &after[..end]);
   let inner = &line[..line.find(pair)?];
   (!inner.is_empty()).then_some(inner)
}

/// Returns the editor's selected text for a valid, non-empty UTF-8 range.
pub fn selection(text: &str, start: u32, end: u32) -> Option<&str> {
   let (start, end) = (usize::try_from(start).ok()?, usize::try_from(end).ok()?);
   text.get(start.min(end)..start.max(end)).filter(|selected| !selected.is_empty())
}

/// A Markdown format the menu puts around the selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Markdown {
   Bold,
   Italic,
   Underline,
   Strikethrough,
   Spoiler,
   Code,
   CodeBlock,
   Quote,
   List,
}

/// Every Markdown format, in menu order.
pub const MARKDOWN: [Markdown; 9] = [
   Markdown::Bold,
   Markdown::Italic,
   Markdown::Underline,
   Markdown::Strikethrough,
   Markdown::Spoiler,
   Markdown::Code,
   Markdown::CodeBlock,
   Markdown::Quote,
   Markdown::List,
];

impl Markdown {
   /// The marks put on each side, for the formats that wrap.
   const fn wrapper(self) -> Option<(&'static str, &'static str)> {
      match self {
         Self::Bold => Some(("**", "**")),
         Self::Italic => Some(("*", "*")),
         Self::Underline => Some(("__", "__")),
         Self::Strikethrough => Some(("~~", "~~")),
         Self::Spoiler => Some(("||", "||")),
         Self::Code => Some(("`", "`")),
         Self::CodeBlock | Self::Quote | Self::List => None,
      }
   }

   /// The mark put at the start of each line, for the formats that prefix.
   const fn prefix(self) -> Option<&'static str> {
      match self {
         Self::Quote => Some("> "),
         Self::List => Some("- "),
         _ => None,
      }
   }
}

/// `text` with `format` put on, or taken off when it already has it.
#[must_use]
pub fn markdown(format: Markdown, text: &str) -> String {
   if format == Markdown::CodeBlock {
      return text
         .strip_prefix("```")
         .and_then(|rest| rest.strip_suffix("```"))
         .map_or_else(|| format!("```\n{text}\n```"), |inner| inner.trim().to_owned());
   }
   if let Some((open, close)) = format.wrapper() {
      return match text
         .strip_prefix(open)
         .and_then(|rest| rest.strip_suffix(close))
      {
         Some(inner) if text.len() >= open.len() + close.len() => inner.to_owned(),
         _ => format!("{open}{text}{close}"),
      };
   }
   let prefix = format.prefix().unwrap_or_default();
   text.split('\n')
      .map(|line| {
         line.strip_prefix(prefix)
            .map_or_else(|| format!("{prefix}{line}"), str::to_owned)
      })
      .collect::<Vec<_>>()
      .join("\n")
}

/// `text` in `style`.
#[must_use]
pub fn restyle(style: Style, text: &str) -> String {
   match style {
      Style::Superscript => swap(SUPERSCRIPT, text),
      Style::SmallCaps => swap(SMALL_CAPS, text),
      Style::Fullwidth => swap(FULLWIDTH, text),
      Style::UpsideDown => swap(UPSIDE_DOWN, text).chars().rev().collect(),
      Style::Mixed => text
         .chars()
         .enumerate()
         .flat_map(|(at, letter)| -> Vec<char> {
            if at % 2 == 0 {
               letter.to_uppercase().collect()
            } else {
               letter.to_lowercase().collect()
            }
         })
         .collect(),
      Style::Leet => swap(LEET, text),
      Style::Thick => swap(THICK, text),
      Style::FirstCaps => text
         .split(' ')
         .map(|word| {
            let mut letters = word.chars();
            letters
               .next()
               .map(|first| first.to_uppercase().chain(letters).collect())
               .unwrap_or_default()
         })
         .collect::<Vec<String>>()
         .join(" "),
      Style::Upper => text.to_uppercase(),
      Style::Lower => text.to_lowercase(),
   }
}

/// Each letter `style` has a stand-in for becomes it; the rest stay.
fn swap(style: &str, text: &str) -> String {
   let stand_ins: Vec<char> = style.chars().collect();
   text
      .chars()
      .map(|letter| {
         PLAIN
            .chars()
            .position(|plain| plain == letter)
            .and_then(|at| stand_ins.get(at).copied())
            .unwrap_or(letter)
      })
      .collect()
}

#[cfg(test)]
mod tests {
   use super::*;

   fn all(text: &str) -> String {
      rewrite(text, &Rules::default()).unwrap_or_else(|| text.to_owned())
   }

   #[test]
   fn every_style_lines_up_with_the_plain_letters() {
      let plain = PLAIN.chars().count();
      for style in [SUPERSCRIPT, SMALL_CAPS, FULLWIDTH, UPSIDE_DOWN, LEET, THICK] {
         assert_eq!(style.chars().count(), plain);
      }
   }

   #[test]
   fn each_pair_of_marks_restyles_what_is_between() {
      assert_eq!(all("a ^^2^^ b"), "a ² b");
      assert_eq!(all("%%abc%%"), "ᴀʙᴄ");
      assert_eq!(all("##Hi##"), "Ｈｉ");
      assert_eq!(all("&&abc&&"), "ɔqɐ");
      assert_eq!(all("==hello=="), "HeLlO");
      assert_eq!(all("++leet++"), "1337");
      assert_eq!(all("$$ab$$"), "卂乃");
      assert_eq!(all("--the big dog--"), "The Big Dog");
      assert_eq!(all(">>loud>>"), "LOUD");
      assert_eq!(all("<<QUIET<<"), "quiet");
   }

   #[test]
   fn code_escapes_and_unfinished_marks_stay_as_written() {
      assert_eq!(all("`^^x^^` and ^^x^^"), "`^^x^^` and ˣ");
      assert_eq!(all("```\n>>x>>\n```"), "```\n>>x>>\n```");
      assert_eq!(all("\\^^x^^"), "^^x^^");
      assert_eq!(all("^^no end"), "^^no end");
      assert_eq!(all("^^across\nlines^^"), "^^across\nlines^^");
      assert_eq!(all("^^^^"), "^^^^");
      assert_eq!(all("a ``` b"), "a ``` b");
      assert_eq!(all("`>>unclosed>>"), "`>>unclosed>>");
   }

   #[test]
   fn unchanged_text_gives_none() {
      assert_eq!(rewrite("plain words", &Rules::default()), None);
   }

   #[test]
   fn switched_off_styles_and_rules_are_left_alone() {
      let mut rules = Rules::default();
      rules.on[0] = false;
      assert_eq!(rewrite("^^x^^", &rules), None);
      assert_eq!(rewrite("^^x^^ >>y>>", &rules).as_deref(), Some("^^x^^ Y"));
      let rules = Rules {
         skip_code: false,
         ..Rules::default()
      };
      assert_eq!(rewrite("`>>x>>`", &rules).as_deref(), Some("`X`"));
      let rules = Rules {
         escapes: false,
         ..Rules::default()
      };
      assert_eq!(rewrite("\\>>x>>", &rules).as_deref(), Some("\\X"));
      let rules = Rules {
         on: [false; 10],
         ..Rules::default()
      };
      assert_eq!(rewrite(">>x>>", &rules), None);
   }

   #[test]
   fn selection_handles_utf8_and_rejects_empty_or_invalid_ranges() {
      assert_eq!(selection("a😀b", 1, 5), Some("😀"));
      assert_eq!(selection("a😀b", 1, 4), None);
      assert_eq!(selection("a😀b", 5, 5), None);
      assert_eq!(selection("a😀b", 5, 1), Some("😀"));
   }

   #[test]
   fn markdown_wraps_and_unwraps() {
      assert_eq!(markdown(Markdown::Bold, "hi"), "**hi**");
      assert_eq!(markdown(Markdown::Bold, "**hi**"), "hi");
      assert_eq!(markdown(Markdown::Italic, "*"), "***");
      assert_eq!(markdown(Markdown::Spoiler, "x"), "||x||");
      assert_eq!(markdown(Markdown::CodeBlock, "a\nb"), "```\na\nb\n```");
      assert_eq!(markdown(Markdown::CodeBlock, "```\na\n```"), "a");
      assert_eq!(markdown(Markdown::Quote, "a\nb"), "> a\n> b");
      assert_eq!(markdown(Markdown::Quote, "> a\n> b"), "a\nb");
      assert_eq!(markdown(Markdown::Quote, "> a\nb"), "a\n> b");
      assert_eq!(markdown(Markdown::CodeBlock, "```    line  \n```"), "line");
      assert_eq!(markdown(Markdown::List, "a\n- b"), "- a\nb");
      assert_eq!(markdown(Markdown::Underline, ""), "____");
   }
}
