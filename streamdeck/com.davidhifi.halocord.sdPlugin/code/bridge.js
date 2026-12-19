'use strict';
// The bridge between the keys and HaloCord, on 127.0.0.1 only.
//
// A HaloCord plugin can make web requests but cannot listen on a port, so this
// side serves and HaloCord's hc-deck plugin asks: it holds one long request on
// /sunbird/next, runs whatever key press comes back, and posts the result and
// its voice state. The old HaloCord paths (/state, /press/<key> and
// /fakevoice/...) answer the same way they used to, for anything else on this
// computer that still calls them.
//
// Every request must come from this computer, name 127.0.0.1 or localhost as
// its host, carry the bridge header, and carry no Origin: a web page can never
// send all of that, so no site can press a key.

const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const { EventEmitter } = require('node:events');
const { splitHeader } = require('./config.js');

const ACTIONS = new Set([
  'mute', 'deafen', 'camera', 'share', 'voice-mode', 'talk-down', 'talk-up',
  'mute-hold-down', 'mute-hold-up', 'leave', 'screen-1', 'screen-2', 'screen-3', 'screen-4',
  'fake-enabled', 'fake-mute', 'fake-deafen', 'fake-camera', 'fake-stream', 'fake-game', 'fake-cutmic',
  'refresh',
]);
const FAKE_KINDS = ['enabled', 'mute', 'deafen', 'camera', 'stream', 'game', 'cutmic'];
const FAKE_FIELD = (kind) => `fake${kind[0].toUpperCase()}${kind.slice(1)}`;
const LOOPBACK = new Set(['127.0.0.1', '::ffff:127.0.0.1', '::1']);
const HOST = /^(127\.0\.0\.1|localhost)(:\d{1,5})?$/i;
const MAX_BODY = 1 << 20;

class Bridge extends EventEmitter {
  /**
   * @param {{config: () => object, dataDir?: string, now?: () => number}} options
   */
  constructor(options) {
    super();
    this.config = options.config;
    this.dataDir = options.dataDir || null;
    this.now = options.now || Date.now;
    this.server = null;
    this.port = 0;
    this.queue = [];
    this.waiters = new Set();
    this.pending = new Map();
    this.nextId = 1;
    this.latest = null;
    this.lastContact = 0;
    this.wasConnected = false;
    this.stats = { requests: 0, refused: 0, presses: 0, failed: 0 };
  }

  // ---- lifecycle ----------------------------------------------------------

  listen(port) {
    return new Promise((resolve, reject) => {
      const server = http.createServer((req, res) => this.handle(req, res));
      server.keepAliveTimeout = 20000;
      server.headersTimeout = 20000;
      server.requestTimeout = 30000;
      server.once('error', reject);
      server.listen(port, '127.0.0.1', () => {
        server.off('error', reject);
        server.on('error', (error) => this.emit('log', `bridge error: ${error.message}`));
        this.server = server;
        this.port = server.address().port;
        resolve(this.port);
      });
    });
  }

  async close() {
    for (const res of this.waiters) this.reply(res, 204);
    this.waiters.clear();
    for (const job of this.queue) this.finish(job, { ok: false, error: 'the Stream Deck plugin is stopping' });
    this.queue = [];
    for (const job of this.pending.values()) this.finish(job, { ok: false, error: 'the Stream Deck plugin is stopping' });
    this.pending.clear();
    if (!this.server) return;
    const server = this.server;
    this.server = null;
    await new Promise((resolve) => {
      server.close(() => resolve());
      if (server.closeAllConnections) server.closeAllConnections();
    });
  }

  // ---- what the keys use ---------------------------------------------------

  /** True while HaloCord is holding a request or spoke to us recently. */
  connected() {
    return this.waiters.size > 0 || this.now() - this.lastContact < this.config().staleAfter;
  }

  /** HaloCord's last voice state, or null while it is away. */
  view() {
    return this.connected() && this.latest ? this.latest : null;
  }

  /** Hands one key press to HaloCord and waits for its answer. */
  press(action) {
    if (!ACTIONS.has(action)) return Promise.resolve({ ok: false, error: `unknown key ${action}` });
    this.stats.presses += 1;
    if (!this.connected()) {
      this.stats.failed += 1;
      return Promise.resolve({ ok: false, offline: true, error: 'HaloCord is not running, or its hc-deck plugin is off' });
    }
    const config = this.config();
    if (this.queue.length >= config.queueLimit) {
      this.stats.failed += 1;
      return Promise.resolve({ ok: false, error: 'too many presses are waiting for HaloCord' });
    }
    return new Promise((resolve) => {
      const job = { id: this.nextId++, action, resolve, timer: null, done: false };
      job.timer = setTimeout(() => {
        this.queue = this.queue.filter((each) => each !== job);
        this.pending.delete(job.id);
        this.stats.failed += 1;
        this.finish(job, { ok: false, error: 'HaloCord did not answer in time' });
      }, config.jobTimeout);
      this.queue.push(job);
      this.handOut();
    });
  }

  finish(job, result) {
    if (job.done) return;
    job.done = true;
    clearTimeout(job.timer);
    job.resolve(result);
  }

  handOut() {
    while (this.queue.length && this.waiters.size) {
      const res = this.waiters.values().next().value;
      this.waiters.delete(res);
      if (res.writableEnded || res.destroyed) continue;
      const job = this.queue.shift();
      this.pending.set(job.id, job);
      this.reply(res, 200, { id: job.id, action: job.action });
    }
  }

  touch() {
    this.lastContact = this.now();
    if (!this.wasConnected) {
      this.wasConnected = true;
      this.emit('log', 'HaloCord connected');
      this.emit('change');
    }
  }

  /** Called on a timer: notices HaloCord going away. */
  tick() {
    const now = this.connected();
    if (this.wasConnected && !now) {
      this.wasConnected = false;
      this.emit('log', 'HaloCord went away');
      this.emit('change');
    }
  }

  setState(state) {
    if (!state || typeof state !== 'object' || Array.isArray(state)) return;
    const before = JSON.stringify(this.latest);
    this.latest = { ...state, ok: true, sunbird: true };
    if (JSON.stringify(this.latest) !== before) this.emit('change');
  }

  // ---- HTTP ---------------------------------------------------------------

  reply(res, status, body) {
    if (res.writableEnded || res.destroyed) return;
    const text = body === undefined ? '' : JSON.stringify(body);
    res.writeHead(status, {
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
      'Content-Length': Buffer.byteLength(text),
    });
    res.end(text);
  }

  /** Why a request is refused, or '' when it may go on. */
  refuse(req) {
    if (!LOOPBACK.has(req.socket.remoteAddress)) return 'not from this computer';
    if (req.headers.origin !== undefined) return 'web pages may not use the bridge';
    if (req.headers['sec-fetch-site'] !== undefined || req.headers['sec-fetch-mode'] !== undefined) return 'web pages may not use the bridge';
    if (!HOST.test(String(req.headers.host || ''))) return 'wrong host';
    const [name, value] = splitHeader(this.config().header);
    if (req.headers[name] !== value) return 'missing bridge header';
    return '';
  }

  body(req) {
    return new Promise((resolve, reject) => {
      let size = 0;
      const parts = [];
      req.on('data', (part) => {
        size += part.length;
        if (size > MAX_BODY) {
          reject(new Error('body too large'));
          req.destroy();
          return;
        }
        parts.push(part);
      });
      req.on('end', () => resolve(Buffer.concat(parts).toString('utf8')));
      req.on('error', reject);
    });
  }

  async handle(req, res) {
    this.stats.requests += 1;
    const why = this.refuse(req);
    if (why) {
      this.stats.refused += 1;
      this.reply(res, 403, { ok: false, error: why });
      return;
    }
    let url;
    try {
      url = new URL(req.url, 'http://127.0.0.1');
    } catch {
      this.reply(res, 400, { ok: false, error: 'bad address' });
      return;
    }
    const parts = url.pathname.split('/').filter(Boolean);
    try {
      if (parts[0] === 'sunbird') await this.sunbird(req, res, parts[1], url);
      else if (req.method !== 'GET') this.reply(res, 405, { ok: false, error: 'GET only' });
      else if (parts[0] === 'state' && parts.length === 1) this.reply(res, 200, this.stateBody());
      else if (parts[0] === 'press' && parts.length === 2) this.reply(res, 200, await this.pressBody(parts[1]));
      else if (parts[0] === 'fakevoice') this.reply(res, 200, await this.fakevoice(parts.slice(1)));
      else this.reply(res, 404, { ok: false, error: 'no such path' });
    } catch (error) {
      this.reply(res, 400, { ok: false, error: String(error && error.message ? error.message : error) });
    }
  }

  stateBody() {
    const state = this.view();
    return state || { ok: false, error: 'HaloCord is not running, or its hc-deck plugin is off' };
  }

  async pressBody(action) {
    const result = await this.press(action);
    return { ...result, state: this.view() || undefined };
  }

  fakeState() {
    const state = this.view();
    if (!state) return null;
    const out = {};
    for (const kind of FAKE_KINDS) out[kind] = !!state[FAKE_FIELD(kind)];
    return out;
  }

  async fakevoice(parts) {
    const [verb, kind, value] = parts;
    if (verb === 'ping') return { ok: this.connected() };
    if (verb === 'state') return this.fakeState() || { ok: false, error: 'HaloCord is not running, or its hc-deck plugin is off' };
    if (!FAKE_KINDS.includes(kind)) return { ok: false, error: 'unknown fake switch' };
    if (verb === 'toggle') {
      const result = await this.press(`fake-${kind}`);
      return { ...result, state: this.fakeState() };
    }
    if (verb === 'set' && (value === '0' || value === '1')) {
      const now = this.fakeState();
      if (now && now[kind] === (value === '1')) return { ok: true, state: now };
      const result = await this.press(`fake-${kind}`);
      return { ...result, state: this.fakeState() };
    }
    return { ok: false, error: 'unknown fake voice request' };
  }

  async sunbird(req, res, verb, url) {
    this.touch();
    if (verb === 'next' && req.method === 'GET') {
      const wait = Math.max(0, Math.min(14000, Number(url.searchParams.get('wait')) || 0));
      if (this.queue.length) {
        const job = this.queue.shift();
        this.pending.set(job.id, job);
        this.reply(res, 200, { id: job.id, action: job.action });
        return;
      }
      if (!wait) {
        this.reply(res, 204);
        return;
      }
      this.waiters.add(res);
      const timer = setTimeout(() => {
        this.waiters.delete(res);
        this.touch();
        this.reply(res, 204);
      }, wait);
      res.on('close', () => {
        clearTimeout(timer);
        this.waiters.delete(res);
        this.touch();
      });
      return;
    }
    if (req.method !== 'POST') {
      this.reply(res, 405, { ok: false, error: 'POST only' });
      return;
    }
    const text = await this.body(req);
    if (verb === 'hello') {
      this.saveHello(text);
      this.reply(res, 200, { ok: true });
      return;
    }
    let data;
    try {
      data = JSON.parse(text);
    } catch {
      this.reply(res, 400, { ok: false, error: 'not JSON' });
      return;
    }
    if (verb === 'state') {
      this.setState(data);
      this.reply(res, 200, { ok: true });
      return;
    }
    if (verb === 'result') {
      if (data && data.state) this.setState(data.state);
      const job = this.pending.get(Number(data && data.id));
      if (job) {
        this.pending.delete(job.id);
        const ok = !!data.ok;
        if (!ok) this.stats.failed += 1;
        this.finish(job, { ok, error: ok ? '' : String(data.error || 'HaloCord could not do that'), via: String(data.via || '') });
      }
      this.reply(res, 200, { ok: true });
      return;
    }
    this.reply(res, 404, { ok: false, error: 'no such path' });
  }

  /** Keeps HaloCord's list of client commands, to check the key routes against. */
  saveHello(text) {
    this.hello = text.length;
    if (!this.dataDir) return;
    // Anything shaped like a sign-in token never reaches the disk.
    const safe = text
      .replace(/[\w-]{20,}\.[\w-]{4,}\.[\w-]{20,}/g, '[removed]')
      .replace(/mfa\.[\w-]{20,}/g, '[removed]');
    try {
      fs.mkdirSync(this.dataDir, { recursive: true });
      fs.writeFileSync(path.join(this.dataDir, 'sunbird-commands.json'), safe, 'utf8');
    } catch (error) {
      this.emit('log', `could not save HaloCord's command list: ${error.message}`);
    }
  }
}

module.exports = { Bridge, ACTIONS, FAKE_KINDS };
