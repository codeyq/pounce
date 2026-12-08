"use strict";
// The picture in a headset, by the browser that the headset has (WebXR): everything around, the half in front, or a screen; each eye its own half of the picture where
// both eyes are in it. `how` (watch.js): what the picture is.
const xr = (() => {
  // Points x, y, z (metres: to the right, up, -z ahead) and u, v (of the picture, from its upper left corner), and triangles of them.
  function mesh(around, shape) {
    const at = [], of = [];
    if (!around) {
      // a screen of three metres, three metres ahead
      const w = 1.5, h = w / shape;
      at.push(-w, h, -3, 0, 0, w, h, -3, 1, 0, -w, -h, -3, 0, 1, w, -h, -3, 1, 1);
      of.push(0, 2, 1, 1, 2, 3);
      return { at, of };
    }
    const nx = 96, ny = 48, wide = around === "half" ? Math.PI : 2 * Math.PI;
    for (let j = 0; j <= ny; j++) for (let i = 0; i <= nx; i++) {
      const u = i / nx, v = j / ny, yaw = (u - 0.5) * wide, pitch = (0.5 - v) * Math.PI;
      at.push(10 * Math.sin(yaw) * Math.cos(pitch), 10 * Math.sin(pitch), -10 * Math.cos(yaw) * Math.cos(pitch), u, v);
      if (i < nx && j < ny) { const a = j * (nx + 1) + i, b = a + nx + 1; of.push(a, b, a + 1, a + 1, b, b + 1); }
    }
    return { at, of };
  }
  // The part of the picture that an eye sees: scale and offset of u, v.
  const part = (eyes, eye) => eyes === "beside" ? [0.5, 1, eye === "right" ? 0.5 : 0, 0] : eyes === "above" ? [1, 0.5, 0, eye === "right" ? 0.5 : 0] : [1, 1, 0, 0];
  // From the room to an eye. What is all around is far away: it turns with the head, and does not come nearer when one steps ahead.
  const seenFrom = (m, around) => { const v = Array.from(m); if (around) v[12] = v[13] = v[14] = 0; return v; };

  let gl = null, session = null, space = null, net = null, shown = -1, places = null;
  const VERTEX = "attribute vec3 p; attribute vec2 t; uniform mat4 eye, lens; uniform vec4 part; varying vec2 at; void main() { at = t * part.xy + part.zw; gl_Position = lens * eye * vec4(p, 1.0); }";
  const PIXEL = "precision highp float; varying vec2 at; uniform sampler2D picture; void main() { gl_FragColor = vec4(texture2D(picture, at).rgb, 1.0); }";
  function ready() {
    const p = gl.createProgram();
    for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, PIXEL]]) {
      const s = gl.createShader(kind);
      gl.shaderSource(s, text); gl.compileShader(s); gl.attachShader(p, s);
    }
    gl.linkProgram(p); gl.useProgram(p);
    places = { p: gl.getAttribLocation(p, "p"), t: gl.getAttribLocation(p, "t"), eye: gl.getUniformLocation(p, "eye"), lens: gl.getUniformLocation(p, "lens"), part: gl.getUniformLocation(p, "part") };
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
    gl.enableVertexAttribArray(places.p); gl.enableVertexAttribArray(places.t);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
    for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR);
    net = null; shown = -1;
  }
  function laid() {
    const is = how.around + " " + how.shape;
    if (net && net.is === is) return;
    const m = mesh(how.around, how.shape);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(m.at), gl.STATIC_DRAW);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array(m.of), gl.STATIC_DRAW);
    gl.vertexAttribPointer(places.p, 3, gl.FLOAT, false, 20, 0);
    gl.vertexAttribPointer(places.t, 2, gl.FLOAT, false, 20, 12);
    net = { is, n: m.of.length };
  }
  function frame(_, f) {
    if (!session) return;
    session.requestAnimationFrame(frame);
    draw();
    const pose = f.getViewerPose(space), layer = session.renderState.baseLayer;
    gl.bindFramebuffer(gl.FRAMEBUFFER, layer.framebuffer);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    if (!pose || !seen.pictures) return;
    laid();
    if (shown !== seen.pictures) { gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, $("picture")); shown = seen.pictures; }
    for (const v of pose.views) {
      const r = layer.getViewport(v);
      gl.viewport(r.x, r.y, r.width, r.height);
      gl.uniformMatrix4fv(places.lens, false, v.projectionMatrix);
      gl.uniformMatrix4fv(places.eye, false, seenFrom(v.transform.inverse.matrix, how.around));
      gl.uniform4fv(places.part, part(how.eyes, v.eye));
      gl.drawElements(gl.TRIANGLES, net.n, gl.UNSIGNED_SHORT, 0);
    }
  }
  async function enter() {
    if (session) return session.end();
    try {
      const s = await navigator.xr.requestSession("immersive-vr");
      gl = document.createElement("canvas").getContext("webgl", { xrCompatible: true, alpha: false });
      await gl.makeXRCompatible();
      ready();
      await s.updateRenderState({ baseLayer: new XRWebGLLayer(s, gl) });
      space = await s.requestReferenceSpace("local");
      s.onend = () => { session = null; };
      session = s;
      s.requestAnimationFrame(frame);
    } catch (e) { seen.errors += e; }
  }
  // (only where there is a headset)
  const offer = async () => { if (navigator.xr && await navigator.xr.isSessionSupported("immersive-vr")) { $("headset").textContent = say(8); $("headset").hidden = false; $("headset").onclick = enter; } };
  return { mesh, part, seenFrom, enter, offer };
})();
