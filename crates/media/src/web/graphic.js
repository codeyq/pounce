// Pounce's side of an OGraf graphic (OGraf v1, Graphics Specification, "Web Component Interface" and "Non-real-time rendering"): the main module's
// default export is the class of a custom element; every frame is a new page with a new element, loaded with the data of that moment (non-real-time), given
// the schedule of the actions, and sent to the time of the frame. What the graphic does not hold still itself is held at that time.
const P = window.__pounce;
const MAIN = '__MAIN__';
const TAG = 'pounce-ograf-graphic';
P.loading = import(MAIN).then(
  (m) => {
    if (typeof m.default !== 'function') throw new Error('its main module (' + MAIN + ') exports no class by default');
    customElements.define(TAG, class extends m.default {});
  },
  (e) => { throw new Error('its main module (' + MAIN + ') does not load: ' + e); },
);
P.loading.catch(() => {});
const said = (r, what) => {
  if (r && typeof r === 'object' && typeof r.statusCode === 'number' && (r.statusCode < 200 || r.statusCode > 299)) {
    throw new Error(what + ' answered ' + r.statusCode + (r.statusMessage ? ': ' + r.statusMessage : ''));
  }
  return r;
};
// Every element, also of the trees in the shadow of others.
const all = (root, out = []) => {
  for (const e of root.querySelectorAll('*')) {
    out.push(e);
    const r = P.roots.get(e) || e.shadowRoot;
    if (r) all(r, out);
  }
  return out;
};
// Until the pictures and the fonts that are seen are there: the page is new, and none of them was loaded for another frame. (Pictures of styles are asked for
// when the page is laid out, and are there before its picture is taken: helper.swift gives them in the order in which it is asked.)
const ready = async () => {
  document.body.getBoundingClientRect();
  await document.fonts.ready;
  await Promise.all(all(document).filter((e) => e instanceof HTMLImageElement).map((i) => i.decode().catch(() => {})));
};
P.frame = async (q) => {
  await P.loading;
  P.reset();
  const el = document.createElement(TAG);
  document.body.appendChild(el);
  P.error = undefined;
  said(await P.settle(el.load({ data: q.data, renderType: 'non-realtime', renderCharacteristics: { resolution: { width: q.width, height: q.height }, frameRate: q.rate } })), 'load');
  said(await P.settle(el.setActionsSchedule({ schedule: q.schedule })), 'setActionsSchedule');
  await P.advance(q.t);
  said(await P.settle(el.goToTime({ timestamp: q.t })), 'goToTime');
  await P.advance(q.t);
  await ready();
  for (const a of document.getAnimations()) {
    if (a.playState === 'running') a.currentTime = q.t;
    a.pause();
  }
  // (and animations of SVG, which have a clock of their own)
  for (const e of all(document)) {
    if (e instanceof SVGSVGElement && !e.ownerSVGElement) {
      e.pauseAnimations();
      e.setCurrentTime(q.t / 1000);
    }
  }
  return { ok: true, error: P.error || null };
};
