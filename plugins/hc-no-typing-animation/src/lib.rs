#[derive(sunbird_sdk::Settings)]
#[expect(dead_code, reason = "Sunbird holds the switch itself while this is on")]
struct Options {
   #[setting(
      key = "stillDots",
      title = "Still typing dots",
      description = "Keep the dots that show someone is typing still instead of bouncing",
      default = true,
      tweak = NoAnimationTypingDots
   )]
   still_dots: bool,
}

struct NoTypingAnimation;

#[sunbird_sdk::plugin(
   name: "No Typing Animation",
   platform: "windows-x86_64",
   settings: Options,
   grants: [],
   description: "Keeps the typing indicator's dots still",
   version: "0.1.0",
   author: "Biszare",
)]
impl Plugin for NoTypingAnimation {}
