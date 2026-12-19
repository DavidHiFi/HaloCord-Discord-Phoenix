'use strict';
// The bridge on its own: who may call it, and a key press going to a
// stand-in HaloCord and back.

const test = require('node:test');
const assert = require('node:assert');
const http = require('node:http');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { Bridge } = require('../com.davidhifi.halocord.sdPlugin/code/bridge.js');
const { DEFAULTS } = require('../com.davidhifi.halocord.sdPlugin/code/config.js');

const HEADER = { 'X-HaloCord-Deck': '1' };

function call(port, method, pathname, headers = {}, body) {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port, method, path: pathname, headers, agent: false }, (res) => {
      let text = '';
      res.setEncoding('utf8');
      res.on('data', (part) => { text += part; });
      res.on('end', () => resolve({ status: res.statusCode, body: text ? JSON.parse(text) : null }));
    });
    req.on('error', reject);
    if (body !== undefined) req.write(typeof body === 'string' ? body : JSON.stringify(body));
    req.end();
  });
}

async function withBridge(overrides, run) {
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'hcdeck-'));
  const config = { ...DEFAULTS, ...overrides };
  const bridge = new Bridge({ config: () => config, dataDir });
  const port = await bridge.listen(0);
  try {
    await run(bridge, port, dataDir);
  } finally {
    await bridge.close();
    fs.rmSync(dataDir, { recursive: true, force: true });
  }
}

test('refuses a request without the bridge header', () => withBridge({}, async (_bridge, port) => {
  const answer = await call(port, 'GET', '/state');
  assert.strictEqual(answer.status, 403);
  assert.strictEqual(answer.body.error, 'missing bridge header');
}));

test('refuses anything a web page could send', () => withBridge({}, async (_bridge, port) => {
  for (const extra of [{ Origin: 'https://example.com' }, { Origin: 'null' }, { 'Sec-Fetch-Site': 'cross-site' }, { 'Sec-Fetch-Mode': 'no-cors' }]) {
    const answer = await call(port, 'GET', '/press/mute', { ...HEADER, ...extra });
    assert.strictEqual(answer.status, 403, JSON.stringify(extra));
  }
  const rebound = await call(port, 'GET', '/state', { ...HEADER, Host: 'evil.example:47830' });
  assert.strictEqual(rebound.status, 403);
  assert.strictEqual(rebound.body.error, 'wrong host');
  const wrongValue = await call(port, 'GET', '/state', { 'X-HaloCord-Deck': '2' });
  assert.strictEqual(wrongValue.status, 403);
}));

test('a custom header from the settings is the one required', () => withBridge({ header: 'X-My-Deck: yes' }, async (_bridge, port) => {
  assert.strictEqual((await call(port, 'GET', '/state', HEADER)).status, 403);
  assert.strictEqual((await call(port, 'GET', '/state', { 'X-My-Deck': 'yes' })).status, 200);
}));

test('a press waits for HaloCord, then returns its answer and state', () => withBridge({}, async (bridge, port) => {
  // HaloCord holds a request open, as hc-deck does.
  const next = call(port, 'GET', '/sunbird/next?wait=5000', HEADER);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.ok(bridge.connected());
  const pressed = call(port, 'GET', '/press/mute', HEADER);
  const job = await next;
  assert.strictEqual(job.status, 200);
  assert.strictEqual(job.body.action, 'mute');
  const state = { inCall: true, mute: true, ready: true };
  await call(port, 'POST', '/sunbird/result', HEADER, { id: job.body.id, ok: true, via: 'toggle_self_mute', state });
  const answer = await pressed;
  assert.strictEqual(answer.body.ok, true);
  assert.strictEqual(answer.body.via, 'toggle_self_mute');
  assert.strictEqual(answer.body.state.mute, true);
  assert.strictEqual((await call(port, 'GET', '/state', HEADER)).body.mute, true);
}));

test('a press nobody picks up times out', () => withBridge({ jobTimeout: 500 }, async (bridge, port) => {
  await call(port, 'POST', '/sunbird/state', HEADER, { inCall: false });
  const started = Date.now();
  const result = await bridge.press('deafen');
  assert.strictEqual(result.ok, false);
  assert.match(result.error, /did not answer in time/);
  assert.ok(Date.now() - started >= 450);
}));

test('with HaloCord away a press fails at once and says so', () => withBridge({}, async (bridge, port) => {
  const result = await bridge.press('mute');
  assert.strictEqual(result.offline, true);
  const state = await call(port, 'GET', '/state', HEADER);
  assert.strictEqual(state.body.ok, false);
  assert.strictEqual(bridge.view(), null);
}));

test('HaloCord counts as gone once it stops asking', async () => {
  let now = 1000;
  const config = { ...DEFAULTS, staleAfter: 3000 };
  const bridge = new Bridge({ config: () => config, now: () => now });
  const port = await bridge.listen(0);
  try {
    const changes = [];
    bridge.on('change', () => changes.push(bridge.connected()));
    await call(port, 'POST', '/sunbird/state', HEADER, { inCall: true });
    assert.ok(bridge.view());
    now += 3500;
    bridge.tick();
    assert.strictEqual(bridge.view(), null);
    assert.deepStrictEqual(changes, [true, true, false]);
  } finally {
    await bridge.close();
  }
});

test('unknown keys and paths are turned away', () => withBridge({}, async (bridge, port) => {
  assert.strictEqual((await bridge.press('format-disk')).ok, false);
  assert.strictEqual((await call(port, 'GET', '/nope', HEADER)).status, 404);
  assert.strictEqual((await call(port, 'POST', '/state', HEADER, {})).status, 405);
  assert.strictEqual((await call(port, 'POST', '/sunbird/state', HEADER, 'not json')).status, 400);
}));

test('the old fake voice paths still answer', () => withBridge({}, async (_bridge, port) => {
  await call(port, 'POST', '/sunbird/state', HEADER, { fakeEnabled: true, fakeMute: true, fakeGame: false });
  const state = await call(port, 'GET', '/fakevoice/state', HEADER);
  assert.deepStrictEqual(state.body, { enabled: true, mute: true, deafen: false, camera: false, stream: false, game: false, cutmic: false });
  // Already on: set answers without asking HaloCord.
  const same = await call(port, 'GET', '/fakevoice/set/mute/1', HEADER);
  assert.strictEqual(same.body.ok, true);
  // A change goes to HaloCord as a toggle.
  const next = call(port, 'GET', '/sunbird/next?wait=3000', HEADER);
  const flip = call(port, 'GET', '/fakevoice/set/game/1', HEADER);
  const job = await next;
  assert.strictEqual(job.body.action, 'fake-game');
  await call(port, 'POST', '/sunbird/result', HEADER, { id: job.body.id, ok: true, state: { fakeEnabled: true, fakeMute: true, fakeGame: true } });
  assert.strictEqual((await flip).body.state.game, true);
  assert.strictEqual((await call(port, 'GET', '/fakevoice/toggle/nope', HEADER)).body.ok, false);
}));

test('the command list is saved without anything shaped like a token', () => withBridge({}, async (_bridge, port, dataDir) => {
  const fakeToken = `${'A'.repeat(24)}.${'B'.repeat(6)}.${'C'.repeat(27)}`;
  await call(port, 'POST', '/sunbird/hello', HEADER, JSON.stringify({ commands: ['toggle_self_mute'], oops: fakeToken }));
  const saved = fs.readFileSync(path.join(dataDir, 'sunbird-commands.json'), 'utf8');
  assert.match(saved, /toggle_self_mute/);
  assert.doesNotMatch(saved, /AAAAAAAAAAAAAAAAAAAAAAAA\./);
}));

test('the queue has a limit', () => withBridge({ queueLimit: 2, jobTimeout: 500 }, async (bridge, port) => {
  await call(port, 'POST', '/sunbird/state', HEADER, {});
  const waiting = [bridge.press('mute'), bridge.press('mute')];
  const third = await bridge.press('mute');
  assert.match(third.error, /too many/);
  await Promise.all(waiting);
}));
