"use strict";
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const t = require("node:test");
const vm = require("node:vm");
const { load, fire, respond } = require("./phoenix-stub.cjs");

const FILE = path.join(__dirname, "../../plugins/hc-reveal-all-spoilers/hc-reveal-all-spoilers.js");
const hidden = { id: "1", channel_id: "9", content: "it was ||the butler||", attachments: [{ filename: "SPOILER_a.png", flags: 8 }] };
const plain = { id: "2", channel_id: "9", content: "hello", attachments: [] };

t("the message row uncovers text and pictures on that message only", () => {
  const rec = load(FILE);
  const row = rec.actions.find((a) => a.label === "Reveal Spoilers");
  assert.strictEqual(row.visible({ message: plain }), false);
  row.onPress({ message: hidden });
  assert.strictEqual(rec.updates[0].content, "it was the butler");
  assert.deepStrictEqual(rec.updates[0].attachments[0], { filename: "a.png", flags: 0, spoiler: false });
});

t("the chat row uncovers every cached message of that chat", async () => {
  const asked = [];
  const rec = load(FILE, { sql: async (q, ...keys) => { asked.push(keys); return [hidden, plain].map((m) => ({ v: JSON.stringify(m) })); } });
  const row = rec.actions.find((a) => a.label === "Reveal Spoilers in Chat");
  assert.strictEqual(row.visible({ message: plain }), true);
  assert.strictEqual(row.visible({ channelId: null, message: null }), false);
  await row.onPress({ channelId: null, message: plain });
  assert.deepStrictEqual(asked, [["00000000000000000009:", "00000000000000000009;"]]);
  assert.deepStrictEqual(rec.updates.map((m) => m.id), ["1"]);
  assert.deepStrictEqual(rec.toasts, ["Revealed spoilers in 1 message"]);
});

t("the automatic switch covers fetched, new and edited messages, and is off at first", () => {
  const rec = load(FILE);
  const page = () => [structuredClone(hidden), structuredClone(plain)];
  assert.strictEqual(respond(rec, "GET", "/channels/9/messages", page())[0].content, hidden.content);
  assert.strictEqual(fire(rec, "messageCreate", structuredClone(hidden)).content, hidden.content);
  const edit = { id: hidden.id, channel_id: hidden.channel_id, content: "||edited||" };
  assert.strictEqual(fire(rec, "messageUpdate", edit), edit);
  rec.values.revealNew = true;
  const after = respond(rec, "GET", "/channels/9/messages", page());
  assert.strictEqual(after[0].content, "it was the butler");
  assert.strictEqual(after[1].content, "hello");
  assert.strictEqual(fire(rec, "messageCreate", structuredClone(hidden)).content, "it was the butler");
  assert.deepStrictEqual(fire(rec, "messageUpdate", edit), { ...edit, content: "edited" });
  const unrelatedEdit = { id: hidden.id, channel_id: hidden.channel_id, pinned: true };
  assert.strictEqual(fire(rec, "messageUpdate", unrelatedEdit), unrelatedEdit);
});

t("double-click is opt-in, targets only its row, respects the attachment setting and can be turned off", () => {
  const updates = [];
  const taps = new Set();
  let schema;
  let values;
  const phoenix = {
    gateway: {},
    settings: { define(spec) {
      schema = spec;
      values = Object.fromEntries(Object.entries(spec).map(([key, entry]) => [key, entry.default]));
      return values;
    } },
    ui: {
      addMessageAction: () => () => {},
      onEvent(name, handler) {
        assert.strictEqual(name, "rowDoubleTap");
        taps.add(handler);
        return () => taps.delete(handler);
      },
    },
    messages: { updateLocal: (message) => { updates.push(message); return true; } },
    discord: { onResponse: () => {} },
  };
  vm.runInNewContext(fs.readFileSync(FILE, "utf8"), { phoenix });
  assert.strictEqual(taps.size, 0);
  values.doubleClick = true;
  values.attachments = false;
  schema.doubleClick.onChange();
  schema.doubleClick.onChange();
  assert.strictEqual(taps.size, 1);
  const [tap] = taps;
  tap({ message: null });
  tap({ message: plain });
  tap({ message: hidden });
  assert.strictEqual(updates.length, 1);
  assert.strictEqual(updates[0].id, hidden.id);
  assert.strictEqual(updates[0].content, "it was the butler");
  assert.strictEqual(updates[0].attachments, hidden.attachments);
  values.doubleClick = false;
  schema.doubleClick.onChange();
  assert.strictEqual(taps.size, 0);
});
