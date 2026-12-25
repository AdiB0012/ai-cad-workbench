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
