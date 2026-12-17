"use strict";
const assert = require("node:assert");
const path = require("node:path");
const t = require("node:test");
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
  await rec.actions.find((a) => a.label === "Reveal Spoilers in Chat").onPress({ channelId: "9", message: hidden });
  assert.deepStrictEqual(asked, [["00000000000000000009:", "00000000000000000009;"]]);
  assert.deepStrictEqual(rec.updates.map((m) => m.id), ["1"]);
  assert.deepStrictEqual(rec.toasts, ["Revealed spoilers in 1 message"]);
});

t("the automatic switch covers new and older messages, and is off at first", () => {
  const rec = load(FILE);
  const page = () => [structuredClone(hidden), structuredClone(plain)];
  assert.strictEqual(respond(rec, "GET", "/channels/9/messages", page())[0].content, hidden.content);
  assert.strictEqual(fire(rec, "messageCreate", structuredClone(hidden)).content, hidden.content);
  rec.values.revealNew = true;
  const after = respond(rec, "GET", "/channels/9/messages", page());
  assert.strictEqual(after[0].content, "it was the butler");
  assert.strictEqual(after[1].content, "hello");
  assert.strictEqual(fire(rec, "messageCreate", structuredClone(hidden)).content, "it was the butler");
});
