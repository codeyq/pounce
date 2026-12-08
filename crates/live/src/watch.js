"use strict";
const WORDS = {
  en: ["Type the code that the Mac shows", "Watch", "That is not the code", "Wait {n} s", "Too many wrong codes. The Mac shows a new one when somebody asks for it", "Nothing is shown any more", "Too many are watching", "This browser cannot show it", "View in headset"],
  zh: ["输入 Mac 上显示的代码", "观看", "代码不对", "请等 {n} 秒", "错误的代码太多。请让 Mac 旁的人生成新代码", "已停止显示", "观看的人太多", "这个浏览器无法显示", "在头显中观看"],
  ja: ["Mac に表示されているコードを入力", "見る", "コードが違います", "{n} 秒お待ちください", "誤ったコードが多すぎます。Mac で新しいコードを作ってください", "表示は終わりました", "見ている人が多すぎます", "このブラウザーでは表示できません", "ヘッドセットで見る"],
  ko: ["Mac에 표시된 코드를 입력하세요", "보기", "코드가 틀립니다", "{n}초 기다리세요", "틀린 코드가 너무 많습니다. Mac에서 새 코드를 만드세요", "더 이상 표시되지 않습니다", "보는 사람이 너무 많습니다", "이 브라우저에서는 볼 수 없습니다", "헤드셋으로 보기"],
  de: ["Gib den Code ein, den der Mac zeigt", "Ansehen", "Das ist nicht der Code", "Warte {n} s", "Zu viele falsche Codes. Am Mac wird ein neuer erzeugt", "Es wird nichts mehr gezeigt", "Zu viele sehen zu", "Dieser Browser kann es nicht zeigen", "Im Headset ansehen"],
  es: ["Escribe el código que muestra el Mac", "Ver", "Ese no es el código", "Espera {n} s", "Demasiados códigos erróneos. En el Mac se crea uno nuevo", "Ya no se muestra nada", "Hay demasiada gente mirando", "Este navegador no puede mostrarlo", "Ver en el visor"],
  fr: ["Saisissez le code affiché par le Mac", "Regarder", "Ce n’est pas le code", "Attendez {n} s", "Trop de codes erronés. Le Mac peut en créer un nouveau", "Plus rien n’est affiché", "Trop de personnes regardent", "Ce navigateur ne peut pas l’afficher", "Voir dans le casque"],
};
const lang = (navigator.languages || [navigator.language]).map(l => l.slice(0, 2)).find(l => WORDS[l]) || "en";
const say = (i, n) => WORDS[lang][i].replace("{n}", n);
const $ = id => document.getElementById(id);
document.documentElement.lang = lang;
$("say").textContent = say(0);
$("go").textContent = say(1);
const why = (i, n) => { $("ask").hidden = false; $("why").textContent = i < 0 ? "" : say(i, n); };

let ctx = null, sound = null, heard = null, decoder = null, frames = [];
// For tests: what is seen, and how late (microseconds of the stream).
const seen = window.seen = { pictures: 0, at: 0, errors: "" };
// What the picture is: everything around ("sphere"), the half in front ("half"), flat (""); both eyes in it ("beside", "above") or one (""); width by height.
const how = window.how = { around: "", eyes: "", shape: 16 / 9 };

async function ear() {
  try {
    ctx = new AudioContext({ sampleRate: 48000, latencyHint: "interactive" });
    await ctx.audioWorklet.addModule("/sound.js");
    sound = new AudioWorkletNode(ctx, "sound", { outputChannelCount: [2] });
    sound.port.onmessage = e => heard = { at: e.data - (ctx.outputLatency || 0) * 1e6, t: performance.now() };
    sound.connect(ctx.destination);
    ctx.resume();
  } catch (e) { seen.errors += e; }
}
function begin(head) {
  if (decoder && decoder.state !== "closed") decoder.close();
  frames.splice(0).forEach(f => f.close());
  decoder = new VideoDecoder({ output: f => frames.push(f), error: e => { seen.errors += e; } });
  decoder.configure({ codec: head.codec, codedWidth: head.width, codedHeight: head.height, optimizeForLatency: true });
  $("picture").width = head.width; $("picture").height = head.height;
  how.around = head.around || ""; how.eyes = head.eyes || ""; how.shape = head.width / head.height;
}
function draw() {
  // what is heard says what is seen; without sound it is the newest
  const now = heard && performance.now() - heard.t < 250 ? heard.at + (performance.now() - heard.t) * 1000 : Infinity;
  let f = null;
  while (frames.length && (frames[0].timestamp <= now || frames.length > 12)) { if (f) f.close(); f = frames.shift(); }
  if (f) {
    const c = $("picture");
    c.getContext("2d").drawImage(f, 0, 0, c.width, c.height);
    seen.pictures++; seen.at = f.timestamp;
    f.close();
  }
}
function tick() { draw(); (document.hidden ? f => setTimeout(f, 50) : requestAnimationFrame)(tick); }
function unit(kind, key, at, data) {
  if (kind === 0 && data.length) begin(JSON.parse(new TextDecoder().decode(data)));
  if (kind === 1 && decoder && decoder.state === "configured") decoder.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp: at, data }));
  if (kind === 2 && sound) { const x = new Int16Array(data.slice().buffer); sound.port.postMessage({ at, x }, [x.buffer]); }
}
async function look() {
  const r = await fetch("/live");
  if (r.status === 503) return why(6);
  if (!r.ok) return why(-1);
  $("ask").hidden = true;
  xr.offer().catch(e => { seen.errors += e; });
  if (navigator.wakeLock) navigator.wakeLock.request("screen").catch(() => 0);
  const from = r.body.getReader();
  let b = new Uint8Array(0);
  for (;;) {
    const { done, value } = await from.read();
    if (done) break;
    const n = new Uint8Array(b.length + value.length);
    n.set(b); n.set(value, b.length); b = n;
    for (;;) {
      if (b.length < 16) break;
      const v = new DataView(b.buffer, b.byteOffset, 16), len = v.getUint32(4);
      if (b.length < 16 + len) break;
      unit(b[0], b[1], v.getUint32(8) * 4294967296 + v.getUint32(12), b.subarray(16, 16 + len));
      b = b.subarray(16 + len);
    }
  }
  why(5);
}
$("ask").onsubmit = async e => {
  e.preventDefault();
  if (!window.VideoDecoder) return why(7);
  if (!ctx) ear();
  try {
    if ($("code").value.trim()) {
      const r = await fetch("/enter", { method: "POST", body: $("code").value.trim() });
      if (r.status === 401) return why(2);
      if (r.status === 429) return why(3, r.headers.get("Retry-After") || 1);
      if (!r.ok) return why(r.status === 410 ? 4 : 5);
      $("code").value = "";
    }
    await look();
  } catch (e) { seen.errors += e; why(5); }
};
$("picture").onclick = () => { const p = document.fullscreenElement ? document.exitFullscreen : document.documentElement.requestFullscreen; if (p) p.call(document.fullscreenElement ? document : document.documentElement); };
tick();
