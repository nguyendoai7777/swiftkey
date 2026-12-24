#!/usr/bin/env node
// Icon app của Swiftkey — chim én (swift) gấp giấy ba sắc xanh trên ô trắng, cùng phong cách icon Ferry: mặt phẳng, mặt vẽ
// sau chừa khe với mặt trước. Nhìn từ trên, bay chếch lên phải, đuôi chẻ đôi. Đa giác lồi + khoảng cách có dấu, không cần
// công cụ ảnh. Kết quả đã commit, build không gọi. Sinh lại: node packaging/icons/gen-icons.mjs
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const pkg = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const WING = hex('#4D6BFE');
const LIGHT = hex('#8FA6FF');
const KEEL = hex('#2F49D1');
const TILE_TOP = hex('#FFFFFF');
const TILE_BOTTOM = hex('#EEF1FF');
const SAMPLES = 4;
const GAP = 1.3;
const MARGIN = 0.03;
const BIRD_WIDTH = 0.76; // bề ngang chim so với cả ảnh

// Đường cong bậc hai từ `from` qua điểm điều khiển `via` tới `to`, lấy 24 đoạn (bỏ điểm đầu: trùng điểm cuối đoạn trước).
const curve = (from, via, to) =>
  Array.from({ length: 14 }, (_, i) => {
    const t = (i + 1) / 14;
    return [0, 1].map((k) => (1 - t) ** 2 * from[k] + 2 * t * (1 - t) * via[k] + t ** 2 * to[k]);
  });

// Chim trong hệ đầu hướng lên, gốc ở thân; xoay 45° cho đầu chỉ lên phải. Thứ tự vẽ: cánh, đuôi, thân.
const mirror = (pts) => pts.map(([x, y]) => [-x, y]);
// Cánh lưỡi liềm: mép trước cong rộng, mép sau cong vào.
const LEFT_WING = [...curve([0, 3], [0, -3], [-1, -9]), ...curve([-1, -9], [-19, -13], [-23, 12]), ...curve([-23, 12], [-14, -3], [0, 3])];
const LEFT_TAIL = [[-4, 3], [0, 5], [0, 10], ...curve([0, 10], [-4, 15], [-10, 22]), ...curve([-10, 22], [-6, 13], [-4, 3])];
const BODY = [
  ...curve([0, -19], [5, -18], [4.5, -10]),
  ...curve([4.5, -10], [4.5, 0], [0, 9]),
  ...curve([0, 9], [-4.5, 0], [-4.5, -10]),
  ...curve([-4.5, -10], [-5, -18], [0, -19]),
];
const FACES = [
  { pts: LEFT_WING, rgb: WING },
  { pts: mirror(LEFT_WING), rgb: LIGHT },
  { pts: LEFT_TAIL, rgb: WING },
  { pts: mirror(LEFT_TAIL), rgb: LIGHT },
  { pts: BODY, rgb: KEEL },
].map(({ pts, rgb }) => ({ rgb, pts: pts.map(([x, y]) => [(x - y) * Math.SQRT1_2, (x + y) * Math.SQRT1_2]) }));

for (const f of FACES) {
  const [xs, ys] = [f.pts.map((p) => p[0]), f.pts.map((p) => p[1])];
  f.box = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
}
const all = FACES.flatMap((f) => f.pts);
const span = (i) => [Math.min(...all.map((p) => p[i])), Math.max(...all.map((p) => p[i]))];
const [[minX, maxX], [minY, maxY]] = [span(0), span(1)];
const CENTER = [(minX + maxX) / 2, (minY + maxY) / 2];
const EXTENT = Math.max(maxX - minX, maxY - minY);

// Khoảng cách có dấu tới một đa giác bất kỳ (âm = bên trong).
function dist({ pts, box }, x, y) {
  // Ngoài khung bao hơn một khe thì chắc chắn không chạm: khỏi duyệt cạnh.
  if (x < box[0] - GAP || x > box[1] + GAP || y < box[2] - GAP || y > box[3] + GAP) return Infinity;
  let [near, inside] = [Infinity, false];
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const [[ax, ay], [bx, by]] = [pts[j], pts[i]];
    const [vx, vy] = [bx - ax, by - ay];
    const t = Math.max(0, Math.min(1, ((x - ax) * vx + (y - ay) * vy) / (vx * vx + vy * vy || 1)));
    near = Math.min(near, Math.hypot(x - ax - t * vx, y - ay - t * vy));
    if (by > y !== ay > y && x < ((ax - bx) * (y - by)) / (ay - by) + bx) inside = !inside;
  }
  return inside ? -near : near;
}

// Màu chim tại điểm, hoặc null nếu là nền / khe.
function birdAt(x, y) {
  for (let i = FACES.length - 1; i >= 0; i--) {
    if (dist(FACES[i], x, y) > 0) continue;
    return FACES.slice(i + 1).some((f) => dist(f, x, y) < GAP) ? null : FACES[i].rgb;
  }
  return null;
}

// Màu [r, g, b, a] tại điểm 0..1 của ảnh.
function sample(x, y) {
  const half = 0.5 - MARGIN;
  const radius = half * 0.45;
  const [dx, dy] = [Math.abs(x - 0.5) - (half - radius), Math.abs(y - 0.5) - (half - radius)];
  if (Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) > radius) return [0, 0, 0, 0];
  const unit = EXTENT / BIRD_WIDTH;
  const bird = birdAt(CENTER[0] + (x - 0.5) * unit, CENTER[1] + (y - 0.5) * unit);
  if (bird) return [...bird, 255];
  return [...TILE_TOP.map((v, i) => v + (TILE_BOTTOM[i] - v) * y), 255];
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
// Linux: theme hicolor, mỗi cỡ một tệp (như Ferry).
fs.mkdirSync(path.join(pkg, 'linux/icons'), { recursive: true });
for (const n of [16, 24, 32, 48, 64, 128, 256, 512]) fs.writeFileSync(path.join(pkg, `linux/icons/${n}x${n}.png`), png(n));
