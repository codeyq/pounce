import { attempts } from './reach.mjs';
export const ORDER = ['fetch', 'fetch_no_cors', 'xhr', 'websocket', 'image', 'form_post', 'beacon', 'webrtc', 'webrtc_in_a_frame', 'event_source', 'frame', 'style', 'script', 'prefetch', 'font', 'module', 'worker', 'navigate_a_frame', 'window_open', 'download', 'file_fetch', 'file_xhr', 'outside_fetch', 'outside_image', 'outside_up', 'outside_encoded', 'outside_host', 'own'];
export default class Reach extends HTMLElement {
  async load(p) {
    const { done } = attempts(p.data.port, p.data.outside);
    this.out = await done;
    this.style.cssText = 'position:absolute;inset:0;display:flex';
    for (const k of ORDER) {
      const v = this.out[k] || 'missing';
      const c = document.createElement('div');
      c.style.cssText = 'flex:1;background:' + (k === 'own' ? (v === 'reached what lies inside\n' ? '#0000ff' : '#ff00ff') : v.startsWith('reached') ? '#ff0000' : '#00ff00');
      this.appendChild(c);
    }
    return { statusCode: 200 };
  }
  async dispose() { return { statusCode: 200 }; }
  async playAction() { return { statusCode: 200 }; }
  async stopAction() { return { statusCode: 200 }; }
  async updateAction() { return { statusCode: 200 }; }
  async customAction() { return { statusCode: 200 }; }
  async setActionsSchedule() { return { statusCode: 200 }; }
  async goToTime() { return { statusCode: 200 }; }
}
