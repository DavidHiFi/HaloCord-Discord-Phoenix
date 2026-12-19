// @description Lets the HaloCord Stream Deck keys drive Discord: mute, deafen, camera, screen share, push to talk, leave, and the fake voice switches.
// @version 1.2.0
// @author DavidHiFi
// @platform windows
// @permissions gateway discord http hooks
"use strict";

// The Stream Deck plugin serves a small bridge on this computer. This plugin
// asks it for key presses (one long request at a time), runs them with the
// client's own commands, and sends back the voice state the keys draw.
// Fake mute, deafen, camera and cut mic rewrite the outgoing voice state
// (gateway op 4), so other people see the fake while this client keeps its
// real state. Nothing here runs a command from inside a gateway hook: the
// command runner takes the store lock a hook already holds.

(() => {
  const VERSION = "1.2.0";

  const settings = phoenix.settings.define({
    port: { type: "number", title: "Bridge port", description: "Where the Stream Deck plugin listens on this computer.", default: 47830 },
    header: { type: "text", title: "Bridge header", description: "Header the bridge requires on every request, as Name: value.", default: "X-HaloCord-Deck: 1" },
    wait: { type: "number", title: "Wait per request (ms)", description: "How long one request waits for a key press. Keep it under 14000.", default: 10000 },
    retry: { type: "number", title: "Retry after a failed request (ms)", description: "Pause before asking again when the Stream Deck is closed.", default: 3000 },
    startTimeout: { type: "number", title: "Startup read timeout (ms)", description: "How long to wait for Discord to answer at startup before trying again.", default: 4000 },
    push: { type: "number", title: "State check (ms)", description: "How often a changed voice state is sent to the keys.", default: 250 },
    resendWait: { type: "number", title: "Resend wait (ms)", description: "How long to wait for Discord to resend the voice state after a fake switch.", default: 600 },
    resendToggle: { type: "switch", title: "Resend by toggling mute", description: "If Discord does not resend on its own, toggle mute twice so it does. Others may see a short blink.", default: true },
    fakeAutoEnable: { type: "switch", title: "Fake keys switch fake voice on", description: "Pressing a fake key while fake voice is off turns it on.", default: true },
    fakeAutoMute: { type: "switch", title: "Fake deafen mutes too", description: "Show you muted as well while fake deafen is on, as a real deafen does", default: true },
    gameName: { type: "text", title: "Fake game name", description: "What others see you playing while Fake Game is on.", default: "Minecraft" },
    swapInPlace: { type: "switch", title: "Swap screens without stopping", description: "While sharing, a screen key moves the live share to that screen without ending it. Off: stop the old share and start a new one.", default: true },
    jumpGap: { type: "number", title: "Screen jump gap (ms)", description: "When swapping is off or fails: after stopping one screen, wait this long before sharing the next, so Discord's late stop does not end the new share too.", default: 900 },
    jumpCheck: { type: "number", title: "Screen jump check (ms)", description: "How long after a jump to check the new share is still up, and start it again if Discord ended it. 0 turns the check off.", default: 1500 },
    screenOrder: { type: "text", title: "Screen order", description: "auto, or four screen numbers from Discord's list for slots 1 to 4 (left, main, right, top), like 2,1,3,4.", default: "auto" },
    verbose: { type: "switch", title: "Log every press", description: "Write each key press and its result to the HaloCord console.", default: false },
    status: { type: "notice", title: "Status", description: "Starts with Discord. The Stream Deck plugin must be running." },
  });

  const log = phoenix.log;
  const store = phoenix.storage;
  let running = true;
  phoenix.onUnload(() => { running = false; });

  const real = {
    known: false, inCall: false, guild: null, channel: null,
    mute: false, deaf: false, video: false,
    sharing: false, streamKey: null, screen: 0, pttMode: false, talking: false, muteHeld: false,
  };
  const fake = Object.assign(
    { enabled: true, mute: false, deafen: false, camera: false, stream: false, game: false, cutmic: false },
    store.get("fake") || {},
  );
  const routes = store.get("routes") || {};
  const support = {};
  let screens = [];
  let me = null;
  let names = null;
  let op4Sent = 0;
  let op3Sent = 0;
  let dirty = true;
  let heldMuteBefore = null;
  let cutmicMuted = false;

  // ---- one set of fake mute and deafen switches -----------------------------
  // While the Fake Voice plugin runs, it owns fake mute and fake deafen: its
  // panel buttons and these keys show and change the same two switches. It
  // stamps your own incoming voice state with them (STAMP), and a key press
  // rides to it on the next outgoing voice state (MARK), which it takes off
  // before Discord sees the frame. Without Fake Voice the keys keep their own
  // switches here, as before.
  const STAMP = "hc_fake_voice";
  const MARK = { mute: "hc_deck_fake_mute", deafen: "hc_deck_fake_deafen" };
  let linked = store.get("fakeLinked") === true;
  const pending = {};

  function setLinked(on) {
    if (linked === on) return;
    linked = on;
    store.set("fakeLinked", on);
    dirty = true;
    log.info(on ? "hc-deck: fake mute and deafen follow the Fake Voice plugin" : "hc-deck: Fake Voice is not running, the fake keys use their own switches");
  }

  /** Your own voice state as Discord echoes it: Fake Voice's stamp, or none. */
  function heardVoice(d) {
    if (!d || typeof d !== "object") return;
    const stamp = d[STAMP];
    if (stamp && typeof stamp === "object") {
      setLinked(true);
      let changed = false;
      for (const kind of ["mute", "deafen"]) {
        // A press still waiting to be sent is newer than this echo.
        if (kind in pending || typeof stamp[kind] !== "boolean" || fake[kind] === stamp[kind]) continue;
        fake[kind] = stamp[kind];
        changed = true;
      }
      if (changed) { store.set("fake", fake); dirty = true; }
      return;
    }
    if (!linked || me == null || String(d.user_id) !== me) return;
    setLinked(false);
    for (const kind of Object.keys(pending)) delete pending[kind];
    // The keys' own switches take over: send them now if they show anything.
    if (fake.enabled && real.inCall && (fake.mute || fake.deafen)) resend();
  }

  // ---- outgoing gateway frames -------------------------------------------

  function rewriteVoice(d) {
    op4Sent += 1;
    real.known = true;
    real.guild = d.guild_id == null ? null : String(d.guild_id);
    real.channel = d.channel_id == null ? null : String(d.channel_id);
    real.inCall = real.channel != null;
    real.mute = !!d.self_mute;
    real.deaf = !!d.self_deaf;
    real.video = !!d.self_video;
    if (!real.inCall) { real.sharing = false; real.streamKey = null; real.screen = 0; }
    dirty = true;
    const asked = linked ? Object.keys(pending) : [];
    if (!asked.length && (!fake.enabled || !real.inCall)) return d;
    const out = Object.assign({}, d);
    for (const kind of asked) { out[MARK[kind]] = pending[kind]; delete pending[kind]; }
    if (!fake.enabled || !real.inCall) return out;
    if (fake.cutmic) out.self_mute = false;
    if (!linked) {
      if (fake.mute) out.self_mute = true;
      if (fake.deafen) { out.self_deaf = true; if (settings.fakeAutoMute !== false) out.self_mute = true; }
    }
    if (fake.camera) out.self_video = true;
    return out;
  }

  function rewritePresence(d) {
    op3Sent += 1;
    if (!fake.enabled || !fake.game) return d;
    const name = settings.gameName || "Minecraft";
    const others = Array.isArray(d.activities) ? d.activities.filter((a) => !(a && a.type === 0 && a.name === name)) : [];
    support["fake-game"] = true;
    dirty = true;
    return Object.assign({}, d, { activities: [{ name, type: 0 }, ...others] });
  }

  if (phoenix.gateway && phoenix.gateway.onSend) {
    phoenix.gateway.onSend(4, rewriteVoice);
    phoenix.gateway.onSend(3, rewritePresence);
    phoenix.gateway.onSend(18, (d) => {
      real.sharing = true;
      const kind = d.type || "guild";
      real.streamKey = d.guild_id ? `${kind}:${d.guild_id}:${d.channel_id}:${me || ""}` : `call:${d.channel_id}:${me || ""}`;
      dirty = true;
    });
    phoenix.gateway.onSend(19, () => { real.sharing = false; real.streamKey = null; real.screen = 0; dirty = true; });
    if (phoenix.gateway.voiceStateUpdate) phoenix.on(phoenix.gateway.voiceStateUpdate, heardVoice);
    else setLinked(false);
  } else {
    log.warn("hc-deck: no outgoing gateway hook on this client, fake keys are off");
    for (const kind of ["fake-mute", "fake-deafen", "fake-camera", "fake-cutmic", "fake-game"]) {
      support[kind] = "this client has no outgoing gateway hook";
    }
  }

  // ---- client commands ----------------------------------------------------

  const has = (name) => !names || names.has(name);

  async function command(name, args) {
    const result = await phoenix.discord.command(name, args || {});
    return result;
  }

  /** Tries each [name, args] in turn, starting with the one that worked last time. */
  async function attempt(action, candidates) {
    const list = candidates.filter(([name]) => has(name));
    const first = routes[action];
    const order = list.map((_, i) => i);
    if (first != null && first < list.length) order.sort((a, b) => (b === first) - (a === first));
    let lastError = list.length ? "" : "Discord has no command for this";
    for (const index of order) {
      const [name, args] = list[index];
      try {
        const result = await command(name, args);
        if (routes[action] !== index) { routes[action] = index; store.set("routes", routes); }
        support[action] = true;
        return { ok: true, via: name, result };
      } catch (error) {
        lastError = `${name}: ${String(error && error.message ? error.message : error)}`;
      }
    }
    // Only a route Discord does not have marks the key as not available; any
    // other failure (not in a call, a busy device) just fails this press.
    if (!list.length || /unknown variant|no command|unknown command/i.test(lastError)) support[action] = lastError;
    return { ok: false, error: lastError };
  }

  /** Runs one command, quietly, and returns its result or null. */
  async function quiet(name, args) {
    if (!has(name)) return null;
    try { return await command(name, args); } catch { return null; }
  }

  function find(value, keys) {
    if (!value || typeof value !== "object") return undefined;
    for (const k of keys) if (k in value) return value[k];
    for (const v of Object.values(value)) {
      if (v && typeof v === "object") {
        const hit = find(v, keys);
        if (hit !== undefined) return hit;
      }
    }
    return undefined;
  }

  function syncSharing(state) {
    const stream = find(state, ["self_stream", "streaming"]);
    if (stream === undefined) return;
    real.sharing = !!stream;
    if (!stream) { real.screen = 0; real.streamKey = null; }
    dirty = true;
  }

  async function readVoiceState() {
    const state = await quiet("voice_state");
    if (state && !real.known) {
      const channel = find(state, ["channel_id", "channel"]);
      if (channel !== undefined) {
        real.channel = channel == null ? null : String(typeof channel === "object" ? channel.id : channel);
        real.inCall = real.channel != null;
      }
      const guild = find(state, ["guild_id"]);
      if (guild !== undefined) real.guild = guild == null ? null : String(guild);
      const mute = find(state, ["self_mute", "mute", "muted"]);
      if (mute !== undefined) real.mute = !!mute;
      const deaf = find(state, ["self_deaf", "deaf", "deafened"]);
      if (deaf !== undefined) real.deaf = !!deaf;
      const video = find(state, ["self_video", "video"]);
      if (video !== undefined) real.video = !!video;
    }
    // Discord's own answer wins: the start and stop messages are not always
    // seen (a reload, a share started elsewhere), and a stale flag turns a
    // press on the live screen into a restart instead of a stop.
    syncSharing(state);
    const mode = await quiet("voice_input_mode");
    if (mode != null) {
      const text = JSON.stringify(mode).toLowerCase();
      const ptt = find(mode, ["push_to_talk", "ptt"]);
      real.pttMode = typeof ptt === "boolean" ? ptt : /"mode":\s*"push/.test(text);
    }
    dirty = true;
  }

  // ---- screens ------------------------------------------------------------

  function bounds(screen) {
    if (!screen || typeof screen !== "object") return null;
    const b = screen.bounds || screen.rect || screen.frame || screen;
    const x = Number(b.x ?? b.left), y = Number(b.y ?? b.top);
    const w = Number(b.width ?? (b.right != null ? b.right - x : NaN));
    const h = Number(b.height ?? (b.bottom != null ? b.bottom - y : NaN));
    return [x, y, w, h].every(Number.isFinite) ? { x, y, w, h } : null;
  }

  /** Slot 2 is the main screen, 1 the nearest on its left, 3 on its right, 4 above it. */
  function slotsFor(list) {
    const order = String(settings.screenOrder || "auto").trim().toLowerCase();
    if (order !== "auto" && order !== "") {
      const used = new Set();
      const slots = order.split(/[\s,;]+/).filter(Boolean).slice(0, 4).map((n) => {
        if (!/^\d+$/.test(n)) return null;
        const at = Number(n) - 1;
        if (at < 0 || at >= list.length || used.has(at)) return null;
        used.add(at);
        return list[at];
      });
      while (slots.length < 4) slots.push(null);
      return slots;
    }
    const placed = list.map((s) => ({ s, b: bounds(s) }));
    // This client's screen list carries no bounds, so there is no geometry
    // to guess from: slot N is entry N, matching its "Screen N" names. The
    // screen order setting remaps them when that guess is wrong.
    if (placed.some((p) => !p.b)) return [0, 1, 2, 3].map((i) => list[i] || null);
    const main = placed.find((p) => p.s.primary || p.s.is_primary || (p.b.x === 0 && p.b.y === 0)) || placed[0];
    const taken = new Set([main]);
    const near = (pick, dist) => {
      const hit = placed.filter((p) => !taken.has(p) && pick(p.b)).sort((a, b) => dist(a.b) - dist(b.b))[0];
      if (hit) taken.add(hit);
      return hit;
    };
    const m = main.b;
    const levelY = (b) => b.y < m.y + m.h && m.y < b.y + b.h;
    const levelX = (b) => b.x < m.x + m.w && m.x < b.x + b.w;
    const left = near((b) => b.x + b.w <= m.x && levelY(b), (b) => m.x - (b.x + b.w));
    const right = near((b) => b.x >= m.x + m.w && levelY(b), (b) => b.x - (m.x + m.w));
    const top = near((b) => b.y + b.h <= m.y && levelX(b), (b) => m.y - (b.y + b.h));
    return [left, main, right, top].map((p) => (p ? p.s : null));
  }

  async function readScreens() {
    const got = (await quiet("voice_screens")) || (await quiet("voice_go_live_sources"));
    // A failed read keeps the last known list: one missed answer must not
    // blank every screen key until the next press.
    if (got == null) return;
    let list;
    if (Array.isArray(got)) list = got;
    else if (typeof got === "object") {
      list = Object.values(got).find(Array.isArray);
      if (list === undefined) return;
    } else return;
    screens = slotsFor(list);
    dirty = true;
  }

  function screenId(s) {
    if (s == null) return null;
    if (typeof s === "string") return s || null;
    if (typeof s === "number") return Number.isFinite(s) ? s : null;
    if (typeof s !== "object") return null;
    for (const key of ["id", "source_id", "sourceId", "handle", "source"]) {
      const value = s[key];
      if (typeof value === "string" && value) return value;
      if (typeof value === "number" && Number.isFinite(value)) return value;
      if (value && typeof value === "object") {
        const nested = screenId(value);
        if (nested != null) return nested;
      }
    }
    return typeof s.name === "string" && s.name ? s.name : null;
  }

  const screenKind = (s) => {
    if (!s || typeof s !== "object") return "screen";
    const kind = s.kind || s.type;
    return typeof kind === "string" && kind ? kind : "screen";
  };

  // The client's start_stream takes no source, so a screen key has to set
  // the video source first. Discord's own op for that is SetVideoSource
  // {id, kind}; the Sunbird fork answers the matching set_video_source
  // command (older calls used the name set_stream_source, which the fork
  // still accepts). Screen keys send kind "screen" unless Discord's own
  // list for that entry says otherwise.
  //
  // null: untried, true: the fork hook answered, false: this loader has no
  // such command. Only a missing command settles it, so a timeout or a bad
  // id on one press does not switch the hook off for later presses. This
  // calls the command directly instead of through quiet(), because a
  // fork-only command never appears in Discord's hello list and quiet()
  // would filter it out forever.
  let streamSourceWorks = null;
  async function trySetStreamSource(source) {
    if (streamSourceWorks === false) return false;
    const id = screenId(source);
    if (id == null) return false;
    try {
      await command("set_video_source", { id: String(id), kind: screenKind(source) });
      streamSourceWorks = true;
      return true;
    } catch (error) {
      const message = String(error && error.message ? error.message : error);
      // Loaders up to 23157e6a store the source but answer {}, which the
      // runtime reports this way. The source is set.
      if (/neither ok nor error/i.test(message)) { streamSourceWorks = true; return true; }
      if (/unknown variant|unknown command|no such command/i.test(message)) streamSourceWorks = false;
      return false;
    }
  }

  // ---- fake voice ---------------------------------------------------------

  async function resend() {
    const seen = op4Sent;
    await attempt("resend", [
      ["set_self_mute_deaf", { self_mute: real.mute, self_deaf: real.deaf }],
      ["set_self_mute_deaf", { mute: real.mute, deaf: real.deaf }],
    ]);
    for (let waited = 0; waited < settings.resendWait && op4Sent === seen; waited += 50) await phoenix.sleep(50);
    if (op4Sent !== seen || !settings.resendToggle) return op4Sent !== seen;
    await attempt("mute", [["toggle_self_mute", {}]]);
    await phoenix.sleep(150);
    await attempt("mute", [["toggle_self_mute", {}]]);
    return op4Sent !== seen;
  }

  const NO_FAKE_STREAM = "HaloCord gives plugins no way to announce a stream without really sharing a screen";
  support["fake-stream"] = NO_FAKE_STREAM;

  async function setFake(kind, on) {
    if (kind === "stream") return { ok: false, error: NO_FAKE_STREAM };
    fake[kind] = on;
    if (on && kind !== "enabled" && settings.fakeAutoEnable) fake.enabled = true;
    store.set("fake", fake);
    dirty = true;
    if (kind === "game") {
      // The fake game rides on the next presence update Discord sends by itself.
      support["fake-game"] = op3Sent > 0 ? true : "shows from Discord's next presence update";
      return { ok: true };
    }
    // Fake Voice owns these two: ask it on the next voice state, and show the
    // switch now; its stamp on the echo confirms or corrects it.
    if (linked && (kind === "mute" || kind === "deafen")) pending[kind] = on;
    if (!real.inCall) return { ok: true, note: "applies when you join a call" };
    // Cut mic really mutes this client while the voice state tells others it is unmuted.
    const wantMuted = fake.enabled && fake.cutmic;
    if (wantMuted && !real.mute) {
      cutmicMuted = true;
      return attempt("mute", [["toggle_self_mute", {}]]);
    }
    if (!wantMuted && cutmicMuted) {
      cutmicMuted = false;
      if (real.mute) return attempt("mute", [["toggle_self_mute", {}]]);
    }
    const resent = await resend();
    support[`fake-${kind}`] = resent ? true : "Discord did not resend the voice state";
    return resent ? { ok: true } : { ok: false, error: support[`fake-${kind}`] };
  }

  // ---- key presses ----------------------------------------------------------

  async function press(action) {
    const startShare = async (source, slot) => {
      const id = screenId(source);
      // Routes are cached by index, and the candidate list changes shape
      // with and without an id, so one shared "share" route would point at
      // a different candidate on the next press. Each screen slot keeps
      // its own route; the plain share key keeps "share".
      const routeKey = slot ? `share-${slot}` : "share";
      // Set the source before starting, then start with no source field:
      // the client ignores the choice otherwise and shares the primary
      // screen. When the source cannot be set, a screen key shares nothing:
      // showing a call the wrong monitor is worse than a key that fails.
      if (id != null && !(await trySetStreamSource(source)) && slot) {
        return { ok: false, error: "this HaloCord build cannot choose a screen, so nothing was shared" };
      }
      const done = await attempt(routeKey, [
        ["start_stream", {}],
      ]);
      // The Stream Deck keys look sharing support up under "share", so a
      // per-slot result still has to say whether sharing works at all.
      if (done.ok) support.share = true;
      else if (typeof support[routeKey] === "string" && support.share !== true) support.share = support[routeKey];
      return done;
    };
    // The stream key comes from our own start message. A share started
    // before this plugin loaded has none, so build it from the call Discord
    // reports: stop_stream needs the key.
    const currentStreamKey = async () => {
      if (real.streamKey) return real.streamKey;
      const state = await quiet("voice_state");
      const guild = find(state, ["guild_id"]);
      const channel = find(state, ["channel_id"]);
      if (!channel || !me) return null;
      return guild ? `guild:${guild}:${channel}:${me}` : `call:${channel}:${me}`;
    };
    const stopShare = async () => {
      const key = await currentStreamKey();
      const done = await attempt("stop-share", [
        ...(key ? [["stop_stream", { stream_key: key }]] : []),
        ["stop_stream", {}],
      ]);
      if (done.ok) { real.sharing = false; real.screen = 0; real.streamKey = null; dirty = true; }
      return done;
    };
    switch (action) {
      case "mute": return attempt("mute", [["toggle_self_mute", {}]]);
      case "deafen": return attempt("deafen", [["toggle_self_deaf", {}]]);
      case "camera":
        return real.video
          ? attempt("camera-off", [["stop_camera", {}]])
          : attempt("camera", [["start_camera", {}]]);
      case "share": return real.sharing ? stopShare() : startShare(null);
      case "voice-mode": {
        const mode = real.pttMode ? "voice_activity" : "push_to_talk";
        const camel = real.pttMode ? "VoiceActivity" : "PushToTalk";
        const done = await attempt("voice-mode", [
          ["set_voice_input_mode", { mode }], ["set_voice_input_mode", { input_mode: mode }],
          ["set_voice_input_mode", { mode: camel }], ["set_push_to_talk", { enabled: !real.pttMode }],
        ]);
        if (done.ok) { real.pttMode = !real.pttMode; dirty = true; }
        return done;
      }
      case "talk-down": case "talk-up": {
        const active = action === "talk-down";
        const done = await attempt("talk", [["set_ptt_active", { active }], ["set_ptt_active", { value: active }]]);
        if (done.ok) { real.talking = active; dirty = true; }
        return done;
      }
      case "mute-hold-down": {
        if (real.muteHeld) return { ok: true };
        heldMuteBefore = real.mute;
        const done = await attempt("mutehold", [
          ["set_self_mute_deaf", { self_mute: true, self_deaf: real.deaf }],
          ...(real.mute ? [] : [["toggle_self_mute", {}]]),
        ]);
        if (done.ok) { real.muteHeld = true; dirty = true; }
        return done;
      }
      case "mute-hold-up": {
        if (!real.muteHeld) return { ok: true };
        real.muteHeld = false;
        dirty = true;
        if (heldMuteBefore) return { ok: true };
        return attempt("mutehold", [
          ["set_self_mute_deaf", { self_mute: false, self_deaf: real.deaf }],
          ["toggle_self_mute", {}],
        ]);
      }
      case "leave":
        if (!real.inCall) return { ok: true, note: "not in a call" };
        return attempt("leave", [["leave_voice", {}]]);
      case "screen-1": case "screen-2": case "screen-3": case "screen-4": {
        await readScreens();
        const slot = Number(action.slice(-1));
        const target = screens[slot - 1];
        if (!target) return { ok: false, error: `no screen in slot ${slot}` };
        syncSharing(await quiet("voice_state"));
        if (real.sharing && real.screen === slot) return stopShare();
        if (real.sharing && settings.swapInPlace !== false) {
          // A start while sharing re-aims the live share at the newly set
          // screen: Discord switches the capture and the share never ends,
          // so viewers just see the other screen appear.
          const swapped = await startShare(target, slot);
          if (swapped.ok) {
            real.sharing = true;
            real.screen = slot;
            dirty = true;
            return swapped;
          }
          log.info(`hc-deck: swapping to screen ${slot} failed (${swapped.error}), stopping and starting instead`);
        }
        if (real.sharing) {
          const stopped = await stopShare();
          if (!stopped.ok) return stopped;
          // Discord reports the stop a moment later; starting before that
          // would let the late stop clear the new share's state.
          for (let waited = 0; real.sharing && waited < 2000; waited += 50) await phoenix.sleep(50);
          // Discord drops its own share at once, but the server's delete for
          // the old share lands a few hundred ms later. The new share has the
          // same stream key, so a start before that delete is ended by it.
          await phoenix.sleep(Math.max(0, Math.min(5000, Number(settings.jumpGap) || 0)));
          const done = await startShare(target, slot);
          if (!done.ok) return done;
          real.sharing = true;
          real.screen = slot;
          const check = Math.max(0, Math.min(5000, Number(settings.jumpCheck) || 0));
          if (check > 0) {
            await phoenix.sleep(check);
            const stream = find(await quiet("voice_state"), ["self_stream", "streaming"]);
            if (stream === false && real.screen === slot) {
              log.info(`hc-deck: screen ${slot} share was ended by the old share's stop, starting it again`);
              const again = await startShare(target, slot);
              if (again.ok) { real.sharing = true; real.screen = slot; }
              return again;
            }
          }
          return done;
        }
        const done = await startShare(target, slot);
        if (done.ok) { real.sharing = true; real.screen = slot; }
        return done;
      }
      case "fake-enabled": return setFake("enabled", !fake.enabled);
      case "fake-mute": return setFake("mute", !fake.mute);
      case "fake-deafen": return setFake("deafen", !fake.deafen);
      case "fake-camera": return setFake("camera", !fake.camera);
      case "fake-stream": return setFake("stream", !fake.stream);
      case "fake-game": return setFake("game", !fake.game);
      case "fake-cutmic": return setFake("cutmic", !fake.cutmic);
      case "refresh": await readVoiceState(); await readScreens(); return { ok: true };
      default: return { ok: false, error: `unknown key ${action}` };
    }
  }

  function snapshot() {
    return {
      ok: true, ready: real.known || real.inCall, version: VERSION,
      inCall: real.inCall, mute: real.mute, deafen: real.deaf, camera: real.video, canFilm: real.inCall,
      sharing: real.sharing, canShare: real.inCall, pttMode: real.pttMode, talking: real.talking, muteHeld: real.muteHeld,
      fakeEnabled: fake.enabled, fakeMute: fake.mute, fakeDeafen: fake.deafen, fakeCamera: fake.camera,
      fakeStream: fake.stream, fakeGame: fake.game, fakeCutmic: fake.cutmic, fakeLinked: linked,
      screens: [1, 2, 3, 4].map((slot) => ({ slot, present: !!screens[slot - 1], active: real.sharing && real.screen === slot })),
      support,
    };
  }

  // ---- bridge -----------------------------------------------------------------

  function headers() {
    const [name, ...rest] = String(settings.header || "X-HaloCord-Deck: 1").split(":");
    return { [name.trim()]: rest.join(":").trim(), "Content-Type": "application/json" };
  }

  const base = () => `http://127.0.0.1:${Math.round(Number(settings.port) || 47830)}`;

  async function post(path, body) {
    return phoenix.fetch(base() + path, { method: "POST", headers: headers(), body });
  }

  async function askLoop() {
    let failing = false;
    while (running) {
      try {
        const wait = Math.max(1000, Math.min(14000, Number(settings.wait) || 10000));
        const answer = await phoenix.fetch(`${base()}/sunbird/next?wait=${wait}`, { headers: headers() });
        if (failing) { log.info("hc-deck: connected to the Stream Deck bridge"); failing = false; dirty = true; }
        if (answer.status === 200) {
          const job = answer.json();
          let outcome;
          try { outcome = await press(String(job.action)); } catch (error) { outcome = { ok: false, error: String(error) }; }
          if (settings.verbose) log.info(`hc-deck: ${job.action} -> ${outcome.ok ? "ok" : outcome.error}`);
          await post("/sunbird/result", { id: job.id, ok: !!outcome.ok, error: outcome.error || "", via: outcome.via || "", state: snapshot() });
          dirty = false;
        } else if (answer.status !== 204) {
          throw new Error(`bridge answered ${answer.status}`);
        }
      } catch (error) {
        if (!failing) log.info(`hc-deck: Stream Deck bridge not reachable (${String(error && error.message ? error.message : error)}), retrying`);
        failing = true;
        await phoenix.sleep(Math.max(500, Number(settings.retry) || 3000));
      }
    }
  }

  async function pushLoop() {
    let last = "";
    let lastSent = 0;
    let screenTicks = 0;
    while (running) {
      await phoenix.sleep(Math.max(100, Number(settings.push) || 250));
      // Screens have no gateway hook to stay fresh with, so re-read them
      // about every 20 ticks or a plugged or unplugged monitor only shows
      // on the next press.
      screenTicks += 1;
      if (screenTicks >= 20) { screenTicks = 0; await readScreens(); }
      lastSent += 1;
      if (!dirty && lastSent < 20) continue;
      const body = JSON.stringify(snapshot());
      if (body === last && lastSent < 20) { dirty = false; continue; }
      try {
        await post("/sunbird/state", body);
        last = body;
        dirty = false;
        lastSent = 0;
      } catch { /* the ask loop reports the bridge being away */ }
    }
  }

  /** Resolves to the promise's value, or to `fallback` once `ms` pass. */
  function within(promise, ms, fallback) {
    return Promise.race([promise, phoenix.sleep(ms).then(() => fallback)]);
  }

  // Discord can start before an account signs in. Its commands then fail or
  // never answer, so the bridge loops start first and the reads retry until
  // a signed-in client answers them.
  async function warmUp() {
    const limit = Math.max(500, Number(settings.startTimeout) || 4000);
    for (let round = 0; running; round += 1) {
      try {
        const user = await within(phoenix.discord.me(), limit, null);
        me = user && user.id ? String(user.id) : null;
      } catch { me = null; }
      let ready = false;
      try {
        const hello = await within(command("hello"), limit, null);
        if (hello) {
          const text = JSON.stringify(hello);
          const found = new Set((text.match(/"[a-z][a-z0-9_]{2,60}"/g) || []).map((s) => s.slice(1, -1)));
          if (found.has("toggle_self_mute")) names = found;
          ready = me != null;
          try { await post("/sunbird/hello", text); } catch { /* bridge not up yet */ }
        }
      } catch (error) {
        if (round === 0) log.info(`hc-deck: command list not available (${String(error)}), trying every route`);
      }
      await within(readVoiceState(), limit, null);
      await within(readScreens(), limit, null);
      if (ready) return true;
      await phoenix.sleep(Math.max(500, Number(settings.retry) || 3000));
    }
    return false;
  }

  async function start() {
    pushLoop();
    askLoop();
    log.info(`hc-deck ${VERSION}: started`);
    if (await warmUp()) log.info("hc-deck: signed in, voice state and screens read");
  }

  start();
})();
