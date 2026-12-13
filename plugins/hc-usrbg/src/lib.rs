mod logic;

use std::{
   cell::RefCell,
   collections::HashMap,
};

use exports::sunbird::plugin::ui_handler::Event;
use sunbird::plugin::{
   host::now,
   http::{
      FetchError,
      Method,
      Request,
      fetch,
   },
   json::Value,
   types::Place,
   ui::{
      Align,
      Component,
      Image,
      Mounted,
      Node,
      ProfileTab,
      Space,
      Stack,
      Text,
      TextStyle,
      add_profile_tab,
      toast,
   },
};

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(
      key = "api",
      title = "USRBG address",
      description = "Where the list of banners is read",
      default = "https://usrbg.is-hardlyonfire.com/users"
   )]
   api:           String,
   #[setting(
      key = "tab",
      title = "Banner tab on profiles",
      description = "A tab on profiles showing the person's USRBG banner. Desktop adds it to a message's menu as a page",
      default = true
   )]
   tab:           bool,
   #[setting(key = "width", title = "Banner width", description = "The picture's width in pixels", default = 600.0)]
   width:         f64,
   #[setting(key = "height", title = "Banner height", description = "The picture's height in pixels", default = 240.0)]
   height:        f64,
   #[setting(
      key = "cacheMinutes",
      title = "Keep the list for",
      description = "Minutes before the banner list is read again",
      default = 30.0
   )]
   cache_minutes: f64,
}

const TAB: u32 = 1;
const PAGE: u32 = 2;
/// The most banners kept from one answer.
const MOST_USERS: usize = 100_000;

/// The banner list: where the pictures live, and each person's version mark.
struct Banners {
   endpoint: String,
   bucket:   String,
   prefix:   String,
   users:    HashMap<u64, String>,
   at:       u64,
}

thread_local! {
   static TAB_HANDLE: RefCell<Option<ProfileTab>> = const { RefCell::new(None) };
   static PAGE_SHOWN: RefCell<Option<Mounted>> = const { RefCell::new(None) };
   static BANNERS: RefCell<Option<Banners>> = const { RefCell::new(None) };
}

fn place_tab(shown: bool) {
   let tab = shown.then(|| add_profile_tab(TAB, "USRBG", 0).ok()).flatten();
   TAB_HANDLE.with_borrow_mut(|held| *held = tab);
}

fn words(text: &str, style: TextStyle) -> Component {
   Component::Text(Text { value: text.to_owned(), style, color: None })
}

/// Reads the banner list from `json`, or none when it is not the shape USRBG serves.
fn read(json: &Value, at: u64) -> Option<Banners> {
   let text = |name: &str| json.get(name).and_then(|value| value.text());
   let mut users = HashMap::new();
   for (key, value) in json.get("users")?.entries() {
      if users.len() >= MOST_USERS {
         break;
      }
      if let (Ok(id), Some(etag)) = (key.parse(), value.text()) {
         users.insert(id, etag);
      }
   }
   Some(Banners {
      endpoint: text("endpoint")?,
      bucket: text("bucket")?,
      prefix: text("prefix")?,
      users,
      at,
   })
}

/// The banner list, read now if the kept one is old.
async fn banners(options: &Options) -> Result<(), String> {
   let minutes = options.cache_minutes.clamp(0.0, 1440.0) as u64;
   let at = now();
   if BANNERS.with_borrow(|kept| kept.as_ref().is_some_and(|kept| logic::fresh(kept.at, at, minutes))) {
      return Ok(());
   }
   let request = Request {
      method:  Method::Get,
      url:     options.api.clone(),
      headers: Vec::new(),
      body:    None,
   };
   let response = fetch(request).await.map_err(|err| match err {
      FetchError::BadUrl => "the address is not a web address".to_owned(),
      FetchError::Timeout => "the request timed out".to_owned(),
      FetchError::TooLarge => "the answer is too large".to_owned(),
      FetchError::Network(why) => why,
   })?;
   if response.status != 200 {
      return Err(format!("USRBG answered {}", response.status));
   }
   let text = String::from_utf8(response.body).map_err(|_| "the answer is not text".to_owned())?;
   let json = Value::parse(&text).ok_or("the answer is not JSON")?;
   let read = read(&json, at).ok_or("the answer is not a banner list")?;
   BANNERS.with_borrow_mut(|kept| *kept = Some(read));
   Ok(())
}

/// The banner picture for `user`, if they have one.
fn banner(user: u64) -> Option<String> {
   BANNERS.with_borrow(|kept| {
      let kept = kept.as_ref()?;
      let etag = kept.users.get(&user)?;
      Some(logic::image_url(&kept.endpoint, &kept.bucket, &kept.prefix, user, etag))
   })
}

fn node(tag: u32, component: &Component) -> Result<Node, String> {
   Node::create(tag, component).map_err(|err| err.name().to_owned())
}

async fn show(user: u64) {
   let options = Options::load();
   if let Err(err) = banners(&options).await {
      toast(&format!("USRBG: {err}"));
      return;
   }
   let Some(url) = banner(user) else {
      toast("This person has no USRBG banner");
      return;
   };
   let width = logic::pixels(options.width, 600);
   let height = logic::pixels(options.height, 240);
   let built = node(PAGE, &Component::Column(Stack { gap: Space::Sm, align: Align::Center, wrap: false })).and_then(|root| {
      root.insert(&node(PAGE + 1, &Component::Image(Image { url, width, height }))?, None);
      root.insert(&node(PAGE + 2, &words("Banner from USRBG", TextStyle::Muted))?, None);
      Ok(root)
   });
   let root = match built {
      Ok(root) => root,
      Err(err) => {
         toast(&format!("USRBG: could not draw the banner ({err})"));
         return;
      },
   };
   let shown = TAB_HANDLE.with_borrow(|tab| tab.as_ref().map(|tab| tab.show(user, &root)).map(|shown| shown.map_err(|err| err.name().to_owned())));
   match shown {
      Some(Ok(mounted)) => PAGE_SHOWN.with_borrow_mut(|held| *held = Some(mounted)),
      Some(Err(err)) => toast(&format!("USRBG: could not open the banner ({err})")),
      None => {},
   }
}

struct Usrbg;

#[sunbird_sdk::plugin(
   settings: Options,
   grants: [http],
   description: "Shows someone's USRBG banner on their profile",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for Usrbg {
   async fn init() -> Result<(), String> {
      place_tab(Options::load().tab);
      Ok(())
   }

   async fn setting_changed(key: OptionsKey, options: Options) {
      if matches!(key, OptionsKey::Tab) {
         place_tab(options.tab);
      }
      if matches!(key, OptionsKey::Api | OptionsKey::CacheMinutes) {
         BANNERS.with_borrow_mut(|kept| *kept = None);
      }
   }

   async fn ui_event(tag: u32, event: Event, _place: Place) {
      if let (TAB, Event::Opened(user)) = (tag, event) {
         show(user).await;
      }
   }
}
