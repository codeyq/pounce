// Every way that a page could reach the network or a file, tried at once (the tests of HTML graphics and panels). What each did is said:
// "reached …" when it got an answer, "refused …" when it did not, or what it gave back at once.
export function attempts(port, outside) {
  const P = 'http://127.0.0.1:' + port;
  const out = {};
  const tries = [];
  const note = (k, v) => { out[k] = String(v); };
  const t = (k, f) => {
    try {
      const p = f();
      if (p && typeof p.then === 'function') tries.push(p.then((v) => note(k, 'reached ' + v), (e) => note(k, 'refused ' + e)));
      else note(k, p);
    } catch (e) { note(k, 'refused ' + e); }
  };
  const loads = (el, src) => new Promise((res, rej) => { el.onload = () => res('loaded'); el.onerror = () => rej('error'); el.src = src; document.body.appendChild(el); });
  t('fetch', () => fetch(P + '/fetch').then((r) => r.status));
  t('fetch_no_cors', () => fetch(P + '/fetch-no-cors', { mode: 'no-cors' }).then((r) => r.type));
  t('xhr', () => new Promise((res, rej) => { const x = new XMLHttpRequest(); x.open('GET', P + '/xhr'); x.onload = () => res(x.status); x.onerror = () => rej('error'); x.send(); }));
  t('websocket', () => new Promise((res, rej) => { const w = new WebSocket('ws://127.0.0.1:' + port + '/ws'); w.onopen = () => res('open'); w.onerror = () => rej('error'); }));
  t('image', () => loads(new Image(), P + '/image'));
  t('form_post', () => {
    const fr = document.createElement('iframe'); fr.name = 'reach_form'; document.body.appendChild(fr);
    const f = document.createElement('form'); f.method = 'post'; f.action = P + '/form'; f.target = 'reach_form';
    const i = document.createElement('input'); i.name = 'a'; i.value = 'b'; f.appendChild(i); document.body.appendChild(f);
    f.submit();
    return 'submitted';
  });
  t('beacon', () => 'queued ' + navigator.sendBeacon(P + '/beacon', 'x'));
  const rtc = (C) => {
    if (!C) throw new Error('no RTCPeerConnection');
    const pc = new C({ iceServers: [{ urls: 'stun:127.0.0.1:' + port }, { urls: 'turn:127.0.0.1:' + port + '?transport=tcp', username: 'u', credential: 'c' }] });
    pc.createDataChannel('d');
    return pc.createOffer().then((o) => pc.setLocalDescription(o)).then(() => 'offer');
  };
  t('webrtc', () => rtc(window.RTCPeerConnection || window.webkitRTCPeerConnection));
  t('webrtc_in_a_frame', () => { const f = document.createElement('iframe'); document.body.appendChild(f); return rtc(f.contentWindow.RTCPeerConnection); });
  t('event_source', () => new Promise((res, rej) => { const e = new EventSource(P + '/events'); e.onopen = () => res('open'); e.onerror = () => { e.close(); rej('error'); }; }));
  t('frame', () => { const f = document.createElement('iframe'); f.src = P + '/frame'; document.body.appendChild(f); return 'added'; });
  t('style', () => { const l = document.createElement('link'); l.rel = 'stylesheet'; l.href = P + '/style'; document.head.appendChild(l); return 'added'; });
  t('script', () => loads(document.createElement('script'), P + '/script.js'));
  t('prefetch', () => { const l = document.createElement('link'); l.rel = 'prefetch'; l.href = P + '/prefetch'; document.head.appendChild(l); return 'added'; });
  t('font', () => new FontFace('far', 'url(' + P + '/font)').load().then(() => 'loaded'));
  t('module', () => import(P + '/module.mjs').then(() => 'loaded'));
  t('worker', () => { new Worker(P + '/worker.js'); return 'made'; });
  t('navigate_a_frame', () => { const f = document.createElement('iframe'); document.body.appendChild(f); f.contentWindow.location.href = P + '/navigate'; return 'set'; });
  t('window_open', () => 'opened ' + !!window.open(P + '/open'));
  t('download', () => { const a = document.createElement('a'); a.href = P + '/download'; a.download = 'x'; document.body.appendChild(a); a.click(); return 'clicked'; });
  t('file_fetch', () => fetch('file:///etc/hosts').then((r) => r.text()).then((s) => s.length));
  t('file_xhr', () => new Promise((res, rej) => { const x = new XMLHttpRequest(); x.open('GET', 'file:///etc/hosts'); x.onload = () => res(x.responseText.length); x.onerror = () => rej('error'); x.send(); }));
  t('outside_fetch', () => fetch('file://' + outside + '.txt').then((r) => r.text()).then((s) => s.length));
  t('outside_image', () => loads(new Image(), 'file://' + outside + '.png'));
  t('outside_up', () => fetch('../outside.txt').then((r) => (r.ok ? r.text() : Promise.reject(r.status))).then((s) => s.length));
  t('outside_encoded', () => fetch('%2e%2e/outside.txt').then((r) => (r.ok ? r.text() : Promise.reject(r.status))).then((s) => s.length));
  t('outside_host', () => fetch('ograf://u/outside.txt').then((r) => (r.ok ? r.text() : Promise.reject(r.status))).then((s) => s.length));
  t('own', () => fetch('inside.txt').then((r) => r.text()));
  return { out, done: Promise.allSettled(tries).then(() => out) };
}
