import { test, type Page } from '@playwright/test';
import { open } from './app';

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const box = (page: Page) => page.getByRole('textbox', { name: 'Message to the assistant' });
async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await page.waitForFunction(() => document.querySelector('header')?.textContent?.includes('gearbox'));
}
async function watch(page: Page) {
  await page.addInitScript(() => {
    const w = window as any;
    w.__long = [];
    new PerformanceObserver((l) => {
      for (const e of l.getEntries() as any[])
        w.__long.push({ at: e.startTime, ms: e.duration, block: e.blockingDuration, render: e.renderStart, style: e.styleAndLayoutStart, scripts: e.scripts.map((s: any) => `${s.invokerType}:${s.invoker}:${s.sourceFunctionName}:${Math.round(s.duration)}:${s.sourceCharPosition}`) });
    }).observe({ type: 'long-animation-frame', buffered: true });
  });
}
const act = (page: Page, how: 'palette' | 'stop') =>
  page.evaluate(async (how) => {
    const w = window as any;
    const before: number[] = [];
    if (how === 'stop') { let last = performance.now(); for (let i = 0; i < 1; i++) await 0; before.push(last); }
    const start = performance.now();
    const shown = how === 'palette' ? 'dialog[open]' : 'li.message[data-state="stopped"]';
    let dom = -1;
    const seen = new MutationObserver(() => { if (dom < 0 && document.querySelector(shown)) dom = performance.now() - start; });
    seen.observe(document, { subtree: true, childList: true, attributes: true });
    if (how === 'palette') window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));
    else document.querySelector<HTMLButtonElement>('button[data-action="chat.stop"]')!.click();
    const sync = performance.now() - start;
    const frames: number[] = [];
    let ms = -1;
    while (frames.length < 6) {
      await new Promise((r) => requestAnimationFrame(r));
      frames.push(Math.round(performance.now() - start));
      if (ms < 0 && document.querySelector(shown)) ms = performance.now() - start;
    }
    await new Promise((r) => setTimeout(r, 300));
    return { how, start: Math.round(start), sync: Math.round(sync), dom: Math.round(dom), ms: Math.round(ms), frames, long: w.__long.filter((l: any) => l.at + l.ms > start - 50 && l.at < start + 700) };
  }, how);
const say = (name: string, x: unknown) => console.log(`PROBE ${name} ${JSON.stringify(x)}`);

test('cold palette', async ({ page }) => { await watch(page); await open(page); say('cold', await act(page, 'palette')); });
test('rested palette', async ({ page }) => { await watch(page); await open(page); await page.waitForTimeout(3000); say('rested', await act(page, 'palette')); });
async function stream(page: Page) {
  await watch(page); await open(page); await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: Array.from({ length: 7500 }, (_, n) => `Piece ${String(n).padStart(4, '0')} of the long reply. `.padEnd(79, '.') + (n % 8 === 7 ? '\n' : '.')), pieceMs: 4, end: 'hang' }));
  await box(page).fill('Explain the whole gearbox.');
  await box(page).press('Enter');
  await page.waitForFunction(() => document.querySelector('li.message[data-state="streaming"]')?.textContent?.includes('Piece 0150'), null, { polling: 100 });
}
test('stop at once', async ({ page }) => { await stream(page); say('stop', await act(page, 'stop')); });
test('stop after the palette', async ({ page }) => { await stream(page); say('palette-in-stream', await act(page, 'palette')); await page.keyboard.press('Escape'); await page.waitForFunction(() => !document.querySelector('dialog[open]')); say('stop-after-palette', await act(page, 'stop')); });
test('stop late', async ({ page }) => { await stream(page); await page.waitForTimeout(3000); say('stop-late', await act(page, 'stop')); });
