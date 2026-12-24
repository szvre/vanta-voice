// Trims, cleans and levels the starter sounds: node tools/sounds.mjs <folder with the original recordings> <out folder>
// Originals are CC0 or public domain. Freesound ones come from its FSD50K collection (clips/<id>.wav); see app/starter/SOURCES.md.
// Then: cargo run -p vv-engine --example pack <out folder> app/starter
import fs from "node:fs";
const [src, out] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
function read(f) {
  const d = fs.readFileSync(f); let p = 12, ch = 1, sr = 48000, bits = 16, data;
  while (p + 8 <= d.length) { const id = d.toString("latin1", p, p + 4), n = d.readUInt32LE(p + 4); if (id === "fmt ") { ch = d.readUInt16LE(p + 10); sr = d.readUInt32LE(p + 12); bits = d.readUInt16LE(p + 22); } if (id === "data") { data = d.subarray(p + 8, Math.min(d.length, p + 8 + n)); break; } p += 8 + n + (n & 1); }
  const B = bits / 8, N = Math.floor(data.length / B / ch), x = new Float64Array(N);
  for (let i = 0; i < N; i++) for (let k = 0; k < ch; k++) x[i] += (B === 2 ? data.readInt16LE((i * ch + k) * B) / 32768 : data.readIntLE((i * ch + k) * B, 3) / 8388608) / ch;
  return { x, sr };
}
function write(f, x, sr) {
  const n = x.length, b = Buffer.alloc(44 + n * 4); b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(sr, 24); b.writeUInt32LE(sr * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  for (let i = 0; i < n; i++) { const v = Math.round(Math.max(-1, Math.min(1, x[i])) * 32767); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  fs.writeFileSync(f, b);
}
function pass(x, sr, hz, high) {
  for (const q of [0.541, 1.307]) {
    const w = 2 * Math.PI * hz / sr, c = Math.cos(w), a = Math.sin(w) / 2 / q, a0 = 1 + a, m = high ? -1 : 1, b0 = (1 - m * c) / 2 / a0, b1 = (m - c) / a0 * 1, y1c = -2 * c / a0, y2c = (1 - a) / a0;
    const B0 = b0, B1 = high ? -(1 + c) / a0 : (1 - c) / a0, B2 = b0; let x1 = 0, x2 = 0, y1 = 0, y2 = 0;
    for (let i = 0; i < x.length; i++) { const v = x[i], y = B0 * v + B1 * x1 + B2 * x2 - y1c * y1 - y2c * y2; x2 = x1; x1 = v; y2 = y1; y1 = y; x[i] = y; }
  }
}
// name: [file, from, to, fade out, low cut, high cut, extra]
const LIST = {
  "Air Horn": ["68999", 0.30, 3.1, 0.6, 80],
  "Sad Trombone": ["175409", 0.12, 5.1, 0.25, 60],
  Crickets: ["134772", 1.0, 5.6, 0.5, 1800],
  Boing: ["173052", 0.17, 2.9, 0.5, 60],
  Fart: ["242004", 0.05, 1.9, 0.12, 50],
  Correct: ["221515", 0.24, 2.5, 1.1, 300, 0, (x, sr) => { const d = Math.round(sr * 0.17), y = Float64Array.from(x); for (let i = d; i < x.length; i++) y[i] = x[i] * 0.55 + x[i - d]; return y; }],
  "Wrong Buzzer": ["164089", 0.18, 1.32, 0.05, 80],
  Applause: ["51743", 0.0, 3.5, 0.9, 120],
  "Crowd Boo": ["333391", 0.1, 5.6, 0.9, 100],
  "Drum Roll": ["424927", 2.4, 7.2, 0.8, 60, 0, (x, sr) => { const hit = Math.round((5.04 - 2.4) * sr); return x.map((v, i) => v * (i < hit ? 1.6 + 2.6 * (i / hit) ** 1.5 : 1)); }],
  Explosion: ["94185", 0.0, 1.9, 0.3, 30],
  Heartbeat: ["heart", 30.85, 34.7, 0.25, 35, 900, (x) => x.map((v) => Math.tanh(v * 3))],
};
for (const [name, [file, a, b, fade, low, high, extra]] of Object.entries(LIST)) {
  const w = read(`${src}/${file}.wav`), sr = w.sr; let x = w.x.slice(Math.round(a * sr), Math.round(b * sr));
  if (low) pass(x, sr, low, true); if (high) pass(x, sr, high, false); if (extra) x = extra(x, sr);
  const f = Math.round(fade * sr), s = Math.round(0.004 * sr);
  for (let i = 0; i < f; i++) x[x.length - 1 - i] *= Math.sin(Math.PI / 2 * i / f) ** 2; for (let i = 0; i < s; i++) x[i] *= i / s;
  // Level by the loudest 0.4 s, then round off peaks softly.
  const win = Math.round(0.4 * sr); let e = 0, top = 0; for (let i = 0; i < x.length; i++) { e += x[i] ** 2; if (i >= win) e -= x[i - win] ** 2; top = Math.max(top, e); }
  const g = 10 ** (-15 / 20) / Math.sqrt(top / win); let peak = 0;
  x = x.map((v) => { const y = v * g, t = Math.abs(y); return t < 0.7 ? y : Math.sign(y) * (0.7 + 0.25 * Math.tanh((t - 0.7) / 0.25)); }); for (const v of x) peak = Math.max(peak, Math.abs(v));
  write(`${out}/${name}.wav`, x, sr); console.log(name.padEnd(14), (x.length / sr).toFixed(2) + "s", "gain", (20 * Math.log10(g)).toFixed(1), "dB, peak", peak.toFixed(2));
}
