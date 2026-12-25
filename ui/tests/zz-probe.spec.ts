import { inflateSync } from 'node:zlib';
import { mkdirSync, writeFileSync } from 'node:fs';
import { test, type Page } from '@playwright/test';
import { open } from './app';

function decode(png: Buffer) {
  let at = 8;
  let [width, height, channels] = [0, 0, 4];
  const parts: Buffer[] = [];
  while (at < png.length) {
    const size = png.readUInt32BE(at);
    const type = png.toString('latin1', at + 4, at + 8);
    const data = png.subarray(at + 8, at + 8 + size);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      channels = data[9] === 6 ? 4 : 3;
    } else if (type === 'IDAT') parts.push(data);
    at += 12 + size;
  }
  const raw = inflateSync(Buffer.concat(parts));
  const line = width * channels;
  const out = Buffer.alloc(line * height);
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (line + 1)]!;
    for (let x = 0; x < line; x += 1) {
      const v = raw[y * (line + 1) + 1 + x]!;
      const a = x >= channels ? out[y * line + x - channels]! : 0;
      const b = y > 0 ? out[(y - 1) * line + x]! : 0;
      const c = x >= channels && y > 0 ? out[(y - 1) * line + x - channels]! : 0;
      let p = 0;
      if (filter === 1) p = a;
      else if (filter === 2) p = b;
      else if (filter === 3) p = (a + b) >> 1;
      else if (filter === 4) {
        const e = a + b - c;
        const [pa, pb, pc] = [Math.abs(e - a), Math.abs(e - b), Math.abs(e - c)];
        p = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      out[y * line + x] = (v + p) & 255;
    }
  }
  return { width, height, channels, out };
}

function diff(a: Buffer, b: Buffer): string {
  const [p, q] = [decode(a), decode(b)];
  if (p.width !== q.width || p.height !== q.height) return `size ${p.width}x${p.height} ${q.width}x${q.height}`;
  let [n, most, x0, y0, x1, y1] = [0, 0, 1e9, 1e9, -1, -1];
  for (let i = 0; i < p.width * p.height; i += 1) {
    let d = 0;
    for (let c = 0; c < p.channels; c += 1) d = Math.max(d, Math.abs(p.out[i * p.channels + c]! - q.out[i * p.channels + c]!));
    if (d === 0) continue;
    n += 1;
    most = Math.max(most, d);
    const [x, y] = [i % p.width, Math.floor(i / p.width)];
    [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
  }
  return n === 0 ? 'same' : `${n} px differ by up to ${most}, x ${x0}-${x1} y ${y0}-${y1} of ${p.width}x${p.height}`;
}

const look = (page: Page) =>
  page.evaluate(() => {
    const { target, direction, distance } = window.__acwScene!.viewpoint;
    return JSON.stringify([target.toArray(), direction.toArray(), distance]);
  });

for (let round = 0; round < Number(process.env.PROBE_ROUNDS ?? 2); round += 1) {
  test(`probe keyboard ${round}`, async ({ page }, info) => {
    await open(page);
    const canvas = page.locator('canvas');
    await page.getByRole('button', { name: 'Fit view' }).waitFor();
    const say = (text: string) => console.log(`PROBE ${round} ${text}`);
    say(await page.evaluate(() => {
      const gl = document.createElement('canvas').getContext('webgl2')!;
      const info = gl.getExtension('WEBGL_debug_renderer_info');
      return `${navigator.userAgent} | ${info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : '?'}`;
    }));
    const seen: [string, Buffer][] = [];
    const take = async (name: string) => {
      for (let i = 0; i < 3; i += 1) {
        const picture = await canvas.screenshot();
        seen.push([`${name}.${i}`, picture]);
        await page.waitForTimeout(300);
      }
      say(`${name} ${await look(page)}`);
    };
    const box = (await canvas.boundingBox())!;
    say(JSON.stringify(box));
    await take('fitted');
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.wheel(0, 400);
    await page.waitForTimeout(500);
    await page.keyboard.press('f');
    await take('zoom-f');
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2 + 160, box.y + box.height / 2 + 40, { steps: 8 });
    await page.mouse.up();
    await page.keyboard.press('f');
    await take('turned');
    await page.mouse.wheel(0, 400);
    await page.waitForTimeout(500);
    await page.keyboard.press('f');
    await take('turned-f');
    await page.keyboard.press('0');
    await take('iso');
    mkdirSync('shots', { recursive: true });
    for (const [name, picture] of seen) {
      const base = name.startsWith('turned') ? seen.find(([n]) => n === 'turned.0')! : seen[0]!;
      const text = diff(picture, base[1]);
      say(`${name} against ${base[0]}: ${text}`);
      if (text !== 'same' && round === 0) writeFileSync(`shots/${info.workerIndex}-${name}.png`, picture);
    }
    if (round === 0) writeFileSync(`shots/${info.workerIndex}-fitted.png`, seen[0]![1]);
  });
}
