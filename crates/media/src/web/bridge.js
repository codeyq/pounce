// What the page of a panel has of Pounce: pounce.call(tool, args), a promise of the answer of the command. Pounce checks every call against the
// panel's manifest and the person's scopes; the page has nothing else of the Mac. The window of Pounce shows the page's picture and gives it the
// pointer and the keys (__pounce.click, __pounce.type, __pounce.scroll).
(() => {
  if (window.__pounce) return;
  for (const k of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel', 'RTCSessionDescription', 'RTCIceCandidate']) {
    try { Object.defineProperty(window, k, { value: undefined, configurable: false, writable: false }); } catch (e) {}
  }
  const h = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.pounce;
  const call = (tool, args) => {
    if (!h) return Promise.reject(new Error('no bridge to Pounce here'));
    return h.postMessage({ tool: String(tool), args: args && typeof args === 'object' ? args : {} });
  };
  try { Object.defineProperty(window, 'pounce', { value: Object.freeze({ call }), configurable: false, writable: false }); } catch (e) {}
  const P = (window.__pounce = { errors: [] });
  window.addEventListener('error', (e) => P.errors.push(String(e.message || e.type) + (e.filename ? ' (' + e.filename + ':' + e.lineno + ')' : '') + (e.target && e.target.src ? ' ' + e.target.src : '')), true);
  window.addEventListener('unhandledrejection', (e) => P.errors.push(String(e.reason)));
  const at = (x, y) => document.elementFromPoint(x, y) || document.body;
  const mouse = (el, type, x, y) => el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, view: window }));
  P.click = (x, y) => {
    const el = at(x, y);
    el.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, clientX: x, clientY: y }));
    mouse(el, 'mousedown', x, y);
    if (typeof el.focus === 'function') el.focus();
    el.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, clientX: x, clientY: y }));
    mouse(el, 'mouseup', x, y);
    if (typeof el.click === 'function') el.click(); else mouse(el, 'click', x, y);
    return el.tagName.toLowerCase() + (el.id ? '#' + el.id : '');
  };
  P.type = (text) => {
    const el = document.activeElement;
    if (!el) return false;
    if (text === '\n') {
      el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      if (el.form && typeof el.form.requestSubmit === 'function') el.form.requestSubmit();
      return true;
    }
    if (text === '\b') {
      if ('value' in el) { el.value = el.value.slice(0, -1); el.dispatchEvent(new Event('input', { bubbles: true })); }
      return true;
    }
    if ('value' in el) { el.value += text; el.dispatchEvent(new Event('input', { bubbles: true })); return true; }
    return false;
  };
  P.scroll = (dx, dy) => { window.scrollBy(dx, dy); return [window.scrollX, window.scrollY]; };
})();
