import { useEffect, useRef, useState } from "react";
import type { Key } from "./i18n";

const VERTEX = `attribute vec3 at; attribute vec3 normal; uniform mat3 turn; uniform vec2 shape; uniform float near; varying float light;
void main() { vec3 p = turn * at; vec3 n = turn * normal;
  light = 0.32 + 0.6 * max(0.0, dot(n, normalize(vec3(-0.4, 0.55, 0.75)))) + 0.12 * max(0.0, n.x);
  gl_Position = vec4(p.xy * shape * near, -p.z * 0.4, 1.0); }`;
const FRAGMENT = `precision mediump float; varying float light; uniform vec3 colour; void main() { gl_FragColor = vec4(colour * light, 1.0); }`;

/** The triangles of a binary STL, centred and to fit in a ball of radius 1. */
function read(stl: ArrayBuffer) {
  const d = new DataView(stl);
  const n = d.getUint32(80, true);
  const all = new Float32Array(n * 18);
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < n; i++)
    for (let v = 0; v < 3; v++)
      for (let k = 0; k < 3; k++) {
        const x = d.getFloat32(84 + i * 50 + 12 + v * 12 + k * 4, true);
        all[i * 18 + v * 6 + k] = x;
        all[i * 18 + v * 6 + 3 + k] = d.getFloat32(84 + i * 50 + k * 4, true);
        min[k] = Math.min(min[k], x);
        max[k] = Math.max(max[k], x);
      }
  const size = Math.hypot(...max.map((m, k) => m - min[k])) / 2 || 1;
  for (let i = 0; i < all.length; i += 6) for (let k = 0; k < 3; k++) all[i + k] = (all[i + k] - (min[k] + max[k]) / 2) / size;
  return all;
}

/** Shows a piece. It turns by dragging or with the arrow keys, and comes closer with the wheel. */
export function Viewer({ stl, label, t }: { stl: ArrayBuffer; label: string; t: (k: Key) => string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const c = canvas.current!;
    const unavailable = () => setFailed(true);
    setFailed(false);
    if (stl.byteLength <= 84 || 84 + new DataView(stl).getUint32(80, true) * 50 !== stl.byteLength) return unavailable();
    const gl = c.getContext("webgl", { antialias: true, alpha: true });
    if (!gl) return unavailable();
    const program = gl.createProgram();
    if (!program) return unavailable();
    for (const [kind, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
      const s = gl.createShader(kind)!;
      gl.shaderSource(s, source);
      gl.compileShader(s);
      gl.attachShader(program, s);
      gl.deleteShader(s);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      gl.deleteProgram(program);
      return unavailable();
    }
    gl.useProgram(program);
    const data = read(stl);
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
    for (const [name, from] of [["at", 0], ["normal", 12]] as const) {
      const a = gl.getAttribLocation(program, name);
      gl.enableVertexAttribArray(a);
      gl.vertexAttribPointer(a, 3, gl.FLOAT, false, 24, from);
    }
    gl.enable(gl.DEPTH_TEST);
    const at = (name: string) => gl.getUniformLocation(program, name);
    let [yaw, pitch, near, asked] = [0.5, 0.35, 0.95, 0];
    const draw = () => {
      asked = 0;
      const [w, h] = [c.clientWidth * devicePixelRatio, c.clientHeight * devicePixelRatio];
      if (c.width !== w || c.height !== h) (c.width = w), (c.height = h);
      gl.viewport(0, 0, c.width, c.height);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      const [cy, sy, cp, sp] = [Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch)];
      // The piece has x to the right, y to the back and z up. Turned by yaw, and seen from above by pitch.
      gl.uniformMatrix3fv(at("turn"), false, [cy, sy * sp, -sy * cp, -sy, cy * sp, -cy * cp, 0, cp, sp]); // by columns
      const low = Math.min(c.width, c.height);
      gl.uniform2f(at("shape"), low / c.width, low / c.height);
      gl.uniform1f(at("near"), near);
      gl.uniform3f(at("colour"), 0.86, 0.65, 0.25); // straw, the first colour of hot steel
      gl.drawArrays(gl.TRIANGLES, 0, data.length / 6);
    };
    const soon = () => (asked ||= requestAnimationFrame(draw));
    const turn = (dx: number, dy: number) => {
      yaw += dx;
      pitch = Math.max(-1.5, Math.min(1.5, pitch + dy));
      soon();
    };
    const drag = (e: PointerEvent) => e.buttons && turn(e.movementX * 0.01, e.movementY * 0.01);
    const hold = (e: PointerEvent) => c.setPointerCapture(e.pointerId);
    const wheel = (e: WheelEvent) => (e.preventDefault(), (near = Math.max(0.5, Math.min(6, near * Math.exp(-e.deltaY * 0.001)))), soon());
    const key = (e: KeyboardEvent) => {
      const step = { ArrowLeft: [-0.15, 0], ArrowRight: [0.15, 0], ArrowUp: [0, -0.15], ArrowDown: [0, 0.15] }[e.key];
      if (step) (e.preventDefault(), turn(step[0], step[1]));
    };
    c.addEventListener("pointermove", drag);
    c.addEventListener("pointerdown", hold);
    c.addEventListener("wheel", wheel, { passive: false });
    c.addEventListener("keydown", key);
    c.addEventListener("webglcontextlost", unavailable);
    const size = new ResizeObserver(soon);
    size.observe(c);
    return () => {
      c.removeEventListener("pointermove", drag);
      c.removeEventListener("pointerdown", hold);
      c.removeEventListener("wheel", wheel);
      c.removeEventListener("keydown", key);
      c.removeEventListener("webglcontextlost", unavailable);
      size.disconnect();
      cancelAnimationFrame(asked);
      gl.deleteBuffer(buffer);
      gl.deleteProgram(program);
    };
  }, [stl]);
  return <>{failed && <p role="status">{t("viewerUnavailable")}</p>}
    <canvas hidden={failed} className="viewer" ref={canvas} tabIndex={0} role="img" aria-label={label} /></>;
}
