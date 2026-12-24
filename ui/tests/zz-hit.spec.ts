import { expect, test } from '@playwright/test';
import { open } from './app';
// scratch: the user presses Stop just before the picture is due
for (let k = 0; k < Number(process.env.REP ?? 6); k++) test(`hit ${k}`, async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as any; let held: any; w.__hit = null;
    Object.defineProperty(w, '__acwScene', { get: () => held, set: (s) => { held = s; if (!s) return;
      const pic = s.picture.bind(s); s.picture = (b: any) => {
        const start = performance.now(); document.querySelector<HTMLButtonElement>('button[data-action="chat.stop"]')?.click(); const click = performance.now() - start;
        const parts: any = {}; const gl = s.renderer.getContext(); const draws = s.renderer.info.programs?.length;
        const ren = s.renderer.render; s.renderer.render = (a: any, c: any) => { const t = performance.now(); ren.call(s.renderer, a, c); (parts.render ??= []).push(Math.round(performance.now() - t)); };
        const di = CanvasRenderingContext2D.prototype.drawImage; CanvasRenderingContext2D.prototype.drawImage = function (this: any, ...x: any) { const t = performance.now(); (di as any).apply(this, x); parts.drawImage = Math.round(performance.now() - t); } as any;
        const t = performance.now(); const r = pic(b); const took = performance.now() - t; s.renderer.render = ren; CanvasRenderingContext2D.prototype.drawImage = di; void gl;
        const check = () => { if (document.querySelector('li.message[data-state="stopped"]')) w.__hit = { stop: Math.round(performance.now() - start), click: Math.round(click), picture: Math.round(took), programs: [draws, s.renderer.info.programs?.length], ...parts }; else requestAnimationFrame(check); };
        requestAnimationFrame(check); return r; };
    }, configurable: true });
  });
  const cdp = await page.context().newCDPSession(page);
  await open(page);
  const RATE = Number(process.env.RATE ?? 1);
  if (RATE > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: RATE });
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  await page.evaluate(() => { window.__acwMockCore?.scriptReply({ pieces: Array.from({ length: 2000 }, (_, n) => `Piece ${String(n).padStart(4, '0')} of the long reply. `.padEnd(79, '.') + (n % 8 === 7 ? '\n' : '.')), pieceMs: 4, end: 'hang' }); });
  const box = page.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Explain'); await box.press('Enter');
  await expect.poll(() => page.evaluate(() => (window as any).__hit)).not.toBeNull();
  console.log(`hit ${k}`, JSON.stringify(await page.evaluate(() => (window as any).__hit)));
});
