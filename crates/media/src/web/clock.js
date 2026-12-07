// Time of a graphic of Pounce: a frame is made of the graphic's fields, its actions and its time, and of nothing else. What the page reads of the clock is
// the time of its frame, not of the Mac (Date, Intl, Temporal, performance, events, the timeline of animations); timers and frames of animation go when
// Pounce steps (`__pounce.advance`), never by themselves; chance (Math.random, crypto.getRandomValues, crypto.randomUUID) gives the same numbers at
// every frame. Every frame is drawn in a page that has drawn nothing before (helper.swift `renew`): what modules and the page keep begins anew, and
// what a page could leave to the next one (storage, its name, its place in the history) is taken away here. The time zone is UTC and the language en-US on every Mac (helper.swift,
// `graphic`). (OGraf v1, "Non-real-time rendering": goToTime.)
(() => {
  if (window.__pounce) return;
  const P = (window.__pounce = { t: 0, seq: 0, timers: [], frames: [], errors: [], roots: new WeakMap() });
  window.addEventListener('error', (e) => P.errors.push(String(e.message || e.type) + (e.filename ? ' (' + e.filename + ':' + e.lineno + ')' : '') + (e.target && e.target.src ? ' ' + e.target.src : '')), true);
  window.addEventListener('unhandledrejection', (e) => P.errors.push(String(e.reason)));
  const set = (o, k, value) => { try { Object.defineProperty(o, k, { value, configurable: false, writable: false }); } catch (e) {} };
  const says = (o, k, get) => { try { Object.defineProperty(o, k, { get, configurable: false }); } catch (e) {} };
  // what the page before this one left
  if (window === window.top) {
    for (const s of ['localStorage', 'sessionStorage']) { try { window[s].clear(); } catch (e) {} }
    try { window.name = ''; } catch (e) {}
    try { history.replaceState(null, ''); } catch (e) {}
  }
  for (const k of ['indexedDB', 'caches', 'cookieStore']) set(window, k, undefined);
  const channel = () => new Promise((r) => { const c = new MessageChannel(); c.port1.onmessage = () => r(); c.port2.postMessage(0); });
  P.yield = channel;
  const later = window.setTimeout.bind(window);
  // a short real wait, for what comes from outside of the page's clock
  const pause = (r) => later(r, 5);
  let seed = 0x2545f491;
  P.reset = () => { P.t = 0; seed = 0x2545f491; };
  // (one stream of chance for all of them: whatever a graphic takes it from, in whatever order, it is what it was at that frame)
  const next = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let x = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x;
    return (x ^ (x >>> 14)) >>> 0;
  };
  Math.random = () => next() / 4294967296;
  const fill = (a) => {
    if (!ArrayBuffer.isView(a) || a instanceof Float32Array || a instanceof Float64Array || a instanceof DataView) throw new TypeError('getRandomValues takes an array of integers');
    if (a.byteLength > 65536) throw new DOMException('at most 65536 bytes at once', 'QuotaExceededError');
    const b = new Uint8Array(a.buffer, a.byteOffset, a.byteLength);
    for (let i = 0; i < b.length; i += 4) {
      const v = next();
      for (let k = 0; k < 4 && i + k < b.length; k++) b[i + k] = (v >>> (8 * k)) & 255;
    }
    return a;
  };
  const uuid = () => {
    const b = fill(new Uint8Array(16));
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    const h = [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
    return h.slice(0, 8) + '-' + h.slice(8, 12) + '-' + h.slice(12, 16) + '-' + h.slice(16, 20) + '-' + h.slice(20);
  };
  for (const o of [window.Crypto && Crypto.prototype, window.crypto].filter(Boolean)) {
    set(o, 'getRandomValues', fill);
    set(o, 'randomUUID', uuid);
  }
  // ---------------------------------------------------------------- the clock
  const epoch = Date.UTC(2026, 0, 1);
  const now = () => epoch + P.t;
  // (Date as everybody knows it: also called as a function, and as the class of others. Whatever leads to it, `new Date().constructor` too, is this one)
  const Real = Date;
  const real = Real.now.bind(Real);
  const Clock = new Proxy(Real, {
    construct: (d, a, as) => Reflect.construct(d, a.length ? a : [now()], as === Clock ? d : as),
    apply: () => new Real(now()).toString(),
  });
  set(Real, 'now', now);
  set(Real.prototype, 'constructor', Clock);
  window.Date = Clock;
  // (a format of a date that is not given is of now)
  const F = Intl.DateTimeFormat.prototype;
  const format = Object.getOwnPropertyDescriptor(F, 'format').get, parts = F.formatToParts;
  says(F, 'format', function () { const f = format.call(this); return (d) => f(d === undefined ? now() : d); });
  set(F, 'formatToParts', function (d) { return parts.call(this, d === undefined ? now() : d); });
  if (window.Temporal && Temporal.Now) {
    const at = (z) => Temporal.Instant.fromEpochMilliseconds(now()).toZonedDateTimeISO(z === undefined ? 'UTC' : z);
    const N = Temporal.Now;
    set(N, 'instant', () => Temporal.Instant.fromEpochMilliseconds(now()));
    set(N, 'timeZoneId', () => 'UTC');
    set(N, 'zonedDateTimeISO', at);
    set(N, 'plainDateTimeISO', (z) => at(z).toPlainDateTime());
    set(N, 'plainDateISO', (z) => at(z).toPlainDate());
    set(N, 'plainTimeISO', (z) => at(z).toPlainTime());
  }
  const Q = Performance.prototype, mark = Q.mark, measure = Q.measure, entries = Q.getEntries;
  set(Q, 'now', () => P.t);
  says(Q, 'timeOrigin', () => epoch);
  says(Q, 'timing', () => new Proxy({}, { get: (_, k) => (k === 'toJSON' ? () => ({}) : typeof k === 'string' ? epoch : undefined) }));
  if (mark) set(Q, 'mark', function (n, o) { return mark.call(this, n, Object.assign({ startTime: P.t }, o)); });
  if (measure) set(Q, 'measure', function (n, a, b) { return measure.call(this, n, a && typeof a === 'object' ? ('end' in a || 'duration' in a ? a : Object.assign({ end: P.t }, a)) : { start: a === undefined ? 0 : a, end: b === undefined ? P.t : b }); });
  // (what else is in its list is how fast this Mac loaded the page)
  const told = function (type, name) { return entries.call(this).filter((e) => ['mark', 'measure'].includes(e.entryType) && (!type || e.entryType === type) && (!name || e.name === name)); };
  set(Q, 'getEntries', told);
  set(Q, 'getEntriesByType', function (t) { return told.call(this, t); });
  set(Q, 'getEntriesByName', function (n, t) { return told.call(this, t, n); });
  says(Event.prototype, 'timeStamp', () => P.t);
  says(Document.prototype, 'lastModified', () => '01/01/2026 00:00:00');
  const line = window.AnimationTimeline && Object.getOwnPropertyDescriptor(AnimationTimeline.prototype, 'currentTime');
  if (line) {
    says(AnimationTimeline.prototype, 'currentTime', function () { return this instanceof DocumentTimeline ? P.t : line.get.call(this); });
    const began = Object.getOwnPropertyDescriptor(Animation.prototype, 'startTime');
    const base = () => line.get.call(document.timeline) || 0;
    try { Object.defineProperty(Animation.prototype, 'startTime', { configurable: false, get() { const v = began.get.call(this); return typeof v === 'number' ? v - base() + P.t : v; }, set(v) { began.set.call(this, typeof v === 'number' ? v + base() - P.t : v); } }); } catch (e) {}
  }
  // the display of the Mac: the page's own size
  for (const [k, of] of [['width', 'innerWidth'], ['availWidth', 'innerWidth'], ['height', 'innerHeight'], ['availHeight', 'innerHeight']]) says(Screen.prototype, k, () => window[of]);
  for (const [k, of] of [['outerWidth', 'innerWidth'], ['outerHeight', 'innerHeight']]) says(window, k, () => window[of]);
  says(Navigator.prototype, 'hardwareConcurrency', () => 4);
  // (where a graphic draws, also where it lets nobody look: `graphic.js` waits for the pictures in it)
  const attach = Element.prototype.attachShadow;
  Element.prototype.attachShadow = function (o) { const r = attach.call(this, o); P.roots.set(this, r); return r; };
  // ---------------------------------------------------------------- what waits
  window.requestAnimationFrame = (cb) => { P.frames.push([++P.seq, cb]); return P.seq; };
  window.cancelAnimationFrame = (id) => { P.frames = P.frames.filter((f) => f[0] !== id); };
  const timer = (cb, ms, a, every) => {
    const id = ++P.seq;
    const d = Math.max(every ? 1 : 0, +ms || 0);
    P.timers.push({ id, at: P.t + d, cb, a, every: every ? d : 0 });
    return id;
  };
  window.setTimeout = (cb, ms, ...a) => timer(cb, ms, a, false);
  window.setInterval = (cb, ms, ...a) => timer(cb, ms, a, true);
  window.clearTimeout = window.clearInterval = (id) => { P.timers = P.timers.filter((x) => x.id !== id); };
  if (window.requestIdleCallback) {
    window.requestIdleCallback = (cb) => timer(() => cb({ didTimeout: false, timeRemaining: () => 10 }), 0, [], false);
    window.cancelIdleCallback = window.clearTimeout;
  }
  if (window.scheduler) set(window, 'scheduler', { postTask: (cb, o) => new Promise((r, n) => timer(() => { try { r(cb()); } catch (e) { n(e); } }, (o && o.delay) || 0, [], false)), yield: () => new Promise((r) => timer(r, 0, [], false)) });
  if (window.AbortSignal && AbortSignal.timeout) AbortSignal.timeout = (ms) => { const c = new AbortController(); timer(() => c.abort(new DOMException('The operation timed out.', 'TimeoutError')), ms, [], false); return c.signal; };
  const fire = (x) => {
    if (typeof x.cb === 'function') {
      try { x.cb(...x.a); } catch (e) { P.error = String(e); }
    }
  };
  // Runs what is due until `to` (timers in their order, then the frames of animation once), and sets the clock there.
  P.advance = async (to) => {
    for (let n = 0; n < 100000; n++) {
      await P.yield();
      P.timers.sort((a, b) => a.at - b.at || a.id - b.id);
      const x = P.timers[0];
      if (!x || x.at > to) break;
      P.t = Math.max(P.t, x.at);
      if (x.every) x.at += x.every; else P.timers.shift();
      fire(x);
    }
    P.t = to;
    const f = P.frames;
    P.frames = [];
    for (const [, cb] of f) { try { cb(to); } catch (e) { P.error = String(e); } }
    await P.yield();
  };
  // A promise of the graphic, while what it waits for runs: timers are let go as they come, the clock goes with them.
  P.settle = async (p, most = 30000) => {
    let done = false, value, error;
    Promise.resolve(p).then((v) => { done = true; value = v; }, (e) => { done = true; error = e; });
    const until = P.t + most;
    // (what it waits for outside of its clock, a picture or a font, has ten seconds of the Mac's)
    const began = real();
    for (let n = 0; !done; n++) {
      await P.yield();
      if (done) break;
      P.timers.sort((a, b) => a.at - b.at || a.id - b.id);
      const x = P.timers[0];
      if (!x || x.at > until || n > 100000) {
        if (real() - began > 10000) break;
        await new Promise((r) => pause(r));
        continue;
      }
      P.t = Math.max(P.t, x.at);
      if (x.every) x.at += x.every; else P.timers.shift();
      fire(x);
    }
    if (!done) throw new Error('it does not end');
    if (error) throw error;
    return value;
  };
  for (const k of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel', 'RTCSessionDescription', 'RTCIceCandidate']) set(window, k, undefined);
})();
