"use strict";
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const t = require("node:test");

const FILE = path.join(__dirname, "../../plugins/hc-deck/hc-deck.js");

// Fake Voice as the wasm plugin behaves: it takes the deck's keys off the
// outgoing voice state, applies them, forces what its switches show, and
// stamps your own incoming voice state with its switches.
function fakeVoice(fake) {
  return {
    fake,
    send(d) {
      const out = Object.assign({}, d);
      if ("hc_deck_fake_deafen" in out) {
        fake.deaf = out.hc_deck_fake_deafen;
        if (fake.autoMute) fake.mute = out.hc_deck_fake_deafen;
        delete out.hc_deck_fake_deafen;
      }
      if ("hc_deck_fake_mute" in out) { fake.mute = out.hc_deck_fake_mute; delete out.hc_deck_fake_mute; }
      if (fake.mute || (fake.deaf && fake.autoMute)) out.self_mute = true;
      if (fake.deaf) out.self_deaf = true;
      return out;
    },
    stamp: () => ({ mute: fake.mute, deafen: fake.deaf }),
  };
}

// Runs hc-deck in a call, against a fake Discord. Each voice command sends a
// voice state frame through the deck's hook, then through `fv` when it runs,
// onto `wire` (what Discord sees), and echoes it back as your own voice state.
function run(jobs, opts = {}) {
  const stored = JSON.parse(JSON.stringify(opts.stored || {}));
  const real = { mute: false, deaf: false };
  const wire = [];
  const results = [];
  const queue = [...jobs];
  const sent = {};
  let listener = null;
  let unload;
  let asks = 0;
  let done;
  const finished = new Promise((r) => { done = r; });
  const fv = opts.fakeVoice || null;

  const echo = (frame) => {
    const d = Object.assign({ user_id: "42" }, frame);
    if (fv && d.user_id === "42") d.hc_fake_voice = fv.stamp();
    if (listener) listener(d);
  };
  const send = () => {
    const frame = { guild_id: "7", channel_id: "8", self_mute: real.mute, self_deaf: real.deaf, self_video: false };
    const fromDeck = sent[4] ? sent[4](frame) : frame;
    const out = fv ? fv.send(fromDeck) : fromDeck;
    wire.push(out);
    echo(out);
    return fromDeck;
  };
  const h = { send, echo, wire, stored, real };

  globalThis.phoenix = {
    log: { info: () => {}, warn: () => {} },
    onUnload: (fn) => { unload = fn; },
    settings: {
      define(schema) {
        const values = {};
        for (const [k, v] of Object.entries(schema)) if ("default" in v) values[k] = v.default;
        Object.assign(values, opts.settings || {});
        return new Proxy({}, { get: (_, k) => values[k] });
      },
    },
    storage: { get: (k) => stored[k], set: (k, v) => { stored[k] = JSON.parse(JSON.stringify(v)); } },
    gateway: { voiceStateUpdate: "VOICE_STATE_UPDATE", onSend: (op, fn) => { sent[op] = fn; } },
    on: (sig, fn) => { if (sig === "VOICE_STATE_UPDATE") listener = fn; },
    sleep: async () => { await new Promise((r) => setImmediate(r)); },
    discord: {
      me: async () => ({ id: "42" }),
      async command(name, args) {
        if (name === "hello") return { commands: ["toggle_self_mute", "set_self_mute_deaf", "voice_state"] };
        if (name === "voice_state") return { guild_id: "7", channel_id: "8", self_mute: real.mute, self_deaf: real.deaf };
        if (name === "voice_screens" || name === "voice_input_mode") return null;
        if (name === "set_self_mute_deaf") { real.mute = !!args.self_mute; real.deaf = !!args.self_deaf; send(); }
        if (name === "toggle_self_mute") { real.mute = !real.mute; send(); }
        return {};
      },
    },
    async fetch(url, init) {
      if (url.includes("/sunbird/result")) {
        results.push(typeof init.body === "string" ? JSON.parse(init.body) : init.body);
        if (!queue.length) { unload(); done(); }
        return { status: 200, text: async () => "" };
      }
      if (url.includes("/sunbird/next")) {
        await new Promise((r) => setImmediate(r));
        asks += 1;
        if (asks === 15 && opts.before) opts.before(h);
        if (asks < 20 || !queue.length) return { status: 204 };
        const job = queue.shift();
        return { status: 200, json: () => ({ id: job, action: job }) };
      }
      return { status: 204 };
    },
  };
  new Function(fs.readFileSync(FILE, "utf8"))();
  return finished.then(() => ({ results, wire, stored, real }));
}

const deckKeys = (frame) => Object.keys(frame).filter((k) => k.startsWith("hc_deck"));

t("a deck key switches Fake Voice's own fake mute, and Discord never sees the deck's key", async () => {
  const fv = fakeVoice({ mute: false, deaf: false, autoMute: true });
  const { results, wire, real } = await run(["fake-mute"], { fakeVoice: fv, stored: { fakeLinked: true } });
  assert.ok(results[0].ok);
  assert.strictEqual(fv.fake.mute, true);
  assert.strictEqual(wire.at(-1).self_mute, true);
  assert.deepStrictEqual(wire.flatMap(deckKeys), []);
  assert.strictEqual(real.mute, false, "the real mic stays open");
  assert.strictEqual(results[0].state.fakeMute, true);
  assert.strictEqual(results[0].state.fakeLinked, true);
});

t("fake deafen from the deck mutes too, through Fake Voice's auto-mute", async () => {
  const fv = fakeVoice({ mute: false, deaf: false, autoMute: true });
  const { results, wire } = await run(["fake-deafen"], { fakeVoice: fv, stored: { fakeLinked: true } });
  assert.ok(results[0].ok);
  assert.deepStrictEqual(fv.fake, { mute: true, deaf: true, autoMute: true });
  assert.strictEqual(wire.at(-1).self_mute, true);
  assert.strictEqual(wire.at(-1).self_deaf, true);
  assert.strictEqual(results[0].state.fakeMute, true, "the echo brings the mute Fake Voice added");
  assert.strictEqual(results[0].state.fakeDeafen, true);
});

t("a switch flipped in the Fake Voice panel shows on the deck keys", async () => {
  const fv = fakeVoice({ mute: false, deaf: false, autoMute: true });
  const { results } = await run(["refresh"], {
    fakeVoice: fv,
    before(h) { fv.fake.mute = true; fv.fake.deaf = true; h.echo({ self_mute: true, self_deaf: true }); },
  });
  assert.strictEqual(results[0].state.fakeLinked, true);
  assert.strictEqual(results[0].state.fakeMute, true);
  assert.strictEqual(results[0].state.fakeDeafen, true);
});

t("pressing a deck key twice turns Fake Voice's switch back off", async () => {
  const fv = fakeVoice({ mute: false, deaf: false, autoMute: true });
  const { results, wire } = await run(["fake-mute", "fake-mute"], { fakeVoice: fv, stored: { fakeLinked: true } });
  assert.deepStrictEqual(results.map((r) => r.state.fakeMute), [true, false]);
  assert.strictEqual(fv.fake.mute, false);
  assert.strictEqual(wire.at(-1).self_mute, false);
});

t("while linked, the deck leaves mute and deafen to Fake Voice", async () => {
  // The deck still remembers both on; Fake Voice has them off, and it decides.
  const fv = fakeVoice({ mute: false, deaf: false, autoMute: true });
  let fromDeck;
  const { results, wire } = await run(["refresh"], {
    fakeVoice: fv,
    stored: { fakeLinked: true, fake: { enabled: true, mute: true, deafen: true } },
    before(h) { fromDeck = h.send(); },
  });
  assert.strictEqual(fromDeck.self_mute, false);
  assert.strictEqual(fromDeck.self_deaf, false);
  assert.strictEqual(wire.at(-1).self_mute, false);
  assert.strictEqual(results[0].state.fakeMute, false, "the stamp corrects the deck's memory");
  assert.strictEqual(results[0].state.fakeDeafen, false);
});

t("without Fake Voice the deck keys keep their own switches", async () => {
  const { results, wire } = await run(["fake-mute"]);
  assert.ok(results[0].ok);
  assert.strictEqual(wire.at(-1).self_mute, true);
  assert.deepStrictEqual(wire.flatMap(deckKeys), []);
  assert.strictEqual(results[0].state.fakeLinked, false);
});

t("your own voice state without the stamp unlinks, and the deck takes over at once", async () => {
  const { results, wire, stored } = await run(["refresh"], {
    stored: { fakeLinked: true, fake: { enabled: true, mute: true, deafen: false } },
    before(h) { h.echo({ self_mute: false, self_deaf: false }); },
  });
  assert.strictEqual(results[0].state.fakeLinked, false);
  assert.strictEqual(stored.fakeLinked, false);
  assert.strictEqual(wire.at(-1).self_mute, true, "the deck resends its own fake mute");
  assert.deepStrictEqual(wire.flatMap(deckKeys), []);
});

t("someone else's voice state never unlinks", async () => {
  const fv = fakeVoice({ mute: true, deaf: false, autoMute: true });
  const { results } = await run(["refresh"], {
    fakeVoice: fv,
    stored: { fakeLinked: true },
    before(h) { h.echo({ user_id: "99", self_mute: false }); },
  });
  assert.strictEqual(results[0].state.fakeLinked, true);
});

t("the switch-over keeps others seeing muted and deafened the whole way", async () => {
  // Before: the deck had fake mute and deafen on by itself. Fake Voice starts with the same two on.
  const fv = fakeVoice({ mute: true, deaf: true, autoMute: true });
  const seen = [];
  const { results } = await run(["refresh"], {
    fakeVoice: fv,
    stored: { fake: { enabled: true, mute: true, deafen: true } },
    before(h) { h.send(); seen.push(h.wire.at(-1)); h.send(); seen.push(h.wire.at(-1)); },
  });
  for (const frame of seen) {
    assert.strictEqual(frame.self_mute, true);
    assert.strictEqual(frame.self_deaf, true);
  }
  assert.deepStrictEqual(results[0].state.fakeLinked, true);
  assert.strictEqual(results[0].state.fakeMute, true);
  assert.strictEqual(results[0].state.fakeDeafen, true);
});
