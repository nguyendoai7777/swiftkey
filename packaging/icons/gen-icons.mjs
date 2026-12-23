#!/usr/bin/env node
// Icon app của Swiftkey: chữ `VI` trắng (toạ độ của icon khay, `crates/daemon/src/tray_icon.rs`) trên ô xanh bo góc. Kết quả đã
// commit, build không gọi. Sinh lại: node packaging/icons/gen-icons.mjs
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const pkg = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const GLYPH = [31.7588, 23.8184];
const SHAPES = [
  [[8.035, 0], [12.264, 13.853], [16.494, 0], [24.529, 0], [16.492, 23.818], [8.036, 23.818], [0, 0]],
  [[31.759, 23.818], [24.485, 23.818], [24.485, 0], [31.759, 0]],
];
const TOP = [59, 130, 246];
const BOTTOM = [29, 78, 216];
const MARGIN = 0.03;
const RADIUS = 0.22;
const GLYPH_WIDTH = 0.6;
const SAMPLES = 6;

function inside(x, y, poly) {
  let hit = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [[xi, yi], [xj, yj]] = [poly[i], poly[j]];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

// Màu [r, g, b, a] tại điểm 0..1 của ảnh.
function sample(x, y) {
  const inner = 0.5 - MARGIN - RADIUS;
  const [dx, dy] = [Math.abs(x - 0.5) - inner, Math.abs(y - 0.5) - inner];
  if (Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) > RADIUS) return [0, 0, 0, 0];
  const unit = GLYPH[0] / GLYPH_WIDTH;
  const [gx, gy] = [GLYPH[0] / 2 + (x - 0.5) * unit, GLYPH[1] / 2 + (y - 0.5) * unit];
  if (SHAPES.some((s) => inside(gx, gy, s))) return [255, 255, 255, 255];
  return [...TOP.map((v, i) => v + (BOTTOM[i] - v) * y), 255];
}

const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(buf) {
  let c = 0xffffffff;
  for (const byte of buf) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 'ascii');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, crc]);
}

function png(size) {
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const sum = [0, 0, 0, 0];
      for (let k = 0; k < SAMPLES * SAMPLES; k++) {
        const sx = (x + ((k % SAMPLES) + 0.5) / SAMPLES) / size;
        const sy = (y + (Math.floor(k / SAMPLES) + 0.5) / SAMPLES) / size;
        const c = sample(sx, sy);
        for (let i = 0; i < 3; i++) sum[i] += c[i] * c[3];
        sum[3] += c[3];
      }
      const at = y * (size * 4 + 1) + 1 + x * 4;
      if (sum[3] > 0) for (let i = 0; i < 3; i++) raw[at + i] = Math.round(sum[i] / sum[3]);
      raw[at + 3] = Math.round(sum[3] / (SAMPLES * SAMPLES));
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr.set([8, 6], 8);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

function ico(images) {
  const head = Buffer.alloc(6 + 16 * images.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(images.length, 4);
  let offset = head.length;
  images.forEach(([size, data], i) => {
    const e = 6 + 16 * i;
    head[e] = size >= 256 ? 0 : size;
    head[e + 1] = size >= 256 ? 0 : size;
    head.writeUInt16LE(1, e + 4);
    head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(data.length, e + 8);
    head.writeUInt32LE(offset, e + 12);
    offset += data.length;
  });
  return Buffer.concat([head, ...images.map(([, d]) => d)]);
}


fs.mkdirSync(path.join(pkg, 'windows'), { recursive: true });
fs.writeFileSync(path.join(pkg, 'windows/swiftkey.ico'), ico([16, 20, 24, 32, 40, 48, 64, 128, 256].map((n) => [n, png(n)])));
fs.writeFileSync(path.join(pkg, 'icons/swiftkey-256.png'), png(256));
