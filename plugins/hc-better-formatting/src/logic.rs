//! The letter styles Better formatting writes between a pair of marks, with no
//! Sunbird calls, so it tests on the host.

use std::ops::Range;

/// The letters the styles below replace, in their order.
const PLAIN: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}";
const SUPERSCRIPT: &str = " !\"#$%&'⁽⁾*⁺,⁻./⁰¹²³⁴⁵⁶⁷⁸⁹:;<⁼>?@ᴬᴮᶜᴰᴱᶠᴳᴴᴵᴶᴷᴸᴹᴺᴼᴾQᴿˢᵀᵁνᵂˣʸᶻ[\\]^_`ᵃᵇᶜᵈᵉᶠᵍʰᶦʲᵏˡᵐⁿᵒᵖᑫʳˢᵗᵘᵛʷˣʸᶻ{|}";
const SMALL_CAPS: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`ᴀʙᴄᴅᴇꜰɢʜɪᴊᴋʟᴍɴᴏᴘǫʀꜱᴛᴜᴠᴡxʏᴢ{|}";
const FULLWIDTH: &str = "　！＂＃＄％＆＇（）＊＋，－．／０１２３４５６７８９：；＜＝＞？＠ＡＢＣＤＥＦＧＨＩＪＫＬＭＮＯＰＱＲＳＴＵＶＷＸＹＺ［＼］＾＿｀ａｂｃｄｅｆｇｈｉｊｋｌｍｎｏｐｑｒｓｔｕｖｗｘｙｚ｛｜｝";
const UPSIDE_DOWN: &str = " ¡\"#$%℘,)(*+'-˙/0Ɩ↊Ɛ߈ϛ9ㄥ86:;>=<¿@∀ᗺƆᗡƎℲꓨHIՐꓘꓶWNOԀꝹꓤSꓕꓵΛMX⅄Z]\\[^‾,ɐqɔpǝɟᵷɥᴉɾʞꞁɯuodbɹsʇnʌʍxʎz}|{";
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
#[derive(Debug)]
pub struct Rules {
   /// Which styles are on, in the order of `MARKS`.
   pub on:        [bool; 10],
   /// Leave anything inside backticks as typed.
   pub skip_code: bool,
   /// A backslash in front of a pair keeps the marks as typed.
   pub escapes:   bool,
   pub wrappers:  [String; 10],
   pub chain:     bool,
   pub appearance: Appearance,
}

#[derive(Clone, Copy, Debug)]
pub struct Appearance {
   pub fullwidth_map: bool,
   pub reverse:       bool,
   pub start_caps:    bool,
}

impl Default for Appearance {
   fn default() -> Self {
      Self { fullwidth_map: true, reverse: true, start_caps: true }
   }
}

impl Default for Rules {
   fn default() -> Self {
      Self {
         on:        [true; 10],
         skip_code: true,
         escapes:   true,
         wrappers:  MARKS.map(|(_, pair)| pair.to_owned()),
         chain:     true,
         appearance: Appearance::default(),
      }
   }
}

/// `text` with each run between a pair of marks restyled, or `None` when
/// nothing changed.
#[must_use]
pub fn rewrite(text: &str, rules: &Rules) -> Option<String> {
   let marks: Vec<(Style, &str)> = MARKS
      .iter()
      .zip(rules.on.iter().zip(&rules.wrappers))
      .filter_map(|(&(style, _), (&on, pair))| {
         (on && valid_wrapper(pair)).then_some((style, pair.as_str()))
      })
      .collect();
   if marks.is_empty() {
      return None;
   }
   rewrite_with(text, rules, &marks)
}

fn valid_wrapper(pair: &str) -> bool {
   !pair.trim().is_empty() && !pair.contains(['\r', '\n'])
}

/// Finds pairs of equal-length backtick runs, skipping runs inside each span.
fn code_spans(text: &str) -> Vec<Range<usize>> {
   let mut runs: Vec<Range<usize>> = Vec::new();
   let mut previous_by_length: Vec<Option<usize>> = Vec::new();
   let mut offset = 0;
   while let Some(at) = text[offset..].find('`') {
      let start = offset + at;
      let length = text.as_bytes()[start..].iter().take_while(|&&byte| byte == b'`').count();
      let end = start + length;
      if previous_by_length.len() < length {
         previous_by_length.resize(length, None);
      }
      if let Some(previous) = previous_by_length[length - 1].replace(runs.len()) {
         runs[previous].end = end;
      }
      runs.push(start..start);
      offset = end;
   }
   let mut end = 0;
   runs.retain(|run| {
      if run.is_empty() || run.start < end {
         return false;
      }
      end = run.end;
      true
   });
   runs
}

fn rewrite_with(text: &str, rules: &Rules, marks: &[(Style, &str)]) -> Option<String> {
   let mut done = String::with_capacity(text.len());
   let mut rest = text;
   let spans = if rules.skip_code { code_spans(text) } else { Vec::new() };
   let mut spans = spans.into_iter().peekable();
   while let Some(first) = rest.chars().next() {
      let offset = text.len() - rest.len();
      while spans.next_if(|span| span.start < offset).is_some() {}
      if let Some(span) = spans.next_if(|span| span.start == offset) {
         done.push_str(&text[span.clone()]);
         rest = &text[span.end..];
      } else if first == '\\'
         && rules.escapes
         && let Some(&(_, pair)) = marks.iter().find(|&&(_, pair)| rest[1..].starts_with(pair))
      {
         done.push_str(pair);
         rest = &rest[1 + pair.len()..];
      } else if let Some((style, pair, inner)) = marks.iter().find_map(|&(style, pair)| {
         let after = rest.strip_prefix(pair)?;
         Some((style, pair, between(after, pair, rules.escapes)?))
      }) {
         let nested = if rules.chain && marks.iter().any(|&(_, pair)| inner.contains(pair)) {
            rewrite_with(inner, rules, marks)
         } else {
            None
         };
         done.push_str(&restyle(style, nested.as_deref().unwrap_or(inner), &rules.appearance));
         rest = &rest[pair.len() * 2 + inner.len()..];
      } else {
         done.push(first);
         rest = &rest[first.len_utf8()..];
      }
   }
   (done != text).then_some(done)
}

/// The words before the next `pair` on the same line, when there are some.
fn between<'a>(after: &'a str, pair: &str, escapes: bool) -> Option<&'a str> {
   let line = after.find('\n').map_or(after, |end| &after[..end]);
   let (end, _) = line.match_indices(pair).find(|(index, _)| {
      !escapes || !line[..*index].ends_with('\\')
   })?;
   let inner = &line[..end];
   (!inner.is_empty()).then_some(inner)
}

/// Returns a valid editor selection, including an empty range at the cursor.
#[must_use]
pub fn selection(text: &str, start: u32, end: u32) -> Option<Range<usize>> {
   let (start, end) = (usize::try_from(start).ok()?, usize::try_from(end).ok()?);
   let range = start.min(end)..start.max(end);
   text.get(range.clone())?;
   Some(range)
}

/// Uses draft marks when the send hook can read them outside skipped code.
#[must_use]
pub fn style_selection(
   index: usize,
   draft: &str,
   range: Range<usize>,
   text: &str,
   rules: &Rules,
) -> String {
   let (style, _) = MARKS[index];
   let styled = restyle(style, text, &rules.appearance);
   let pair = &rules.wrappers[index];
   if rules.on[index] && valid_wrapper(pair) && !text.contains(pair) && !text.contains('\n') {
      let wrapped = format!("{pair}{text}{pair}");
      if rewrite(&wrapped, rules).as_deref() == Some(styled.as_str())
         && (!rules.skip_code
            || !code_spans(draft)
               .iter()
               .any(|code| range.start < code.end && range.end > code.start))
      {
         return wrapped;
      }
   }
   styled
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

pub const CODE_LANGUAGES: &[(&str, &str)] = &[
   ("Ada", "ada"),
   ("Awk", "awk"),
   ("Bash", "bash"),
   ("C", "c"),
   ("Clojure", "clj"),
   ("CoffeeScript", "coffeescript"),
   ("C++", "cpp"),
   ("Crystal", "crystal"),
   ("C#", "csharp"),
   ("CSS", "css"),
   ("D", "d"),
   ("Dart", "dart"),
   ("Delphi", "delphi"),
   ("Dockerfile", "dockerfile"),
   ("Elixir", "elixir"),
   ("Elm", "elm"),
   ("Erlang", "erl"),
   ("F#", "fs"),
   ("Go", "go"),
   ("GraphQL", "graphql"),
   ("Groovy", "groovy"),
   ("Haskell", "hs"),
   ("HTML/XML", "html"),
   ("Java", "java"),
   ("JavaScript", "js"),
   ("JSON", "json"),
   ("Julia", "julia"),
   ("Kotlin", "kt"),
   ("LaTeX", "latex"),
   ("Less", "less"),
   ("Lisp", "lisp"),
   ("Lua", "lua"),
   ("Markdown", "markdown"),
   ("Matlab", "matlab"),
   ("Makefile", "mk"),
   ("Nginx", "nginx"),
   ("Nim", "nim"),
   ("OCaml", "ml"),
   ("Perl", "perl"),
   ("PHP", "php"),
   ("PowerShell", "powershell"),
   ("Prolog", "prolog"),
   ("Python", "py"),
   ("Raku", "pl"),
   ("R", "r"),
   ("Rust", "rs"),
   ("Ruby", "ruby"),
   ("SAS", "sas"),
   ("Scala", "scala"),
   ("Scheme", "scheme"),
   ("SCSS", "scss"),
   ("SQL", "sql"),
   ("Swift", "swift"),
   ("Tcl", "tcl"),
   ("TypeScript", "ts"),
   ("VB.NET", "vbnet"),
   ("VHDL", "vhdl"),
   ("Zsh", "zsh"),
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
      return code_body(text).map_or_else(|| code_block(text, ""), str::to_owned);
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

fn code_body(text: &str) -> Option<&str> {
   let fenced = text.strip_prefix("```")?.strip_suffix("```")?;
   let Some((language, body)) = fenced.split_once('\n') else {
      return (!fenced.contains('`')).then_some(fenced);
   };
   if !language.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '-')) {
      return None;
   }
   body.strip_suffix('\n')
}

/// Wraps code or changes the language of an already fenced selection.
#[must_use]
pub fn code_block(text: &str, language: &str) -> String {
   let body = code_body(text).unwrap_or(text);
   format!("```{language}\n{body}\n```")
}

/// `text` in `style`.
#[must_use]
pub fn restyle(style: Style, text: &str, appearance: &Appearance) -> String {
   match style {
      Style::Superscript => swap(SUPERSCRIPT, text),
      Style::SmallCaps => swap(SMALL_CAPS, text),
      Style::Fullwidth if appearance.fullwidth_map => swap(FULLWIDTH, text),
      Style::Fullwidth => {
         let mut output = String::new();
         let mut letters = text.chars().peekable();
         while let Some(letter) = letters.next() {
            output.push(letter.to_ascii_uppercase());
            if PLAIN.contains(letter) && letters.peek().is_some() {
               output.push(' ');
            }
         }
         output
      },
      Style::UpsideDown => {
         let flipped = swap(UPSIDE_DOWN, text);
         if appearance.reverse { flipped.chars().rev().collect() } else { flipped }
      },
      Style::Mixed => {
         let mut upper = appearance.start_caps;
         text.chars().map(|letter| {
            if !letter.is_lowercase() && !letter.is_uppercase() {
               return letter;
            }
            let next = if upper { letter.to_ascii_uppercase() } else { letter.to_ascii_lowercase() };
            upper = !upper;
            next
         }).collect()
      },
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
   fn original_alphabets_and_appearance_switches() {
      assert_eq!(all("^^iV^^ %%AbfS%% &&ABC&&"), "ᶦν AʙꜰS Ɔᗺ∀");
      assert_eq!(all("==hi, world!=="), "Hi, WoRlD!");
      assert_eq!(all("==éabc=="), "éaBc");
      let rules = Rules {
         appearance: Appearance {
            fullwidth_map: false,
            reverse: false,
            start_caps: false,
         },
         ..Rules::default()
      };
      assert_eq!(
         rewrite("##Hi## &&ABC&& ==hi, world!==", &rules).as_deref(),
         Some("H I ∀ᗺƆ hI, wOrLd!")
      );
   }

   #[test]
   fn custom_marks_and_chaining() {
      let mut rules = Rules::default();
      rules.wrappers[8] = "✨".to_owned();
      assert_eq!(rewrite("✨hi✨ >>hi>>", &rules).as_deref(), Some("HI >>hi>>"));
      assert_eq!(rewrite("##✨hi✨##", &rules).as_deref(), Some("ＨＩ"));
      rules.chain = false;
      assert_eq!(rewrite("##✨hi✨##", &rules).as_deref(), Some("✨ｈｉ✨"));
      rules.wrappers[8].clear();
      assert_eq!(rewrite("hi", &rules), None);
   }

   #[test]
   fn toolbar_marks_round_trip_and_direct_styles_survive_when_send_marks_are_off() {
      let mut rules = Rules::default();
      rules.wrappers[8] = "✨".to_owned();
      let draft = "prefix é😀 suffix";
      let range = selection(draft, 13, 7).unwrap();
      let select_upper = |rules: &Rules| {
         style_selection(8, draft, range.clone(), &draft[range.clone()], rules)
      };
      assert_eq!(select_upper(&rules), "✨é😀✨");
      assert_eq!(rewrite("prefix ✨é😀✨ suffix", &rules).as_deref(), Some("prefix É😀 suffix"));
      assert_eq!(style_selection(8, "a✨b", 0..6, "a✨b", &rules), "A✨B");
      assert_eq!(style_selection(8, "a\nb", 0..3, "a\nb", &rules), "A\nB");
      rules.wrappers[0] = "✨".to_owned();
      assert_eq!(select_upper(&rules), "É😀");
      rules.on[8] = false;
      assert_eq!(select_upper(&rules), "É😀");
   }

   #[test]
   fn toolbar_styles_inline_and_fenced_code_directly_when_code_is_skipped() {
      let mut rules = Rules::default();
      assert_eq!(style_selection(8, "é `hi`", 4..6, "hi", &rules), "HI");
      assert_eq!(style_selection(8, "```rs\nhi\n```", 6..8, "hi", &rules), "HI");
      assert_eq!(style_selection(8, "`code`", 3..3, "hi", &rules), "HI");
      assert_eq!(style_selection(8, "`code`hi", 6..8, "hi", &rules), ">>hi>>");
      assert_eq!(style_selection(8, "` hi", 2..4, "hi", &rules), ">>hi>>");
      rules.skip_code = false;
      assert_eq!(style_selection(8, "`hi`", 1..3, "hi", &rules), ">>hi>>");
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
   }

   #[test]
   fn unmatched_backticks_leave_later_marks_and_matched_code_independent() {
      assert_eq!(all("` then ^^hi^^"), "` then ʰᶦ");
      assert_eq!(all("``` then ^^hi^^"), "``` then ʰᶦ");
      assert_eq!(all("` ``^^hi^^`` then ^^hi^^"), "` ``^^hi^^`` then ʰᶦ");
      assert_eq!(all("``a ` ^^hi^^`` then ^^hi^^"), "``a ` ^^hi^^`` then ʰᶦ");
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
   fn selection_handles_utf8_and_distinguishes_empty_and_invalid_ranges() {
      assert_eq!(selection("a😀b", 1, 5), Some(1..5));
      assert_eq!(selection("a😀b", 1, 4), None);
      assert_eq!(selection("a😀b", 5, 5), Some(5..5));
      assert_eq!(selection("a😀b", 4, 4), None);
      assert_eq!(selection("a😀b", 5, 1), Some(1..5));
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
      assert_eq!(markdown(Markdown::CodeBlock, "```\n    line  \n```"), "    line  ");
      assert_eq!(markdown(Markdown::List, "a\n- b"), "- a\nb");
      assert_eq!(markdown(Markdown::Underline, ""), "____");
   }

   #[test]
   fn code_languages_keep_indentation_and_can_replace_a_language() {
      let code = "    if true {\n        println!(\"😀\");\n    }\n";
      let rust = code_block(code, "rs");
      assert_eq!(rust, format!("```rs\n{code}\n```"));
      assert_eq!(code_block(&rust, "py"), format!("```py\n{code}\n```"));
      assert_eq!(markdown(Markdown::CodeBlock, &rust), code);
      for &(label, language) in CODE_LANGUAGES {
         assert!(!label.is_empty());
         assert_eq!(markdown(Markdown::CodeBlock, &code_block(code, language)), code);
      }
   }
}
