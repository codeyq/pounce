"use strict";
// What a review page knows, without the browser: times, comments, what is kept and given back.
var Review = (function () {
  function pad(n, w) { var s = String(n); while (s.length < w) s = "0" + s; return s; }
  // frame of the cut -> timecode of the timeline
  function timecode(frame, t) {
    var fps = Math.round(t.rate[0] / t.rate[1]), n = frame + t.start, sep = ":";
    if (t.drop && (fps === 30 || fps === 60)) {
      var d = fps === 60 ? 4 : 2, ten = fps * 600 - d * 9, min = fps * 60 - d;
      var k = Math.floor(n / ten), m = n % ten;
      n += d * 9 * k + (m > d ? d * Math.floor((m - d) / min) : 0);
      sep = ";";
    }
    var h = Math.floor(n / (fps * 3600)) % 24;
    return pad(h, 2) + ":" + pad(Math.floor(n / (fps * 60)) % 60, 2) + ":" + pad(Math.floor(n / fps) % 60, 2) + sep + pad(n % fps, fps > 99 ? 3 : 2);
  }
  // the middle of a frame: no rounding of a player shows its neighbour
  function timeOf(frame, t) { return (frame + 0.5) * t.rate[1] / t.rate[0]; }
  function frameAt(seconds, t) { return Math.max(0, Math.floor(seconds * t.rate[0] / t.rate[1] + 1e-6)); }
  function open(sheet, kept, now) {
    var state = { sheet: sheet, count: 0 }, own = {};
    if (kept) {
      try {
        var k = JSON.parse(kept);
        state.count = k.count || 0;
        own = k.own || {};
        (k.comments || []).forEach(function (c) {
          var i = sheet.comments.findIndex(function (x) { return x.id === c.id; });
          if (i >= 0) sheet.comments[i] = c; else if (own[c.id]) sheet.comments.push(c);
        });
      } catch (e) { /* nothing that can be read: the page begins anew */ }
    }
    function sort() { sheet.comments.sort(function (a, b) { return a.frame - b.frame || a.at - b.at || (a.id < b.id ? -1 : 1); }); }
    function find(id) { return sheet.comments.find(function (c) { return c.id === id; }); }
    function stamp() { return typeof now === "number" ? now + state.count : Math.floor(Date.now() / 1000); }
    function uid(p) {
      state.count++;
      var r = typeof crypto !== "undefined" && crypto.getRandomValues ? Array.from(crypto.getRandomValues(new Uint8Array(6)), function (x) { return pad(x.toString(16), 2); }).join("") : Math.random().toString(16).slice(2, 14);
      return p + r + state.count;
    }
    state.add = function (frame, text, author, shapes) {
      var id = uid("w"), last = Math.max(0, sheet.timeline.frames - 1);
      own[id] = true;
      sheet.comments.push({ id: id, frame: Math.min(Math.max(0, frame), last), timecode: timecode(frame, sheet.timeline), author: author, at: stamp(), text: text, resolved: false, shapes: shapes || [], replies: [] });
      sort();
      return id;
    };
    state.reply = function (id, text, author) { var c = find(id); if (c) c.replies.push({ uid: uid("r"), author: author, at: stamp(), text: text }); };
    state.resolve = function (id, on, author) { var c = find(id); if (c) { c.resolved = on; c.resolved_by = on ? author : ""; } };
    // one's own comments can be changed and taken back
    state.mine = function (id) { return !!own[id]; };
    state.edit = function (id, text) { var c = find(id); if (c && own[id]) c.text = text; };
    state.remove = function (id) {
      if (!own[id]) return;
      delete own[id];
      sheet.comments = sheet.comments.filter(function (c) { return c.id !== id; });
    };
    state.keep = function () { return JSON.stringify({ count: state.count, own: own, comments: sheet.comments }); };
    state.file = function () { return JSON.stringify(sheet, null, 1); };
    sort();
    return state;
  }
  function bytes(b64) { var s = atob(b64), a = new Uint8Array(s.length); for (var i = 0; i < s.length; i++) a[i] = s.charCodeAt(i); return a; }
  // what a password opens; the promise fails with any other one
  function unseal(x, password) {
    var C = crypto.subtle, iv = bytes(x.iv), data = bytes(x.data), whole = new Uint8Array(iv.length + data.length);
    whole.set(iv); whole.set(data, iv.length);
    return C.importKey("raw", new TextEncoder().encode(password.normalize("NFC")), "PBKDF2", false, ["deriveBits"])
      .then(function (p) { return C.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt: bytes(x.salt), iterations: x.rounds }, p, 512); })
      .then(function (k) {
        return C.importKey("raw", k.slice(32), { name: "HMAC", hash: "SHA-256" }, false, ["verify"])
          .then(function (s) { return C.verify("HMAC", s, bytes(x.mark), whole); })
          .then(function (ok) { if (!ok) throw new Error("password"); return C.importKey("raw", k.slice(0, 32), "AES-CBC", false, ["decrypt"]); });
      })
      .then(function (a) { return C.decrypt({ name: "AES-CBC", iv: iv }, a, data); })
      .then(function (t) { return new TextDecoder().decode(t); });
  }
  return { timecode: timecode, timeOf: timeOf, frameAt: frameAt, open: open, unseal: unseal };
})();
