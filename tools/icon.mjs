// Draws the Vanta Voice icon: five sound bars whose offsets form a V.
import { deflateSync, crc32 } from "node:zlib"; import { writeFileSync } from "node:fs";
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const box = (x, y, cx, cy, hw, hh, r) => { const dx = Math.abs(x - cx) - hw + r, dy = Math.abs(y - cy) - hh + r; return Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) + Math.min(Math.max(dx, dy), 0) - r; };
const bars = [[0.225, 0.40, 0.125], [0.3625, 0.50, 0.17], [0.5, 0.615, 0.195], [0.6375, 0.50, 0.17], [0.775, 0.40, 0.125]];
function draw(n) {
  const out = Buffer.alloc(n * n * 4), S = 4, small = n <= 24;
  for (let py = 0; py < n; py++) for (let px = 0; px < n; px++) {
    let c = [0, 0, 0], al = 0;
    for (let s = 0; s < S * S; s++) {
      const x = (px + ((s % S) + 0.5) / S) / n, y = (py + (Math.floor(s / S) + 0.5) / S) / n;
      if (box(x, y, 0.5, 0.5, 0.48, 0.48, 0.225) > 0) continue;
      let col = mix([30, 32, 46], [10, 11, 16], y);
      const edge = box(x, y, 0.5, 0.5, 0.48, 0.48, 0.225); if (edge > -0.012 && !small) col = mix(col, [120, 130, 180], 0.35 * (1 - y));
      bars.forEach(([bx, by, h], i) => { if (box(x, y, bx, by, small ? 0.052 : 0.043, h, 0.043) < 0) { const t = Math.min(1, Math.max(0, (y - by + h) / (2 * h))); col = i === 2 ? mix([176, 190, 255], [122, 142, 255], t) : mix([255, 255, 255], [206, 212, 236], t); } });
      c = c.map((v, i) => v + col[i]); al++;
    }
    const o = (py * n + px) * 4; if (al) { out[o] = c[0] / al; out[o + 1] = c[1] / al; out[o + 2] = c[2] / al; out[o + 3] = Math.round(255 * al / (S * S)); }
  }
  return out;
}
function png(n, rgba) {
  const raw = Buffer.alloc(n * (n * 4 + 1)); for (let y = 0; y < n; y++) rgba.copy(raw, y * (n * 4 + 1) + 1, y * n * 4, (y + 1) * n * 4);
  const ch = (t, d) => { const b = Buffer.concat([Buffer.from(t), d]), l = Buffer.alloc(4), c = Buffer.alloc(4); l.writeUInt32BE(d.length); c.writeUInt32BE(crc32(b) >>> 0); return Buffer.concat([l, b, c]); };
  const h = Buffer.alloc(13); h.writeUInt32BE(n, 0); h.writeUInt32BE(n, 4); h[8] = 8; h[9] = 6;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), ch("IHDR", h), ch("IDAT", deflateSync(raw, { level: 9 })), ch("IEND", Buffer.alloc(0))]);
}
const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256], imgs = sizes.map((n) => png(n, draw(n)));
const head = Buffer.alloc(6 + 16 * sizes.length); head.writeUInt16LE(1, 2); head.writeUInt16LE(sizes.length, 4); let off = head.length;
sizes.forEach((n, i) => { const o = 6 + 16 * i; head[o] = head[o + 1] = n % 256; head.writeUInt16LE(1, o + 4); head.writeUInt16LE(32, o + 6); head.writeUInt32LE(imgs[i].length, o + 8); head.writeUInt32LE(off, o + 12); off += imgs[i].length; });
writeFileSync("installer/icon.ico", Buffer.concat([head, ...imgs])); writeFileSync("installer/icon.png", imgs[8]); writeFileSync("app/assets/icon64.rgba", draw(64));

// Pictures for the installer: the side of the first and last page, and the page header.
function bmp(file, w, h, px) {
  const row = Math.ceil((w * 3) / 4) * 4, b = Buffer.alloc(54 + row * h); b.write("BM"); b.writeUInt32LE(b.length, 2); b.writeUInt32LE(54, 10); b.writeUInt32LE(40, 14); b.writeInt32LE(w, 18); b.writeInt32LE(h, 22); b.writeUInt16LE(1, 26); b.writeUInt16LE(24, 28); b.writeUInt32LE(row * h, 34);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const c = px(x, y), o = 54 + (h - 1 - y) * row + x * 3; b[o] = c[2]; b[o + 1] = c[1]; b[o + 2] = c[0]; }
  writeFileSync(file, b);
}
const BG = [16, 18, 26];
/** The five bars, `size` pixels wide with their centre at cx, cy; returns coverage and colour. */
function mark(x, y, cx, cy, size) {
  const S = 4; let c = [0, 0, 0], n = 0;
  for (let s = 0; s < S * S; s++) {
    const u = (x + ((s % S) + 0.5) / S - cx) / size + 0.5, v = (y + (Math.floor(s / S) + 0.5) / S - cy) / size + 0.5;
    bars.forEach(([bx, by, h], i) => { if (box(u, v, bx, by, 0.043, h, 0.043) < 0) { const t = Math.min(1, Math.max(0, (v - by + h) / (2 * h))), col = i === 2 ? mix([176, 190, 255], [122, 142, 255], t) : mix([255, 255, 255], [206, 212, 236], t); c = c.map((a, k) => a + col[k]); n++; } });
  }
  return [n / (S * S), n ? c.map((a) => a / n) : c];
}
/** A calm voice wave across the lower part of the side picture. */
const wave = (x, y, w, mid, amp, k, ph) => { const e = Math.sin((Math.PI * (x + 14)) / (w + 28)), f = (q) => mid + Math.sin((q / w) * k * 2 * Math.PI + ph) * amp * e, d = Math.abs(y - f(x)) / Math.hypot(1, f(x + 0.5) - f(x - 0.5)); return Math.max(0, Math.min(1, 1.5 - d)); };
bmp("installer/side.bmp", 164, 314, (x, y) => {
  let c = mix([30, 33, 50], [12, 13, 19], Math.min(1, y / 260));
  c = mix(c, [147, 165, 255], 0.22 * wave(x, y, 164, 232, 34, 1.7, 0.9)); c = mix(c, [147, 165, 255], 0.9 * wave(x, y, 164, 232, 22, 2.4, 0));
  const [a, m] = mark(x, y, 82, 92, 112); return mix(c, m, a);
});
bmp("installer/header.bmp", 150, 57, (x, y) => { const [a, m] = mark(x, y, 116, 28.5, 50); return mix(BG, m, a); });
