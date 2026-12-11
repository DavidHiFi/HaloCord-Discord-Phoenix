// @name Show Badges In Chat
// @description Shows a message author's Discord badges and Nitro badge beside their name in chat. Only this device changes.
// @version 0.1.0
// @author DavidHiFi
// @permissions gateway discord

// Ported from Equicord's ShowBadgesInChat. The badges come from the author's public flags, read
// from messages as they arrive and load, and from Phoenix's cache. The Nitro badge needs the
// person's Nitro type, which Discord only sends with their profile, so it shows for people whose
// profile was opened since Discord started, the same as Equicord. Nothing is sent to Discord.

(() => {
  "use strict";

  const CDN = "https://cdn.discordapp.com/badge-icons/";
  /// How many people's badges are kept in memory.
  const REMEMBERED = 5000;

  /// Bit of the public flags, name, Discord's badge picture and the colour drawn on desktop, in
  /// Equicord's order.
  const PROFILE_BADGES = Object.freeze([
    [0, "Discord Staff", "5e74e9b61934fc1f67c65515d1f7e60d", 0xff5865f2],
    [1, "Partnered Server Owner", "3f9748e53446a137a052f3454e2de41e", 0xff4087ed],
    [2, "HypeSquad Events", "bf01d1073931f921909045f3a39fd264", 0xfffbb848],
    [6, "HypeSquad Bravery", "8a88d63823d8a71cd5e390baa45efa02", 0xff9c84ef],
    [7, "HypeSquad Brilliance", "011940fd013da3f7fb926e4a1cd2e618", 0xfff47b67],
    [8, "HypeSquad Balance", "3aa41de486fa12454c3761e8e223442e", 0xff45ddc0],
    [3, "Discord Bug Hunter", "2717692c7dca7289b35297368a940dd0", 0xff3ba55c],
    [14, "Discord Bug Hunter", "848f79194d4be5ff5f81505cbd0ce1e6", 0xfffaa61a],
    [17, "Early Verified Bot Developer", "6df5892e0f35b051f8b61eace34f4967", 0xff7289da],
    [9, "Early Supporter", "7060786766c9c840eb3019e725d2b358", 0xfff47fff],
    [18, "Moderator Programs Alumni", "fee1624003e2fee35cb398e125dc479b", 0xff00b0f4],
  ]);
  const NITRO = ["2ba85e8026a8614b640c2837bcdfe21b", 0xffff73fa];

  /// Desktop Phoenix draws a shape filled with one colour beside names, not a picture, so each
  /// badge is a coloured shield and Nitro a gem. Phones show Discord's own picture from `uri`.
  const SHIELD = '<svg viewBox="0 0 24 24"><path d="M12 2 4 5v6c0 5 3.4 9.7 8 11 4.6-1.3 8-6 8-11V5l-8-3Z"/></svg>';
  const GEM = '<svg viewBox="0 0 24 24"><path d="M6 3h12l4 6-10 12L2 9l4-6Z"/></svg>';

  const settings = phoenix.settings.define({
    showDiscordProfile: {
      type: "switch",
      title: "Show Discord profile badges",
      description: "HypeSquad, Discord Staff, Early Supporter, Bug Hunter and the rest.",
      default: true,
      onChange: () => redraw(),
    },
    showDiscordNitro: {
      type: "switch",
      title: "Show the Nitro badge",
      description: "Shown for people whose profile was opened since Discord started.",
      default: true,
      onChange: () => redraw(),
    },
    colourful: {
      type: "switch",
      title: "Colour each badge",
      description: "Draw each badge in its own colour. Off draws them all in the text colour.",
      default: true,
      onChange: () => redraw(),
    },
    order: {
      type: "select",
      title: "Order",
      description: "Which badges come first after the name.",
      options: [
        { value: "profile", label: "Profile badges, then Nitro" },
        { value: "nitro", label: "Nitro, then profile badges" },
      ],
      default: "profile",
      onChange: () => redraw(),
    },
    roundness: {
      type: "number",
      title: "Badge corner roundness",
      description: "How round each badge's corners are, in pixels. 0 keeps them square.",
      default: 0,
      onChange: () => redraw(),
    },
  });

  /// User id to `{ flags, premium }`; either may be missing.
  const people = new Map();
  const asked = new Set();

  function learn(userId, facts) {
    if (typeof userId !== "string") return false;
    const before = people.get(userId) || {};
    const after = { ...before };
    if (typeof facts.flags === "number") after.flags = facts.flags;
    if (typeof facts.premium === "number") after.premium = facts.premium;
    const changed = after.flags !== before.flags || after.premium !== before.premium;
    people.delete(userId);
    people.set(userId, after);
    while (people.size > REMEMBERED) {
      const oldest = people.keys().next().value;
      people.delete(oldest);
      asked.delete(oldest);
    }
    return changed;
  }

  function learnAuthor(message) {
    const author = message && message.author;
    if (author && learn(author.id, { flags: author.public_flags, premium: author.premium_type })) redraw(author.id);
  }

  function nitroName(premium) {
    if (premium === 3) return "Discord Nitro Basic";
    if (premium === 1) return "Discord Nitro Classic";
    return "Discord Nitro";
  }

  /// The badges to draw for someone, as `{ name, hash }` in order.
  function badgesFor(person) {
    const profile = [];
    const flags = person.flags | 0;
    if (settings.showDiscordProfile) {
      for (const [bit, name, hash, color] of PROFILE_BADGES) {
        if (flags & (1 << bit)) profile.push({ name, hash, color, svg: SHIELD });
      }
    }
    const nitro = [];
    if (settings.showDiscordNitro && (person.premium | 0) > 0) {
      nitro.push({ name: nitroName(person.premium), hash: NITRO[0], color: NITRO[1], svg: GEM });
    }
    return settings.order === "nitro" ? nitro.concat(profile) : profile.concat(nitro);
  }

  /// Phoenix's cache keys ids padded to 20 digits.
  const key = (id) => String(id).padStart(20, "0");

  function lookUp(userId) {
    if (asked.has(userId) || !phoenix.stores) return;
    asked.add(userId);
    phoenix.stores
      .sql("select json_extract(cast(v as text), '$.public_flags') as f from users where k = ?", key(userId))
      .then((rows) => {
        const flags = rows && rows[0] ? Number(rows[0].f) : NaN;
        if (Number.isFinite(flags) && learn(userId, { flags })) redraw(userId);
      })
      .catch(() => {});
  }

  function render(ctx) {
    const person = people.get(ctx.userId);
    if (!person || typeof person.flags !== "number") lookUp(ctx.userId);
    if (!person) return null;
    const badges = badgesFor(person);
    if (!badges.length) return null;
    const radius = Math.max(0, Number(settings.roundness) || 0);
    return {
      text: badges.map((b) => b.name).join(", "),
      icons: badges.map((b) => {
        const icon = { svg: b.svg, uri: `${CDN}${b.hash}.png`, radius };
        if (settings.colourful) icon.color = b.color;
        return icon;
      }),
    };
  }

  const decoration = phoenix.ui.addMessageHeaderDecoration
    ? phoenix.ui.addMessageHeaderDecoration({ render })
    : null;

  function redraw(userId) {
    if (decoration && decoration.update) decoration.update(userId);
  }

  for (const name of ["messageCreate", "messageUpdate"]) {
    const sig = phoenix.gateway[name];
    if (sig) phoenix.on(sig, learnAuthor);
  }

  phoenix.discord.onResponse({ method: "GET", pathSuffix: "/messages" }, (res) => {
    const list = res.json();
    if (Array.isArray(list)) list.forEach(learnAuthor);
    return undefined;
  });

  /// A profile carries the Nitro type, which messages leave out.
  phoenix.discord.onResponse({ method: "GET", pathSuffix: "/profile" }, (res) => {
    const profile = res.json();
    const user = profile && profile.user;
    if (!user) return undefined;
    const premium = typeof profile.premium_type === "number" ? profile.premium_type : user.premium_type;
    if (learn(user.id, { flags: user.public_flags ?? user.flags, premium: premium ?? 0 })) redraw(user.id);
    return undefined;
  });

  if (!decoration) phoenix.ui.toast("Show Badges In Chat: this Discord build cannot draw beside names");

  phoenix.onUnload(() => {
    people.clear();
    asked.clear();
  });
})();
