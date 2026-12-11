//! `cargo hcs <command>`: builds, packs and installs the HaloCord-Sunbird plugins.
//!
//! - `build [--dev] [plugin...]` packs every plugin (or the named ones) into `dist/`.
//! - `install [plugin...]` hot-loads them through Sunbird's debug shell when it runs,
//!   or copies them into Sunbird's plugin folder for its next start.
//! - `status` asks the debug shell whether Sunbird is up.
//! - `list` names the plugins.
//! - `readme [--check]` rebuilds the README's plugin list from each plugin's
//!   `[package.metadata.hcs]` (or `hcs.toml` for a script plugin); `--check` only
//!   reports plugins that have none.
//! - `changelog` moves the notes in `changes/*.md` into CHANGELOG.md under Unreleased.
//!
//! Every program it starts runs without a window.

use std::{
   env,
   fs,
   io::{
      Read,
      Write,
   },
   net::{
      SocketAddr,
      TcpStream,
   },
   path::{
      Path,
      PathBuf,
   },
   process::{
      Command,
      ExitCode,
   },
   time::Duration,
};

/// HaloCord's Sunbird fork: upstream Sunbird plus the plugin hooks the ports need.
const SUNBIRD_GIT: &str = "https://github.com/DavidHiFi/sunbird";
/// The fork commit the plugins build against; plugin-pack comes from the same one.
const SUNBIRD_REV: &str = "09630b2605a9f7dac9a5288876a54de39fd180ef";
const BINARYEN: &str = "version_134.a";
const SHELL: &str = "127.0.0.1:4242";

type Result<T = ()> = std::result::Result<T, String>;

fn main() -> ExitCode {
   let args: Vec<String> = env::args().skip(1).collect();
   let root = root();
   let outcome = match args.first().map(String::as_str) {
      Some("build") => build(&root, &args[1..]),
      Some("install") => install(&root, &args[1..]),
      Some("status") => status(),
      Some("readme") => readme(&root, args.get(1).is_some_and(|flag| flag == "--check")),
      Some("changelog") => changelog(&root),
      Some("list") => plugins(&root, &[]).map(|found| {
         for plugin in found {
            println!("{}", name(&plugin));
         }
      }),
      _ => {
         eprintln!("usage: cargo hcs build [--dev] [plugin...] | install [plugin...] | status | list | readme [--check] | changelog");
         return ExitCode::from(2);
      },
   };
   match outcome {
      Ok(()) => ExitCode::SUCCESS,
      Err(why) => {
         eprintln!("hcs: {why}");
         ExitCode::FAILURE
      },
   }
}

fn root() -> PathBuf {
   Path::new(env!("CARGO_MANIFEST_DIR"))
      .ancestors()
      .nth(2)
      .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn name(dir: &Path) -> String {
   dir.file_name()
      .map(|name| name.to_string_lossy().into_owned())
      .unwrap_or_default()
}

/// Names in the `key = [ ... ]` list (`members` or `exclude`) of a workspace manifest.
fn list(manifest: &str, key: &str) -> Vec<String> {
   let Some(start) = manifest
      .match_indices(key)
      .map(|(at, _)| at)
      .find(|&at| (at == 0 || manifest[..at].ends_with('\n')) && manifest[at + key.len()..].trim_start().starts_with('='))
   else {
      return Vec::new();
   };
   let rest = &manifest[start..];
   let (Some(open), Some(close)) = (rest.find('['), rest.find(']')) else { return Vec::new() };
   rest[open + 1..close]
      .lines()
      .map(|line| line.split('#').next().unwrap_or_default())
      .flat_map(|line| line.split(','))
      .map(|item| item.trim().trim_matches('"').to_owned())
      .filter(|item| !item.is_empty())
      .collect()
}

/// The folders a member entry names: itself, or every folder its trailing `*` matches.
fn expand(dir: &Path, member: &str) -> Vec<PathBuf> {
   let Some(prefix) = member.strip_suffix('*') else { return vec![dir.join(member)] };
   fs::read_dir(dir)
      .map(|entries| {
         entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && name(path).starts_with(prefix))
            .collect()
      })
      .unwrap_or_default()
}

/// The Rust plugins listed in `plugins/Cargo.toml`, filtered to `wanted` when given.
fn plugins(root: &Path, wanted: &[String]) -> Result<Vec<PathBuf>> {
   let dir = root.join("plugins");
   let manifest = dir.join("Cargo.toml");
   let text = fs::read_to_string(&manifest).map_err(|err| format!("{}: {err}", manifest.display()))?;
   let excluded = list(&text, "exclude");
   let mut found: Vec<PathBuf> = list(&text, "members")
      .iter()
      .flat_map(|member| expand(&dir, member))
      .filter(|path| !excluded.contains(&name(path)))
      .filter(|path| path.join("Cargo.toml").is_file())
      .filter(|path| wanted.is_empty() || wanted.contains(&name(path)))
      .collect();
   found.sort();
   if let Some(missing) = wanted.iter().find(|want| !found.iter().any(|path| &name(path) == *want)) {
      return Err(format!("no plugin called {missing}"));
   }
   if found.is_empty() {
      return Err("no plugins found".to_owned());
   }
   Ok(found)
}

/// A command that opens no console window of its own.
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
   #[cfg_attr(not(windows), allow(unused_mut))]
   let mut command = Command::new(program);
   #[cfg(windows)]
   {
      use std::os::windows::process::CommandExt;
      const CREATE_NO_WINDOW: u32 = 0x0800_0000;
      command.creation_flags(CREATE_NO_WINDOW);
   }
   command
}

fn run(command: &mut Command, what: &str) -> Result {
   let status = command.status().map_err(|err| format!("{what}: {err}"))?;
   if status.success() {
      Ok(())
   } else {
      Err(format!("{what} failed ({status})"))
   }
}

fn exe(name: &str) -> String {
   if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() }
}

fn on_path(program: &str) -> Option<PathBuf> {
   env::split_paths(&env::var_os("PATH")?)
      .map(|dir| dir.join(program))
      .find(|path| path.is_file())
}

/// plugin-pack from the pinned Sunbird commit, installed into `.tools` once.
fn plugin_pack(tools: &Path) -> Result<PathBuf> {
   let pack = tools.join("bin").join(exe("plugin-pack"));
   if pack.is_file() {
      return Ok(pack);
   }
   println!("hcs: installing plugin-pack from the Sunbird fork {}", &SUNBIRD_REV[..7]);
   run(
      quiet("cargo")
         .env_remove("RUSTUP_TOOLCHAIN")
         .args(["install", "--locked", "--quiet", "--git", SUNBIRD_GIT])
         .args(["--rev", SUNBIRD_REV, "plugin-pack", "--root"])
         .arg(tools),
      "cargo install plugin-pack",
   )?;
   Ok(pack)
}

/// wasm-opt from `WASM_OPT`, the PATH, or a Binaryen release unpacked into `.tools`.
fn wasm_opt(tools: &Path) -> Result<PathBuf> {
   if let Some(set) = env::var_os("WASM_OPT") {
      return Ok(PathBuf::from(set));
   }
   if let Some(found) = on_path(&exe("wasm-opt")) {
      return Ok(found);
   }
   let local = tools.join(format!("binaryen-{BINARYEN}")).join("bin").join(exe("wasm-opt"));
   if local.is_file() {
      return Ok(local);
   }
   let platform = match (env::consts::OS, env::consts::ARCH) {
      ("windows", "x86_64") => "x86_64-windows",
      ("linux", "x86_64") => "x86_64-linux",
      ("linux", "aarch64") => "aarch64-linux",
      ("macos", "aarch64") => "arm64-macos",
      ("macos", "x86_64") => "x86_64-macos",
      (os, arch) => return Err(format!("no Binaryen download for {os} {arch}; set WASM_OPT")),
   };
   let file = format!("binaryen-{BINARYEN}-{platform}.tar.gz");
   let url = format!("https://github.com/WebAssembly/binaryen/releases/download/{BINARYEN}/{file}");
   println!("hcs: downloading Binaryen {BINARYEN}");
   fs::create_dir_all(tools).map_err(|err| err.to_string())?;
   let archive = tools.join(&file);
   run(quiet("curl").args(["-fsSL", "-o"]).arg(&archive).arg(&url), "curl")?;
   run(quiet("tar").arg("-xzf").arg(&archive).arg("-C").arg(tools), "tar")?;
   let _ = fs::remove_file(&archive);
   if local.is_file() { Ok(local) } else { Err(format!("{} missing after unpacking", local.display())) }
}

fn build(root: &Path, args: &[String]) -> Result {
   let dev = args.iter().any(|arg| arg == "--dev");
   let wanted: Vec<String> = args.iter().filter(|arg| !arg.starts_with("--")).cloned().collect();
   let found = plugins(root, &wanted)?;
   let tools = root.join(".tools");
   let pack = plugin_pack(&tools)?;
   let wasm_opt = wasm_opt(&tools)?;
   let dist = root.join("dist");
   fs::create_dir_all(&dist).map_err(|err| err.to_string())?;
   let mut command = quiet(pack);
   command
      .env_remove("RUSTUP_TOOLCHAIN")
      .env_remove("CARGO")
      .env_remove("CARGO_TARGET_DIR")
      .env("WASM_OPT", wasm_opt);
   if dev {
      command.arg("--dev");
   }
   run(command.args(&found).arg("--out").arg(&dist), "plugin-pack")?;
   for plugin in &found {
      let built = dist.join(format!("{}.wasm", name(plugin)));
      let size = fs::metadata(&built).map(|meta| meta.len()).unwrap_or(0);
      println!("hcs: {} {} KB", name(plugin), size.div_ceil(1024));
   }
   Ok(())
}

/// Sunbird's home beside Phoenix's data, where its plugins and debug shell token live.
/// Linux and macOS keep that data in `discord-phoenix` and `libdiscord` (or
/// `LIBDISCORD_DATA_DIR`), as Sunbird's `scripts/dev-linux.sh` and `dev-macos.sh` read it.
fn sunbird_home() -> Option<PathBuf> {
   if cfg!(windows) {
      let base = env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
      return Some(base.join("DiscordPhoenix").join("sunbird"));
   }
   if let Some(set) = env::var_os("LIBDISCORD_DATA_DIR").filter(|set| !set.is_empty()) {
      return Some(PathBuf::from(set).join("sunbird"));
   }
   let home = env::var_os("HOME").map(PathBuf::from);
   let data = if cfg!(target_os = "macos") {
      home?.join("Library/Application Support/libdiscord")
   } else {
      env::var_os("XDG_DATA_HOME")
         .filter(|set| !set.is_empty())
         .map(PathBuf::from)
         .or_else(|| home.map(|home| home.join(".local/share")))?
         .join("discord-phoenix")
   };
   Some(data.join("sunbird"))
}

/// The debug shell's token, when Sunbird's developer shell is on. Never printed.
fn token() -> Option<String> {
   let text = fs::read_to_string(sunbird_home()?.join("debug-shell-token")).ok()?;
   let token = text.trim().to_owned();
   (!token.is_empty()).then_some(token)
}

/// One HTTP/1.1 request to the debug shell; returns the status code and body.
fn request(method: &str, path: &str, token: &str, body: &[u8]) -> Result<(u16, String)> {
   let addr: SocketAddr = SHELL.parse().map_err(|_| "bad shell address".to_owned())?;
   let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
      .map_err(|err| format!("Sunbird's debug shell is not answering on {SHELL} ({err})"))?;
   stream.set_read_timeout(Some(Duration::from_secs(30))).map_err(|err| err.to_string())?;
   let head = format!(
      "{method} {path} HTTP/1.1\r\nHost: {SHELL}\r\nX-Sunbird-Token: {token}\r\nContent-Type: \
       application/wasm\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
      body.len()
   );
   stream.write_all(head.as_bytes()).map_err(|err| err.to_string())?;
   stream.write_all(body).map_err(|err| err.to_string())?;
   let mut reply = Vec::new();
   stream.read_to_end(&mut reply).map_err(|err| err.to_string())?;
   let reply = String::from_utf8_lossy(&reply);
   let code = reply
      .split_whitespace()
      .nth(1)
      .and_then(|code| code.parse().ok())
      .ok_or_else(|| "the debug shell sent no status".to_owned())?;
   let body = reply.split_once("\r\n\r\n").map_or("", |(_, body)| body).trim().to_owned();
   Ok((code, body))
}

fn install(root: &Path, args: &[String]) -> Result {
   let found = plugins(root, args)?;
   let dist = root.join("dist");
   let live = token();
   for plugin in &found {
      let name = name(plugin);
      let file = dist.join(format!("{name}.wasm"));
      let bytes = fs::read(&file)
         .map_err(|err| format!("{}: {err} (run `cargo hcs build` first)", file.display()))?;
      if let Some(token) = &live {
         match request("PUT", &format!("/plugins/{name}"), token, &bytes) {
            Ok((200..=299, _)) => {
               println!("hcs: {name} loaded into the running Sunbird");
               continue;
            },
            Ok((code, body)) => return Err(format!("{name}: debug shell answered {code}: {body}")),
            Err(why) => println!("hcs: {why}; copying instead"),
         }
      }
      let home = sunbird_home().ok_or_else(|| "no Sunbird folder on this system".to_owned())?;
      let folder = home.join("plugins");
      fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
      fs::write(folder.join(format!("{name}.wasm")), &bytes).map_err(|err| err.to_string())?;
      println!("hcs: {name} copied; it loads the next time Sunbird starts");
   }
   Ok(())
}

fn status() -> Result {
   let token = token().ok_or_else(|| "the debug shell is off (no token file)".to_owned())?;
   let (code, body) = request("GET", "/health", &token, &[])?;
   println!("hcs: debug shell {code}: {body}");
   Ok(())
}

/// The README sections, in order. A plugin may name a new one; it goes after these.
const SECTIONS: &[&str] = &["Copy things", "Chat", "Voice", "Notifications", "People and servers", "Privacy", "Account tools", "Look", "Stream Deck"];
const ACCOUNT_NOTE: &str = "These do things on your account, so most start off. Turn them on in Sunbird Settings.";
const START: &str = "<!-- plugins:start (made by `cargo hcs readme` from each plugin's [package.metadata.hcs]; edit those, not this list) -->";
const END: &str = "<!-- plugins:end -->";

/// The quoted value of `key = "..."` or `key = '''...'''` in a manifest.
fn value(manifest: &str, key: &str) -> Option<String> {
   let mut from = 0;
   for line in manifest.split_inclusive('\n') {
      if line.trim_start().strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('=')) {
         break;
      }
      from += line.len();
   }
   let rest = manifest.get(from..)?.split_once('=')?.1.trim_start();
   for quote in ["'''", "\"", "'"] {
      if let Some(body) = rest.strip_prefix(quote) {
         return body.find(quote).map(|end| body[..end].trim().to_owned());
      }
   }
   None
}

/// A plugin's (section, README line).
type Blurb = (String, String);

/// Each plugin folder's blurb for the README, and the folders that have none.
fn blurbs(root: &Path) -> Result<(Vec<Blurb>, Vec<String>)> {
   let dir = root.join("plugins");
   let entries = fs::read_dir(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
   let (mut found, mut missing) = (Vec::new(), Vec::new());
   for path in entries.flatten().map(|entry| entry.path()).filter(|path| name(path).starts_with("hc-")) {
      let text = ["Cargo.toml", "hcs.toml"]
         .iter()
         .filter_map(|file| fs::read_to_string(path.join(file)).ok())
         .collect::<Vec<_>>()
         .join("\n");
      match (value(&text, "section"), value(&text, "blurb")) {
         (Some(section), Some(blurb)) => found.push((section, blurb)),
         _ if text.is_empty() => {},
         _ => missing.push(name(&path)),
      }
   }
   missing.sort();
   Ok((found, missing))
}

/// The README's plugin list, grouped by section and sorted inside each one.
fn feature_list(mut found: Vec<Blurb>) -> String {
   let rank = |section: &str| SECTIONS.iter().position(|known| *known == section).unwrap_or(SECTIONS.len());
   found.sort_by(|a, b| (rank(&a.0), &a.0, a.1.to_lowercase()).cmp(&(rank(&b.0), &b.0, b.1.to_lowercase())));
   let mut out = format!("{START}\n");
   let mut current = None;
   for (section, blurb) in &found {
      if current != Some(section) {
         out.push_str(&format!("\n### {section}\n\n"));
         if section == "Account tools" {
            out.push_str(&format!("{ACCOUNT_NOTE}\n\n"));
         }
         current = Some(section);
      }
      out.push_str(&format!("- {blurb}\n"));
   }
   out.push_str(&format!("\n{END}"));
   out
}

/// Whether a plugin's source names it for Sunbird's Plugins tab: `name:` in
/// its `sunbird_sdk::plugin` attribute, or a `// @name` line in a script.
fn named(source: &str) -> bool {
   if let Some(start) = source.find("sunbird_sdk::plugin(") {
      let attr = &source[start..];
      let attr = &attr[..attr.find(")]").unwrap_or(attr.len())];
      return attr.split(['(', ',', '\n']).any(|part| part.trim_start().starts_with("name:"));
   }
   source.lines().any(|line| line.starts_with("// @name "))
}

/// The plugin folders whose source has no name for the Plugins tab.
fn unnamed(root: &Path) -> Result<Vec<String>> {
   let dir = root.join("plugins");
   let entries = fs::read_dir(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
   let mut unnamed = Vec::new();
   for path in entries.flatten().map(|entry| entry.path()).filter(|path| name(path).starts_with("hc-")) {
      let source = [path.join("src").join("lib.rs"), path.join(format!("{}.js", name(&path)))]
         .iter()
         .find_map(|file| fs::read_to_string(file).ok());
      if source.is_some_and(|source| !named(&source)) {
         unnamed.push(name(&path));
      }
   }
   unnamed.sort();
   Ok(unnamed)
}

fn readme(root: &Path, check: bool) -> Result {
   let (found, missing) = blurbs(root)?;
   if !missing.is_empty() {
      return Err(format!(
         "no [package.metadata.hcs] section and blurb in: {} (see CONTRIBUTING.md)",
         missing.join(", ")
      ));
   }
   let unnamed = unnamed(root)?;
   if !unnamed.is_empty() {
      return Err(format!(
         "no plugin name in: {} (add `name: \"...\"` to the plugin attribute, or `// @name ...` to a \
          script; see CONTRIBUTING.md)",
         unnamed.join(", ")
      ));
   }
   if check {
      println!("hcs: {} plugins have a README line", found.len());
      return Ok(());
   }
   let path = root.join("README.md");
   let text = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
   let (Some(start), Some(end)) = (text.find("<!-- plugins:start"), text.find(END)) else {
      return Err("README.md has no plugins:start and plugins:end markers".to_owned());
   };
   let updated = format!("{}{}{}", &text[..start], feature_list(found), &text[end + END.len()..]);
   if updated != text {
      fs::write(&path, updated).map_err(|err| format!("{}: {err}", path.display()))?;
      println!("hcs: README.md plugin list rebuilt");
   }
   Ok(())
}

fn changelog(root: &Path) -> Result {
   let dir = root.join("changes");
   let mut notes: Vec<PathBuf> = fs::read_dir(&dir)
      .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
      .unwrap_or_default();
   notes.retain(|path| path.extension().is_some_and(|ext| ext == "md") && name(path) != "README.md");
   if notes.is_empty() {
      return Ok(());
   }
   notes.sort();
   let lines: String = notes
      .iter()
      .filter_map(|path| fs::read_to_string(path).ok())
      .flat_map(|text| text.lines().map(str::trim_end).filter(|line| !line.is_empty()).map(str::to_owned).collect::<Vec<_>>())
      .map(|line| format!("{line}\n"))
      .collect();
   let path = root.join("CHANGELOG.md");
   let text = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
   let heading = text.find("## Unreleased").ok_or("CHANGELOG.md has no Unreleased heading")?;
   let after = text[heading..].find('\n').map_or(text.len(), |end| heading + end + 1);
   let at = after + (text[after..].len() - text[after..].trim_start().len());
   fs::write(&path, format!("{}{lines}{}", &text[..at], &text[at..])).map_err(|err| format!("{}: {err}", path.display()))?;
   for note in &notes {
      fs::remove_file(note).map_err(|err| format!("{}: {err}", note.display()))?;
   }
   println!("hcs: {} change notes moved into CHANGELOG.md", notes.len());
   Ok(())
}

#[cfg(test)]
mod tests {
   use super::{
      feature_list,
      list,
      named,
      value,
   };

   #[test]
   fn finds_a_plugin_name() {
      assert!(named("#[sunbird_sdk::plugin(\n   name: \"Voice Count\",\n   version: \"1\",\n)]"));
      assert!(named("#[sunbird_sdk::plugin(name: \"DeArrow\", version: \"1\")]"));
      assert!(!named("#[sunbird_sdk::plugin(\n   description: \"Shows a name: here\",\n)]"));
      assert!(named("// @name Stream Deck Keys\n// @version 1.0.1\n"));
      assert!(!named("// @description No name\n"));
   }

   #[test]
   fn reads_the_member_list() {
      let manifest = "[workspace]\n# note\nmembers  = [\n   \"hc-a\",\n   \"hc-b\", # comment\n]\nresolver = \"3\"\n";
      assert_eq!(list(manifest, "members"), ["hc-a", "hc-b"]);
      assert_eq!(list("members = [\"hc-a\", \"hc-b\"]", "members"), ["hc-a", "hc-b"]);
      assert!(list("[workspace]", "members").is_empty());
   }

   #[test]
   fn reads_exclude_and_skips_comments() {
      let manifest = "# members and exclude are lists\nmembers = [ \"hc-*\" ]\nexclude = [ \"hc-deck\" ]\n";
      assert_eq!(list(manifest, "members"), ["hc-*"]);
      assert_eq!(list(manifest, "exclude"), ["hc-deck"]);
   }

   #[test]
   fn reads_quoted_values() {
      let manifest = "[package.metadata.hcs]\nsection = \"Chat\"\nblurb   = \'\'\'**A:** it\'s \"quoted\".\'\'\'\n";
      assert_eq!(value(manifest, "section").as_deref(), Some("Chat"));
      assert_eq!(value(manifest, "blurb").as_deref(), Some("**A:** it\'s \"quoted\"."));
      assert_eq!(value(manifest, "missing"), None);
   }

   #[test]
   fn reads_values_with_windows_line_ends() {
      let manifest = "[package]\r\nname = \"hc-a\"\r\n[package.metadata.hcs]\r\nsection = \"Voice\"\r\n";
      assert_eq!(value(manifest, "section").as_deref(), Some("Voice"));
   }

   #[test]
   fn groups_in_section_order() {
      let list = feature_list(vec![
         ("Look".into(), "**Z:** z".into()),
         ("Chat".into(), "**B:** b".into()),
         ("Chat".into(), "**a:** a".into()),
      ]);
      let chat = list.find("### Chat").unwrap();
      let look = list.find("### Look").unwrap();
      assert!(chat < look);
      assert!(list.find("**a:**").unwrap() < list.find("**B:**").unwrap());
   }
}
