// Draws the WTFS icon set into assets/icon. Run: npm i --no-save @resvg/resvg-js && node scripts/build-icons.mjs
import { writeFileSync } from 'node:fs';
import { Resvg } from '@resvg/resvg-js';

const INK = '#0A0A0A', PAPER = '#FAFAFA', MARK = '#E8721A';
const OUT = new URL('../assets/icon/', import.meta.url);

// Each letter is drawn as strokes in a box of 1 by 1, so no font is needed.
const LETTERS = {
  W: [['M', 0, 0], ['L', .25, 1], ['L', .5, .18], ['L', .75, 1], ['L', 1, 0]],
  T: [['M', 0, 0], ['L', 1, 0], ['M', .5, 0], ['L', .5, 1]],
  F: [['M', 1, 0], ['L', 0, 0], ['L', 0, 1], ['M', 0, .5], ['L', .8, .5]],
  S: [['M', .96, .19], ['C', .88, .06, .7, 0, .5, 0], ['C', .24, 0, .05, .1, .05, .26], ['C', .05, .43, .26, .47, .5, .5],
      ['C', .77, .53, .97, .59, .97, .75], ['C', .97, .92, .76, 1, .5, 1], ['C', .29, 1, .12, .94, .02, .8]],
};
const letter = (c, x, y, w, h) => LETTERS[c]
  .map(([op, ...p]) => op + p.map((v, i) => +(i % 2 ? y + v * h : x + v * w).toFixed(2)).join(' ')).join('');
const strokes = (d, colour, width) =>
  `<path d="${d}" fill="none" stroke="${colour}" stroke-width="${width}" stroke-linejoin="round" stroke-linecap="round"/>`;
const svg = (body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">${body}</svg>`;
const tile = `<rect width="256" height="256" rx="56" fill="${INK}"/>`;

// 64 px and up: the word above a soundbar with an orange status light.
function large() {
  const d = letter('W', 34, 74, 58, 62) + letter('T', 107, 74, 36, 62) + letter('F', 160, 74, 25, 62) + letter('S', 199, 74, 26, 62);
  let holes = '';
  for (let x = 60; x <= 196; x += 13.6) for (const y of [174, 186]) holes += `<circle cx="${x.toFixed(1)}" cy="${y}" r="2.6" fill="${INK}"/>`;
  return svg(tile + strokes(d, PAPER, 10) + `<rect x="34" y="160" width="188" height="40" rx="20" fill="${PAPER}"/>${holes}<circle cx="211" cy="180" r="4.5" fill="${MARK}"/>`);
}
// Under 64 px, and in the tray: WT over FS, which stays readable at 16 px.
function small(colour, last, background) {
  const [a, b, w, h, s] = background ? [44, 146, 70, 66, 22] : [16, 146, 94, 90, 28];
  const top = background ? 44 : 18, low = background ? 146 : 148;
  return svg((background ? tile : '') + strokes(letter('W', a, top, w, h) + letter('T', b, top, w, h) + letter('F', a, low, w, h), colour, s)
    + strokes(letter('S', b, low, w, h), last, s));
}
const png = (source, size) => Buffer.from(new Resvg(source, { fitTo: { mode: 'width', value: size } }).render().asPng());
function ico(images) {
  const head = Buffer.alloc(6 + 16 * images.length); head.writeUInt16LE(1, 2); head.writeUInt16LE(images.length, 4);
  let offset = head.length;
  images.forEach(([size, data], i) => {
    const e = 6 + 16 * i; head[e] = head[e + 1] = size % 256; head.writeUInt16LE(1, e + 4); head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(data.length, e + 8); head.writeUInt32LE(offset, e + 12); offset += data.length;
  });
  return Buffer.concat([head, ...images.map((i) => i[1])]);
}
const save = (name, data) => writeFileSync(new URL(name, OUT), data);

const big = large(), little = small(PAPER, MARK, true);
save('wtfs.svg', big); save('wtfs-small.svg', little); save('wtfs-1024.png', png(big, 1024));
save('wtfs.ico', ico([16, 20, 24, 32, 40, 48, 64, 128, 256].map((s) => [s, png(s < 64 ? little : big, s)])));
for (const [name, colour] of [['tray-dark-taskbar', PAPER], ['tray-light-taskbar', INK]]) {
  const source = small(colour, MARK, false);
  save(`${name}.svg`, source); save(`${name}.ico`, ico([16, 20, 24, 32, 40, 48].map((s) => [s, png(source, s)])));
}
if (process.argv[2]) { // contact sheet for review
  const img = (source, size, x, y, shown = size) => `<image x="${x}" y="${y}" width="${shown}" height="${shown}" style="image-rendering:pixelated" href="data:image/png;base64,${png(source, size).toString('base64')}"/>`;
  const dark = small(PAPER, MARK, false), light = small(INK, MARK, false);
  const sheet = `<svg xmlns="http://www.w3.org/2000/svg" width="900" height="560"><rect width="900" height="560" fill="#fff"/><rect y="300" width="450" height="260" fill="#202020"/><rect x="450" y="300" width="450" height="260" fill="#EEE"/>`
    + img(big, 256, 20, 20) + img(big, 64, 300, 20) + img(little, 48, 300, 110) + img(little, 32, 300, 180) + img(little, 16, 300, 230) + img(little, 16, 400, 20, 160) + img(little, 32, 600, 20, 160)
    + [[dark, 20], [light, 470]].map(([s, x]) => img(s, 16, x, 320) + img(s, 24, x + 40, 320) + img(s, 32, x + 90, 320) + img(s, 16, x, 380, 160) + img(s, 24, x + 190, 380, 168)).join('') + '</svg>';
  writeFileSync(process.argv[2], png(sheet, 900));
}
