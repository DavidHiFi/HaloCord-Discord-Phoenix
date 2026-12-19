'use strict';
// The whole Stream Deck plugin under a stand-in Stream Deck, with a stand-in
// HaloCord calling its bridge. Saves every key picture it draws to
// test/out/ so they can be looked at.

const test = require('node:test');
const assert = require('node:assert');
const http = require('node:http');
const net = require('node:net');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { FakeHost } = require('./fake-host.js');
const { ACTIONS } = require('../com.davidhifi.halocord.sdPlugin/code/actions.js');
const { DEFAULTS } = require('../com.davidhifi.halocord.sdPlugin/code/config.js');

const PLUGIN = path.join(__dirname, '..', 'com.davidhifi.halocord.sdPlugin');
const OUT = path.join(__dirname, 'out');
const PREFIX = 'com.davidhifi.halocord.';
const HEADER = { 'X-HaloCord-Deck': '1' };

function freePort() {
  return new Promise((resolve) => {
    const server = net.createServer();
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

function call(port, method, pathname, body) {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port, method, path: pathname, headers: HEADER, agent: false }, (res) => {
      let text = '';
      res.setEncoding('utf8');
      res.on('data', (part) => { text += part; });
      res.on('end', () => resolve({ status: res.statusCode, body: text ? JSON.parse(text) : null }));
    });
    req.on('error', reject);
    if (body !== undefined) req.write(JSON.stringify(body));
    req.end();
  });
}

const svgOf = (message) => Buffer.from(message.payload.image.split(',')[1], 'base64').toString('utf8');
const lastImage = (host, context, from = 0) => host.for(context, from).filter((m) => m.event === 'setImage').pop();
const lastState = (host, context, from = 0) => host.for(context, from).filter((m) => m.event === 'setState').pop();
const settle = (ms = 150) => new Promise((resolve) => setTimeout(resolve, ms));

function save(name, message) {
  fs.mkdirSync(OUT, { recursive: true });
  fs.writeFileSync(path.join(OUT, `${name}.svg`), svgOf(message), 'utf8');
}

const STATE = {
  inCall: true, ready: true, mute: false, deafen: false, camera: false, canFilm: true, sharing: false, canShare: true,
  pttMode: false, talking: false, muteHeld: false,
  fakeEnabled: true, fakeMute: false, fakeDeafen: false, fakeCamera: true, fakeStream: false, fakeGame: false, fakeCutmic: false,
  screens: [1, 2, 3, 4].map((slot) => ({ slot, present: slot !== 4, active: false })),
  support: { 'fake-stream': 'Phoenix gives plugins no way to announce a stream without really sharing a screen' },
};

test('the plugin draws, presses and recovers like Stream Deck expects', async (t) => {
  const appData = fs.mkdtempSync(path.join(os.tmpdir(), 'hcdeck-host-'));
  const port = await freePort();
  const host = new FakeHost();
  t.after(async () => {
    await host.stop();
    fs.rmSync(appData, { recursive: true, force: true });
  });

  const registered = await host.start(PLUGIN, { APPDATA: appData });
  assert.strictEqual(registered.uuid, 'TESTPLUGINUUID');
  await host.waitFor((m) => m.event === 'getGlobalSettings');

  // First run: Stream Deck has no settings yet, so the plugin saves its defaults.
  host.send({ event: 'didReceiveGlobalSettings', payload: { settings: { port } } });
  const saved = await host.waitFor((m) => m.event === 'setGlobalSettings');
  assert.strictEqual(saved.payload.port, port);
  assert.strictEqual(saved.payload.header, DEFAULTS.header);
  await host.waitFor((m) => m.event === 'logMessage' && m.payload.message.includes(`listening on 127.0.0.1:${port}`));

  // Every key appears; HaloCord is away, so every key says OFFLINE.
  for (const action of ACTIONS) {
    host.send({ event: 'willAppear', action: PREFIX + action.id, context: `ctx-${action.id}`, payload: { settings: {} } });
  }
  await settle();
  for (const action of ACTIONS) {
    const image = lastImage(host, `ctx-${action.id}`);
    assert.ok(image, `${action.id} drew nothing`);
    assert.match(svgOf(image), /OFFLINE/, action.id);
    save(`offline-${action.id}`, image);
  }

  // A press while away fails at once and shows Stream Deck's alert.
  let mark = host.messages.length;
  host.send({ event: 'keyDown', action: `${PREFIX}mute`, context: 'ctx-mute', payload: {} });
  await host.waitFor((m) => m.event === 'showAlert' && m.context === 'ctx-mute');

  // HaloCord turns up with its state.
  mark = host.messages.length;
  assert.strictEqual((await call(port, 'POST', '/sunbird/state', STATE)).status, 200);
  await settle();
  const mute = lastImage(host, 'ctx-mute', mark);
  assert.doesNotMatch(svgOf(mute), /OFFLINE/);
  assert.match(svgOf(mute), />MIC</);
  save('rest-mute', mute);
  const stream = lastImage(host, 'ctx-fakestream', mark);
  assert.match(svgOf(stream), /N\/A/);
  save('na-fakestream', stream);
  // The owner's own picture comes back on a picture key, set to "on".
  const camera = lastImage(host, 'ctx-fakecamera', mark);
  assert.strictEqual(camera.payload.image, undefined);
  assert.strictEqual(lastState(host, 'ctx-fakecamera').payload.state, 1);
  assert.strictEqual(lastState(host, 'ctx-fakegame').payload.state, 0);
  // Screen 4 has no screen behind it.
  assert.match(svgOf(lastImage(host, 'ctx-screen4', mark)), /NONE/);
  for (const action of ACTIONS) {
    const image = lastImage(host, `ctx-${action.id}`);
    if (image && image.payload.image) save(`online-${action.id}`, image);
  }

  // Pressing Mute: the job reaches HaloCord, HaloCord answers, the key turns red.
  mark = host.messages.length;
  const next = call(port, 'GET', '/sunbird/next?wait=3000');
  await settle(50);
  host.send({ event: 'keyDown', action: `${PREFIX}mute`, context: 'ctx-mute', payload: {} });
  const job = await next;
  assert.strictEqual(job.body.action, 'mute');
  await call(port, 'POST', '/sunbird/result', { id: job.body.id, ok: true, via: 'toggle_self_mute', state: { ...STATE, mute: true } });
  await host.waitFor((m) => m.event === 'setState' && m.context === 'ctx-mute' && m.payload.state === 1);
  await settle();
  const muted = lastImage(host, 'ctx-mute', mark);
  assert.match(svgOf(muted), /MUTED/);
  save('pressed-mute', muted);
  host.send({ event: 'keyUp', action: `${PREFIX}mute`, context: 'ctx-mute', payload: {} });
  await settle();
  // Stream Deck flips the state on release; the plugin puts it back to 1.
  assert.strictEqual(lastState(host, 'ctx-mute').payload.state, 1);

  // Push to talk: down while held, up on release.
  const down = call(port, 'GET', '/sunbird/next?wait=3000');
  await settle(50);
  host.send({ event: 'keyDown', action: `${PREFIX}talk`, context: 'ctx-talk', payload: {} });
  const talkDown = await down;
  assert.strictEqual(talkDown.body.action, 'talk-down');
  await call(port, 'POST', '/sunbird/result', { id: talkDown.body.id, ok: true, state: { ...STATE, mute: true, talking: true } });
  const up = call(port, 'GET', '/sunbird/next?wait=3000');
  await settle(50);
  host.send({ event: 'keyUp', action: `${PREFIX}talk`, context: 'ctx-talk', payload: {} });
  const talkUp = await up;
  assert.strictEqual(talkUp.body.action, 'talk-up');
  await call(port, 'POST', '/sunbird/result', { id: talkUp.body.id, ok: true, state: { ...STATE, mute: true } });

  // Turning "Use my own pictures" off draws the fake key itself.
  mark = host.messages.length;
  host.send({ event: 'didReceiveSettings', action: `${PREFIX}fakecamera`, context: 'ctx-fakecamera', payload: { settings: { ownPictures: false } } });
  await settle();
  const drawn = lastImage(host, 'ctx-fakecamera', mark);
  assert.match(svgOf(drawn), /FAKE CAM/);
  save('drawn-fakecamera-on', drawn);

  // The settings page gets the status, the key's reason and every setting.
  mark = host.messages.length;
  host.send({ event: 'propertyInspectorDidAppear', action: `${PREFIX}fakestream`, context: 'ctx-fakestream' });
  const status = await host.waitFor((m) => m.event === 'sendToPropertyInspector' && host.messages.indexOf(m) >= mark);
  assert.strictEqual(status.payload.connected, true);
  assert.strictEqual(status.payload.listening, port);
  assert.match(status.payload.key.why, /no way to announce a stream/);
  assert.strictEqual(status.payload.describe.length, Object.keys(DEFAULTS).length);

  // A bad setting from the page falls back to its default.
  mark = host.messages.length;
  host.send({ event: 'sendToPlugin', action: `${PREFIX}fakestream`, context: 'ctx-fakestream', payload: { type: 'save', settings: { offlineLabel: 'AWAY', jobTimeout: 'soon' } } });
  const resaved = await host.waitFor((m) => m.event === 'setGlobalSettings' && host.messages.indexOf(m) >= mark);
  assert.strictEqual(resaved.payload.offlineLabel, 'AWAY');
  assert.strictEqual(resaved.payload.jobTimeout, DEFAULTS.jobTimeout);

  // The plugin writes its own log in its data folder.
  const logText = fs.readFileSync(path.join(appData, 'HaloCord-Deck', 'deck.log'), 'utf8');
  assert.match(logText, /HaloCord connected/);
  assert.match(logText, /started 1\.0\.0/);
});
