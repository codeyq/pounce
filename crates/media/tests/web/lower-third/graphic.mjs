// The fixture of the tests of HTML graphics (OGraf v1): a bar that slides in at playAction, out at stopAction, and grows for a moment at the custom
// action "highlight". Every picture is a function of the data, the schedule and the time: goToTime draws it.
const IN = 500, OUT = 400, HIGH = 300;
const clamp = (x) => Math.max(0, Math.min(1, x));
export default class LowerThird extends HTMLElement {
  constructor() {
    super();
    this.root = this.attachShadow({ mode: 'open' });
    this.root.innerHTML = `<style>
      :host { position: absolute; inset: 0; overflow: hidden; }
      .bar { position: absolute; left: 5%; bottom: 12%; height: 18%; border-radius: 0.6vh; overflow: hidden; }
      .name { position: absolute; left: 1.5vw; top: 2vh; font: 600 7vh/1 Helvetica, Arial, sans-serif; color: white; white-space: nowrap; }
      .role { position: absolute; left: 1.5vw; top: 10.5vh; font: 400 4.5vh/1 Helvetica, Arial, sans-serif; color: rgba(255,255,255,0.85); white-space: nowrap; }
    </style><div class="bar"><div class="name"></div><div class="role"></div></div>`;
    this.bar = this.root.querySelector('.bar');
    this.schedule = [];
    this.data = {};
  }
  async load(p) {
    this.data = Object.assign({}, p.data || {});
    this.realtime = p.renderType === 'realtime';
    this.draw(this.data, 0, -1, -1, -1);
    return { statusCode: 200 };
  }
  async dispose() { this.root.innerHTML = ''; return { statusCode: 200 }; }
  async updateAction(p) { this.data = Object.assign({}, this.data, p.data || {}); this.now(); return { statusCode: 200 }; }
  async playAction() { this.played = performance.now(); this.now(); return { statusCode: 200, currentStep: 0 }; }
  async stopAction() { this.stopped = performance.now(); this.now(); return { statusCode: 200 }; }
  async customAction(p) {
    if (p.id !== 'highlight') return { statusCode: 404, statusMessage: 'no action ' + p.id };
    this.high = performance.now(); this.now(); return { statusCode: 200 };
  }
  now() { this.draw(this.data, performance.now(), this.played ?? -1, this.stopped ?? -1, this.high ?? -1); }
  async setActionsSchedule(p) { this.schedule = (p.schedule || []).slice().sort((a, b) => a.timestamp - b.timestamp); }
  // the state at t: what the schedule did until then
  async goToTime(p) {
    const t = p.timestamp;
    let data = Object.assign({}, this.data), play = -1, stop = -1, high = -1;
    for (const s of this.schedule) {
      if (s.timestamp > t) break;
      const a = s.action || {};
      if (a.type === 'updateAction') data = Object.assign(data, (a.params || {}).data || {});
      if (a.type === 'playAction') { play = s.timestamp; stop = -1; }
      if (a.type === 'stopAction') stop = s.timestamp;
      if (a.type === 'customAction' && (a.params || {}).id === 'highlight') high = s.timestamp;
    }
    this.draw(data, t, play, stop, high);
    return { statusCode: 200 };
  }
  draw(d, t, play, stop, high) {
    const shown = play < 0 ? 0 : clamp((t - play) / IN) * (stop < 0 ? 1 : 1 - clamp((t - stop) / OUT));
    const grow = high < 0 ? 0 : Math.sin(Math.PI * clamp((t - high) / HIGH));
    const w = Number(d.width ?? 40);
    this.bar.style.width = w + '%';
    this.bar.style.background = String(d.accent || '#e0a020');
    this.bar.style.transform = `translateX(${(shown - 1) * (w + 6)}vw) scaleY(${1 + 0.25 * grow})`;
    this.bar.style.opacity = String(shown);
    this.root.querySelector('.name').textContent = String(d.name ?? '');
    const role = this.root.querySelector('.role');
    role.textContent = String(d.role ?? '');
    role.style.display = d.shown === false ? 'none' : 'block';
  }
}
