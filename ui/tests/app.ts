import { expect, type Locator, type Page } from '@playwright/test';
import type { MockReply } from '../src/lib/core/mock';

// Opens the app against the mocked core and records every request that
// leaves the app and every error the page logs.
export async function open(page: Page) {
  const outside: string[] = [];
  const errors: string[] = [];
  page.on('request', (request) => {
    const url = new URL(request.url());
    if (url.origin !== 'http://localhost:4173' && url.protocol !== 'data:' && url.protocol !== 'blob:') {
      outside.push(request.url());
    }
  });
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  await expect(page.getByRole('navigation', { name: 'Mode' })).toBeVisible();
  return { outside, errors };
}

/** Makes the new project in the folder that the picker answers with. The dialog starts on an empty one (F-413). */
export const makeEmpty = (page: Page): Promise<void> => page.getByRole('dialog', { name: 'New project' }).getByRole('button', { name: 'Choose a folder…' }).click();

/**
 * Scripts the model's next reply, which starts to stream only once the
 * returned function is called: until then a test can look at what shows
 * before its end, however slow its machine is.
 */
export async function heldReply(page: Page, reply: Omit<MockReply, 'after'>): Promise<() => Promise<void>> {
  const start = await page.evaluateHandle((script) => {
    let go = () => {};
    const after = new Promise<void>((resolve) => (go = resolve));
    window.__acwMockCore?.scriptReply({ ...script, after });
    return go;
  }, reply);
  return () => start.evaluate((go) => go());
}

/** Waits until the page has drawn what it has now: a scroll the app asks for comes with the next frame. */
export const frames = (page: Page): Promise<void> =>
  page.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(() => done())))));

/**
 * What the viewport draws, without the buttons and names that stand over it.
 * The same view gives the same picture to the last bit; a button whose text
 * changed and changed back may differ by a shade. It is taken again until two
 * in a row are the same, so a frame that was still to be drawn is in it.
 */
export async function viewPicture(canvas: Locator): Promise<Buffer> {
  // The app's content security policy refuses a style element, as Playwright's own option would add, but no sheet of a script.
  const sheet = await canvas.evaluateHandle(() => {
    const alone = new CSSStyleSheet();
    alone.replaceSync('canvas ~ * { opacity: 0 !important; transition: none !important; }');
    document.adoptedStyleSheets.push(alone);
    return alone;
  });
  let [before, picture] = [await canvas.screenshot(), await canvas.screenshot()];
  while (!picture.equals(before)) [before, picture] = [picture, await canvas.screenshot()];
  await sheet.evaluate((alone) => {
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter((other) => other !== alone);
  });
  return picture;
}

/**
 * How dark the darkest pixel within 3 pixels of the model's point `at` is,
 * beside what most of them show: 0 without a line there, up to 255.
 */
export async function lineAt(canvas: Locator, at: [number, number, number]): Promise<number> {
  const page = canvas.page();
  const [x, y] = await page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], at);
  const box = (await canvas.boundingBox())!;
  const shot = await page.screenshot({ clip: { x: Math.round(box.x + x) - 3, y: Math.round(box.y + y) - 3, width: 7, height: 7 } });
  return page.evaluate(async (png) => {
    const image = await createImageBitmap(new Blob([Uint8Array.from(atob(png), (c) => c.charCodeAt(0))]));
    const context = new OffscreenCanvas(image.width, image.height).getContext('2d')!;
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, image.width, image.height);
    const greys = Array.from({ length: data.length / 4 }, (_, i) => (data[4 * i]! + data[4 * i + 1]! + data[4 * i + 2]!) / 3).sort((a, b) => a - b);
    return greys[Math.floor(greys.length / 2)]! - greys[0]!;
  }, shot.toString('base64'));
}

/** What the window calls a part or a feature that was given no name (D-03): `motor_mount` is "Motor mount". */
export const called = (id: string) => (id.charAt(0).toUpperCase() + id.slice(1)).replaceAll('_', ' ');

/** The rows of the History tab, newest first: each says when, what, where and who (F-213). */
export const historyRows = (page: Page): Locator =>
  page.getByRole('list', { name: 'Steps, newest first' }).getByRole('listitem');

/** What each row of `rows` says was done, without the rest of it. */
export const said = (rows: Locator): Locator => rows.locator('[data-action^="history.entry."]');

/** What the History tab says was done, newest first. */
export const steps = (page: Page): Locator => said(historyRows(page));

/** The steps the History tab marks as undone. */
export const undone = (page: Page): Locator => said(historyRows(page).filter({ hasText: 'undone' }));

/** What the card of a tool in the bars above the model says it needs first. The pointer goes to the grey tool and away again. */
export async function expectReason(tool: Locator, why: string | RegExp): Promise<void> {
  const page = tool.page();
  // A tool that was just clicked shows no card until the pointer comes back to it.
  await page.mouse.move(0, 0);
  await tool.hover();
  await expect(page.getByRole('tooltip').locator('.why')).toHaveText(why);
  await page.mouse.move(0, 0);
  await expect(page.getByRole('tooltip')).toHaveCount(0);
}

/** The ids of all actions the palette lists now. It draws more rows on the way down. */
export async function paletteActions(page: Page): Promise<string[]> {
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  const rows = palette.getByRole('option');
  const all = Number(await rows.first().getAttribute('aria-setsize'));
  while ((await rows.count()) < all) {
    const drawn = await rows.count();
    await rows.last().scrollIntoViewIfNeeded();
    await expect.poll(() => rows.count()).toBeGreaterThan(drawn);
  }
  const ids = await rows.evaluateAll((nodes) => nodes.map((n) => n.getAttribute('data-action-id') ?? ''));
  await page.keyboard.press('Escape');
  await expect(palette).toHaveCount(0);
  return ids;
}
