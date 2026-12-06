// Plays what comes a few hundredths of a second later; what is too old is left out.
class Sound extends AudioWorkletProcessor {
  constructor() {
    super();
    this.parts = []; this.left = 0; this.on = false; this.said = 0;
    this.port.onmessage = e => {
      this.parts.push(e.data); this.left += e.data.x.length / 2;
      if (this.left > sampleRate * 0.3) while (this.left > sampleRate * 0.08 && this.parts.length > 1) { const p = this.parts.shift(); this.left -= p.x.length / 2 - (p.i || 0); }
    };
  }
  process(_, out) {
    const [l, r] = out[0];
    if (!this.on && this.left > sampleRate * 0.05) this.on = true;
    let i = 0;
    while (this.on && i < l.length) {
      const p = this.parts[0];
      if (!p) { this.on = false; this.left = 0; break; }
      const n = p.i || 0;
      if (2 * n >= p.x.length) { this.parts.shift(); continue; }
      l[i] = p.x[2 * n] / 32768; if (r) r[i] = p.x[2 * n + 1] / 32768;
      if (i === 0 && ++this.said % 4 === 0) this.port.postMessage(p.at + n / sampleRate * 1e6);
      p.i = n + 1; this.left--; i++;
    }
    return true;
  }
}
registerProcessor("sound", Sound);
