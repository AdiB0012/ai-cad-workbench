// node measure.mjs ROUNDS TRIES commit... : opens the car in each build in turns and times the acts.
import { createRequire } from 'node:module'; import http from 'node:http'; import fs from 'node:fs'; import path from 'node:path';
const require = createRequire(process.env.UI + '/package.json');
const { chromium } = require('playwright');
const [rounds, tries, ...builds] = process.argv.slice(2);
let dir = '';
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.json': 'application/json', '.woff2': 'font/woff2' };
const server = http.createServer((q, r) => { const p = path.join(dir, q.url === '/' ? 'index.html' : decodeURIComponent(q.url.split('?')[0])); if (!fs.existsSync(p)) { r.writeHead(404).end(); return; } r.writeHead(200, { 'content-type': types[path.extname(p)] ?? 'application/octet-stream', 'cache-control': 'no-store' }).end(fs.readFileSync(p)); }).listen(4999);
const got = {};
const browser = await chromium.launch({ args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--disable-gpu-compositing'] });
for (let r = 0; r < rounds; r += 1) for (const b of r % 2 ? [...builds].reverse() : builds) {
  dir = b.startsWith('/') ? b : `${process.env.DIST}/${b}`;
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.goto('http://localhost:4999/');
  await page.getByRole('navigation', { name: 'Mode' }).waitFor();
  await page.evaluate(() => window.__acwMockCore.pickFolder('/projects/whole-car'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await page.waitForFunction(() => document.querySelector('main canvas')?.dataset.bodies === '1200');
  await page.waitForTimeout(500);
  const t = await page.evaluate(async (tries) => {
    let patched = () => {}; await window.__acwMockCore.listen('state:patch', () => patched(performance.now()));
    const parts = document.querySelectorAll('#tree-parts [data-action^="selection.part."]'); const out = { patch: [], script: [], tab: [] };
    for (let i = 0; i < tries; i += 1) {
      await new Promise((d) => setTimeout(d, 120));
      const at = new Promise((d) => (patched = d)); parts[(40 * i + (i / 5 | 0)) % 200].click();
      const from = await at; await new Promise((d) => setTimeout(d)); 
      out.script.push(performance.now() - from);
      await new Promise((d) => requestAnimationFrame(() => setTimeout(d)));
      out.patch.push(performance.now() - from);
    }
    for (let i = 0; i < tries; i += 1) {
      await new Promise((d) => setTimeout(d, 200));
      const from = performance.now(); document.querySelectorAll('[role="tab"]')[(i + 1) % 2].click();
      await new Promise((d) => requestAnimationFrame(() => setTimeout(d)));
      out.tab.push(performance.now() - from);
    }
    return out;
  }, +tries);
  (got[b] ??= { patch: [], script: [], tab: [], n: [] }).patch.push(...t.patch); got[b].tab.push(...t.tab); got[b].script.push(...t.script);
  got[b].n = await page.evaluate(() => document.querySelectorAll('*').length);
  await page.close();
}
const med = (a) => [...a].sort((x, y) => x - y)[a.length >> 1];
for (const b of builds) console.log(b.slice(-28).padEnd(28), 'RESULT patch median', med(got[b].patch).toFixed(1), 'min', Math.min(...got[b].patch).toFixed(1), '| script median', med(got[b].script).toFixed(1), '| tab median', med(got[b].tab).toFixed(1));
await browser.close(); server.close();
