mod logic;

use std::cell::RefCell;

use sunbird::plugin::{
   entities::Message,
   http::{
      Method,
      Request,
      fetch,
   },
   json::Value,
   ui::{
      Action,
      Choice,
      MessageAction,
      add_message_action,
      choose,
      copy,
      open_url,
      toast,
   },
};

#[derive(Clone, Copy, sunbird_sdk::Choice)]
enum Does {
   #[choice(value = "pick", label = "Pick a service and open it")]
   Pick,
   #[choice(value = "favourite", label = "Open my favourite service")]
   Favourite,
   #[choice(value = "page", label = "Copy the song.link page")]
   Page,
}

#[derive(sunbird_sdk::Settings)]
struct Options {
   #[setting(key = "label", title = "Menu row label", description = "The text of the row on messages with song links", default = "Open Song In…")]
   label:     String,
   #[setting(key = "does", title = "What the row does", description = "Pick a service each time, open your favourite, or copy the song.link page", default = Does::Pick)]
   does:      Does,
   #[setting(key = "favourite", title = "Favourite service", description = "song.link's name for it, like spotify, appleMusic, tidal, youtubeMusic or deezer", default = "spotify")]
   favourite: String,
   #[setting(key = "country", title = "Country", description = "Two-letter country code for store links", default = "AU")]
   country:   String,
}

thread_local! {
   static ROW: RefCell<Option<Action>> = const { RefCell::new(None) };
}

fn add_row(label: String) -> Result<(), String> {
   ROW.set(None);
   let action = add_message_action(0, &MessageAction {
      row:         Choice { label, icon: None, danger: false },
      priority:    0,
      conditional: true,
      children:    Vec::new(),
   })
   .map_err(|err| format!("message action: {}", err.name()))?;
   ROW.set(Some(action));
   Ok(())
}

/// The song.link answer for `link`: its page and each service's link, read from song.link's page
/// for the song, since its public API answers 401 (`PUBLIC_API_ACCESS_DEPRECATED`).
async fn look_up(link: &str, country: &str) -> Result<(Option<String>, Vec<(String, String)>), String> {
   let request = Request { method: Method::Get, url: logic::page_url(link, country), headers: Vec::new(), body: None };
   let response = fetch(request).await.map_err(|err| format!("{err:?}"))?;
   if response.status != 200 {
      return Err(format!("song.link said {}", response.status));
   }
   let html = String::from_utf8_lossy(&response.body);
   let json = logic::page_data(&html).and_then(Value::parse).ok_or("song.link's page has changed")?;
   let data = json.get("props").and_then(|props| props.get("pageProps")?.get("pageData"));
   let page = data.as_ref().and_then(|data| data.get("pageUrl")?.text());
   let services = data
      .and_then(|data| data.get("sections"))
      .map(|sections| sections.items())
      .unwrap_or_default()
      .iter()
      .flat_map(|section| section.get("links").map(|links| links.items()).unwrap_or_default())
      .filter_map(|entry| Some((entry.get("platform")?.text()?, entry.get("url")?.text()?)))
      .collect();
   Ok((page, services))
}

fn open(url: &str) {
   if let Err(err) = open_url(url) {
      toast(&format!("Could not open it: {}", err.name()));
   }
}

struct SongLink;

#[sunbird_sdk::plugin(
   name: "Song Link",
   platform: "desktop",
   settings: Options,
   grants: [http],
   description: "Opens a song someone shared in the music service you use, through song.link",
   version: "0.1.0",
   author: "DavidHiFi",
)]
impl Plugin for SongLink {
   async fn init() -> Result<(), String> {
      add_row(Options::load().label)
   }

   async fn setting_changed(key: OptionsKey, settings: Options) {
      if matches!(key, OptionsKey::Label) {
         let _ = add_row(settings.label);
      }
   }

   fn action_visible(_tag: u32, message: &Message) -> bool {
      message.content().is_some_and(|text| !logic::song_links(&text).is_empty())
   }

   async fn message_action(_tag: u32, _child: Option<u32>, message: &Message) {
      let options = Options::load();
      let Some(link) = message.content().and_then(|text| logic::song_links(&text).into_iter().next()) else {
         toast("No song link here");
         return;
      };
      let (page, mut services) = match look_up(&link, &options.country).await {
         Ok(found) => found,
         Err(err) => {
            toast(&err);
            return;
         },
      };
      match options.does {
         Does::Page => match page {
            Some(page) => {
               copy(&page);
               toast("Copied the song.link page");
            },
            None => toast("song.link has no page for it"),
         },
         Does::Favourite => {
            let favourite = options.favourite.trim();
            match services.iter().find(|(key, _)| key.eq_ignore_ascii_case(favourite)) {
               Some((_, url)) => open(url),
               None => toast(&format!("Not on {}", logic::service(favourite))),
            }
         },
         Does::Pick => {
            if services.is_empty() {
               toast("song.link found no services");
               return;
            }
            services.sort_by_key(|(key, _)| logic::service(key));
            let rows: Vec<Choice> = services
               .iter()
               .map(|(key, _)| Choice { label: logic::service(key), icon: None, danger: false })
               .collect();
            if let Some(picked) = choose(Some("Open in".to_owned()), None, rows).await
               && let Some((_, url)) = services.get(picked as usize)
            {
               open(url);
            }
         },
      }
   }
}
