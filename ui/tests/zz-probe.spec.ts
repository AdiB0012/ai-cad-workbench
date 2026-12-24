import { expect, test, type Page } from '@playwright/test';
import { open } from './app';
// scratch probe, never committed
const RATE = Number(process.env.RATE ?? 1);
for (let k = 0; k < Number(process.env.REP ?? 6); k++) test(`probe ${k}`, async ({ page }) => {
  await page.addInitScript((kind) => {
    const w = window as any; w.__log = []; let was = performance.now(); const beat = () => { const n = performance.now(); if (n - was > 100) w.__log.push(['noframe', Math.round(was), Math.round(n - was)]); was = n; requestAnimationFrame(beat); }; requestAnimationFrame(beat); let tick = performance.now(); setInterval(() => { const n = performance.now(); if (n - tick > 120) w.__log.push(['notimer', Math.round(tick), Math.round(n - tick)]); tick = n; }, 20);
    new PerformanceObserver((l) => { for (const e of l.getEntries()) if (e.duration > 60) w.__log.push(['long', Math.round(e.startTime), Math.round(e.duration)]); }).observe({ type: 'longtask', buffered: true });
    let held: any; Object.defineProperty(w, '__acwScene', { get: () => held, set: (s) => { held = s; if (!s) return; if (kind === 'none') s.picture = async () => null;
      const pic = s.picture.bind(s); s.picture = async (b: any) => { const t = performance.now(); const p = pic(b); w.__log.push(["picture sync", Math.round(t), Math.round(performance.now() - t)]); const r = await p; w.__log.push(['picture', Math.round(t), Math.round(performance.now() - t)]);
        if (r) { const tb = r.toBlob.bind(r); r.toBlob = (cb: any) => { const t2 = performance.now(); tb((x: any) => { w.__log.push(['blob', Math.round(t2), Math.round(performance.now() - t2)]); cb(x); }); } }
        return r; };
      const ren = s.renderer.render.bind(s.renderer); s.renderer.render = (a: any, c: any) => { const t = performance.now(); ren(a, c); const d = performance.now() - t; if (d > 5) w.__log.push(['render', Math.round(t), Math.round(d)]); };
    }, configurable: true });
  }, process.env.KIND ?? '');
  const cdp = await page.context().newCDPSession(page);
  await open(page);
  if (RATE > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: RATE });
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  await page.evaluate(() => { (window as any).__log.push(['opened', Math.round(performance.now()), 0]); window.__acwMockCore?.scriptReply({ pieces: Array.from({ length: 2000 }, (_, n) => `Piece ${String(n).padStart(4, '0')} of the long reply. `.padEnd(79, '.') + (n % 8 === 7 ? '\n' : '.')), pieceMs: 4, end: 'hang' }); });
  const box = page.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Explain'); await box.press('Enter');
  await expect(page.locator('li.message').nth(1)).toContainText('Piece 0150');
  await page.evaluate(() => { (window as any).__log.push(['150', Math.round(performance.now()), 0]); });
  const first = (sel: string, act: string) => page.evaluate(([sel, act]) => new Promise<number>((resolve) => { const w = window as any; const start = performance.now();
     if (act === 'k') window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true })); else document.querySelector<HTMLButtonElement>('button[data-action="chat.stop"]')?.click();
     const sync = performance.now() - start; const check = () => { if (document.querySelector(sel!)) { w.__log.push([act + ' sync ' + Math.round(sync), Math.round(start), Math.round(performance.now() - start)]); resolve(performance.now() - start); } else requestAnimationFrame(check); }; requestAnimationFrame(check); }), [sel, act] as const);
  await first('dialog[open]', 'k');
  await page.keyboard.press('Escape');
  await expect(page.locator('dialog[open]')).toHaveCount(0);
  const ms = await first('li.message[data-state="stopped"]', 'STOP');
  const r = await page.evaluate(() => new Promise<any>((resolve) => setTimeout(() => resolve((window as any).__log), 600)));
  r.sort((a: any, b: any) => a[1] - b[1]);
  const at = 0;
  console.log(`${ms > 100 ? 'SLOW' : 'ok'} ${ms.toFixed(0)}`, JSON.stringify(r.slice(at)));
});
