// @name Stream Deck Keys
// @description Lets the HaloCord Stream Deck keys drive Discord: mute, deafen, camera, screen share, push to talk, leave, and the fake voice switches.
// @version 1.0.1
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
  const VERSION = "1.0.1";
  const WATCH_TOGETHER = "880218394199220334";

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
    gameName: { type: "text", title: "Fake game name", description: "What others see you playing while Fake Game is on.", default: "Minecraft" },
    screenOrder: { type: "text", title: "Screen order", description: "auto, or four screen numbers from Discord's list for slots 1 to 4 (left, main, right, top), like 2,1,3,4.", default: "auto" },
    verbose: { type: "switch", title: "Log every press", description: "Write each key press and its result to the Sunbird console.", default: false },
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
    if (!fake.enabled || !real.inCall) return d;
    const out = Object.assign({}, d);
    if (fake.cutmic) out.self_mute = false;
    if (fake.mute) out.self_mute = true;
    if (fake.deafen) { out.self_deaf = true; out.self_mute = true; }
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
      const stream = find(state, ["self_stream", "streaming"]);
      if (stream !== undefined) real.sharing = !!stream;
    }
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
    const b = screen.bounds || screen.rect || screen.frame || screen;
    const x = Number(b.x ?? b.left), y = Number(b.y ?? b.top);
    const w = Number(b.width ?? (b.right != null ? b.right - x : NaN));
    const h = Number(b.height ?? (b.bottom != null ? b.bottom - y : NaN));
    return [x, y, w, h].every(Number.isFinite) ? { x, y, w, h } : null;
  }

  /** Slot 2 is the main screen, 1 the nearest on its left, 3 on its right, 4 above it. */
  function slotsFor(list) {
    const order = String(settings.screenOrder || "auto").trim();
    if (order !== "auto") {
      return order.split(/[\s,]+/).slice(0, 4).map((n) => list[Number(n) - 1] || null);
    }
    const placed = list.map((s) => ({ s, b: bounds(s) }));
    if (placed.some((p) => !p.b)) return [list[1] || null, list[0] || null, list[2] || null, list[3] || null];
    const main = placed.find((p) => p.s.primary || p.s.is_primary || (p.b.x === 0 && p.b.y === 0)) || placed[0];
    const near = (pick, dist) => placed.filter((p) => p !== main && pick(p.b)).sort((a, b) => dist(a.b) - dist(b.b))[0];
    const m = main.b;
    const left = near((b) => b.x + b.w <= m.x, (b) => m.x - (b.x + b.w));
    const right = near((b) => b.x >= m.x + m.w, (b) => b.x - (m.x + m.w));
    const top = near((b) => b.y + b.h <= m.y, (b) => m.y - (b.y + b.h));
    return [left, main, right, top].map((p) => (p ? p.s : null));
  }

  async function readScreens() {
    const got = (await quiet("voice_screens")) || (await quiet("voice_go_live_sources"));
    const list = Array.isArray(got) ? got : got && typeof got === "object" ? Object.values(got).find(Array.isArray) || [] : [];
    screens = slotsFor(list);
    dirty = true;
  }

  const screenId = (s) => (s ? s.id ?? s.source_id ?? s.handle ?? s.name : null);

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

  const NO_FAKE_STREAM = "Phoenix gives plugins no way to announce a stream without really sharing a screen";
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
    const startShare = (source) => {
      const id = screenId(source);
      return attempt("share", [
        ...(id != null ? [["start_stream", { source_id: id }], ["start_stream", { source: id }]] : []),
        ["start_stream", {}],
      ]);
    };
    const stopShare = () => attempt("stop-share", [
      ...(real.streamKey ? [["stop_stream", { stream_key: real.streamKey }]] : []),
      ["stop_stream", {}],
    ]);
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
        if (real.sharing && real.screen === slot) return stopShare();
        if (real.sharing) await stopShare();
        const done = await startShare(target);
        if (done.ok) real.screen = slot;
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
      fakeStream: fake.stream, fakeGame: fake.game, fakeCutmic: fake.cutmic,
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
    while (running) {
      await phoenix.sleep(Math.max(100, Number(settings.push) || 250));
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
