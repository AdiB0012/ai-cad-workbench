import { expect, test, type Page } from '@playwright/test';
import type { CommandName, RecentItem } from '../src/lib/core/types';
import { makeEmpty, open } from './app';

// ACW-96: the start page with the projects opened last, and the same list
// behind the project's name in the header.

const banner = (page: Page) => page.getByRole('banner');
const start = (page: Page) => page.getByRole('main', { name: 'Your projects' });
const cards = (page: Page) => start(page).getByRole('list', { name: 'Recent projects' }).getByRole('listitem');
const trigger = (page: Page) => page.getByTestId('project-menu');
const menu = (page: Page) => page.getByRole('menu', { name: 'Projects' });
const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });

const item = (folder: string, name: string, over: Partial<RecentItem> = {}): RecentItem => ({
  folder,
  name,
  opened_at: '2026-12-22T10:46:30Z',
  opened_before: null,
  picture: null,
  missing: false,
  ...over,
});
const GEARBOX = item('/projects/gearbox', 'gearbox');
const CAR = item('/projects/car', 'car');
const WING = item('/media/stick/wing', 'wing');

function recent(page: Page, items: RecentItem[], gone: string[] = []) {
  return page.evaluate(([list, away]) => window.__acwMockCore?.recent(list, away), [items, gone] as const);
}

declare global {
  interface Window {
    /** The graphics card as a test makes it: how often the page asked whether it is done, and the calls that wait for it. */
    __gpu: { busy: boolean; asked: number; waits: string[] };
  }
}

function argsOf(page: Page, command: CommandName) {
  return page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args), command);
}

test('one click on the start page goes on with the last project', async ({ page }) => {
  const { outside, errors } = await open(page);
  // Without a project to go on with, the window is as it was.
  await expect(start(page)).toHaveCount(0);
  await expect(panel(page)).toContainText('No project is open.');

  await recent(page, [GEARBOX, CAR]);
  await expect(start(page)).toBeVisible();
  await expect(cards(page)).toHaveCount(2);
  await expect(cards(page).first()).toContainText('gearbox');
  await expect(cards(page).first()).toContainText('/projects/gearbox');
  await expect(cards(page).first()).toContainText('Opened Dec 22');
  // The panels and the modes are out of sight and out of reach.
  await expect(panel(page)).toBeHidden();
  await expect(page.getByRole('navigation', { name: 'Mode' })).toHaveCount(0);

  await cards(page).first().getByRole('button', { name: 'Open gearbox' }).click();
  await expect(start(page)).toHaveCount(0);
  await expect(banner(page)).toContainText('gearbox');
  await expect(panel(page)).toContainText('Motor mount');
  expect(await argsOf(page, 'recent_open')).toEqual([{ folder: '/projects/gearbox' }]);
  expect(await argsOf(page, 'project_pick_folder')).toEqual([]);

  // The window draws the model's picture once, and the start page shows it.
  await expect.poll(async () => (await argsOf(page, 'project_picture'))?.length).toBe(1);
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: 'Close project' }).click();
  const picture = cards(page).first().locator('img');
  await expect(picture).toBeVisible();
  expect(await picture.evaluate((img: HTMLImageElement) => [img.naturalWidth, img.naturalHeight])).toEqual([560, 315]);
  // It shows the model: something in the middle, nothing in the corners.
  const alpha = await picture.evaluate((img: HTMLImageElement) => {
    const canvas = document.createElement('canvas');
    canvas.width = img.naturalWidth;
    canvas.height = img.naturalHeight;
    const flat = canvas.getContext('2d')!;
    flat.drawImage(img, 0, 0);
    return [[280, 157], [2, 2], [557, 312]].map(([x, y]) => flat.getImageData(x!, y!, 1, 1).data[3]);
  });
  expect(alpha).toEqual([255, 0, 0]);
  await expect(cards(page).nth(1).locator('img')).toHaveCount(0);
  expect(outside).toEqual([]);
  expect(errors).toEqual([]);
});

/**
 * A graphics card that is busy until the test lets it go, and a list of the
 * calls that would keep the page waiting for it. To call before the app opens.
 */
async function busyCard(page: Page) {
  await page.addInitScript(() => {
    const gpu = (window.__gpu = { busy: true, asked: 0, waits: [] as string[] });
    const gl = WebGL2RenderingContext.prototype;
    const { clientWaitSync, readPixels, finish } = gl;
    gl.clientWaitSync = function (sync, flags, timeout) {
      gpu.asked += 1;
      if (timeout > 0) gpu.waits.push('clientWaitSync');
      return gpu.busy ? this.TIMEOUT_EXPIRED : clientWaitSync.call(this, sync, flags, timeout);
    };
    gl.readPixels = function (...args: unknown[]) {
      // Into a buffer of the card, named by an offset, it does not wait.
      if (typeof args[6] !== 'number') gpu.waits.push('readPixels');
      return (readPixels as (...args: unknown[]) => void).apply(this, args);
    };
    gl.finish = function () {
      gpu.waits.push('finish');
      finish.call(this);
    };
    const flat = CanvasRenderingContext2D.prototype;
    const { drawImage } = flat;
    flat.drawImage = function (...args: unknown[]) {
      if (args[0] instanceof HTMLCanvasElement) gpu.waits.push('drawImage');
      return (drawImage as (...args: unknown[]) => void).apply(this, args);
    };
  });
}

test('the page does not wait for the graphics card to draw the picture (NF-05)', async ({ page }) => {
  // Counted, not timed, so it holds on a computer of any speed.
  await busyCard(page);
  const { errors } = await open(page);
  await recent(page, [GEARBOX]);
  await cards(page).getByRole('button', { name: 'Open gearbox' }).click();
  await expect(panel(page)).toContainText('Motor mount');

  // The page asks now and then, and goes on meanwhile.
  await expect.poll(() => page.evaluate(() => window.__gpu.asked)).toBeGreaterThan(5);
  expect(await argsOf(page, 'project_picture')).toEqual([]);
  await page.evaluate(() => (window.__gpu.busy = false));
  await expect.poll(async () => (await argsOf(page, 'project_picture'))?.length).toBe(1);
  expect(await page.evaluate(() => window.__gpu.waits)).toEqual([]);
  expect(errors).toEqual([]);
});

test('a slow graphics card draws the picture once, whatever changes meanwhile', async ({ page }) => {
  await busyCard(page);
  const { errors } = await open(page);
  await recent(page, [GEARBOX, CAR]);
  await cards(page).getByRole('button', { name: 'Open gearbox' }).click();
  await expect.poll(() => page.evaluate(() => window.__gpu.asked)).toBeGreaterThan(0);
  // The list changes, and the picture is not in it yet: another could begin a second later.
  await recent(page, [GEARBOX]);
  await page.waitForTimeout(1500);
  await page.evaluate(() => (window.__gpu.busy = false));
  await expect.poll(async () => (await argsOf(page, 'project_picture'))?.length).toBeGreaterThan(0);
  await page.waitForTimeout(500);
  expect(await argsOf(page, 'project_picture')).toHaveLength(1);
  expect(errors).toEqual([]);
});

test('a picture that comes after its project closed is drawn again when it opens', async ({ page }) => {
  await busyCard(page);
  const { errors } = await open(page);
  // The list has a picture already, of the model as it was once.
  await recent(page, [{ ...GEARBOX, picture: 'older' }]);
  const enter = () => cards(page).getByRole('button', { name: 'Open gearbox' }).click();
  const close = async () => {
    await trigger(page).click();
    await menu(page).getByRole('menuitem', { name: 'Close project' }).click();
    await expect(cards(page)).toHaveCount(1);
  };
  const pictures = async () => (await argsOf(page, 'project_picture'))?.length;
  await enter();
  await expect.poll(() => page.evaluate(() => window.__gpu.asked)).toBeGreaterThan(0);
  await close();
  // The core takes no picture of a project that is not open.
  await page.evaluate(() => (window.__gpu.busy = false));
  await expect.poll(pictures).toBe(1);
  await expect(cards(page).locator('img')).toHaveCount(0);

  await enter();
  await expect.poll(pictures).toBe(2);
  await close();
  await expect(cards(page).locator('img')).toBeVisible();
  expect(errors).toEqual([]);
});

test('an entry goes from the list, and the last one takes the start page along', async ({ page }) => {
  await open(page);
  await recent(page, [GEARBOX, CAR]);
  await cards(page).first().getByRole('button', { name: 'Remove gearbox from the list' }).click();
  await expect(cards(page)).toHaveCount(1);
  await expect(cards(page)).toContainText('car');
  // The card in its place takes the keyboard focus.
  await expect(cards(page).getByRole('button', { name: 'Open car' })).toBeFocused();
  expect(await argsOf(page, 'recent_remove')).toEqual([{ folder: '/projects/gearbox' }]);
  await cards(page).getByRole('button', { name: 'Remove car from the list' }).click();
  await expect(start(page)).toHaveCount(0);
  await expect(panel(page).getByRole('button', { name: 'Open project…' })).toBeVisible();
});

test('a project whose folder is gone is marked, and the user can look for it', async ({ page }) => {
  await open(page);
  await recent(page, [{ ...WING, name: 'gearbox' }, CAR], [WING.folder]);
  const lost = cards(page).first();
  // The page looks by itself.
  await expect(lost).toContainText('Folder not found');
  await expect(cards(page).nth(1)).not.toContainText('Folder not found');

  // A click tries again, and says why it does not open.
  await lost.getByRole('button', { name: 'gearbox: folder not found. Try again' }).click();
  await expect(start(page).getByRole('alert')).toContainText("The project's folder was not found.");
  // The keyboard focus stays on the card, to try again.
  await expect(lost.getByRole('button', { name: 'gearbox: folder not found. Try again' })).toBeFocused();
  await start(page).getByRole('alert').getByRole('button', { name: 'Dismiss' }).click();
  await expect(start(page).getByRole('alert')).toHaveCount(0);

  // A cancelled picker changes nothing; a folder without a project says so.
  await lost.getByRole('button', { name: 'Look for it…' }).click();
  await expect.poll(async () => (await argsOf(page, 'project_pick_folder'))?.at(-1)).toEqual({ title: 'Where is the project gearbox?' });
  await expect(lost).toContainText('Folder not found');
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/tmp'));
  await lost.getByRole('button', { name: 'Look for it…' }).click();
  await expect(start(page).getByRole('alert')).toContainText('This folder holds no project.');

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await lost.getByRole('button', { name: 'Look for it…' }).click();
  await expect(banner(page)).toContainText('gearbox');
  await expect(start(page)).toHaveCount(0);
  await trigger(page).click();
  // The list has the project once, in its new place.
  await expect(menu(page).getByRole('menuitemradio')).toHaveCount(2);
  await expect(menu(page).getByRole('menuitemradio', { name: 'gearbox' })).toHaveAttribute('title', '/projects/gearbox');
});

test('a drive that wakes up brings its project back', async ({ page }) => {
  await open(page);
  await recent(page, [GEARBOX], ['/projects/gearbox']);
  await expect(cards(page)).toContainText('Folder not found');
  await page.evaluate(() => window.__acwMockCore?.folderGone('/projects/gearbox', false));
  await cards(page).getByRole('button', { name: 'gearbox: folder not found. Try again' }).click();
  await expect(banner(page)).toContainText('gearbox');
});

test('two projects of one name are told apart, also by a screen reader', async ({ page }) => {
  // Two days later: a date of today is shown by its time, and one of another year with its year.
  await page.clock.setFixedTime('2026-12-24T12:00:00Z');
  await open(page);
  await recent(page, [WING, item('/projects/wing', 'wing')], [WING.folder]);
  const [stick, disk] = [cards(page).first(), cards(page).nth(1)];
  await expect(disk.getByRole('button', { name: 'Open wing (projects)' })).toHaveAccessibleDescription(/^\/projects\/wing Opened Dec 22$/);
  await expect(stick.getByRole('button', { name: 'wing (stick): folder not found. Try again' })).toHaveAccessibleDescription(
    /^\/media\/stick\/wing Folder not found$/,
  );
});

test('while one opens, the card says so and no other one opens', async ({ page }) => {
  await open(page);
  await recent(page, [GEARBOX, CAR]);
  await page.evaluate(() => window.__acwMockCore?.slow('recent_open', 600));
  await cards(page).first().getByRole('button', { name: 'Open gearbox' }).click();
  await expect(cards(page).first()).toContainText('Opening…');
  await expect(cards(page).nth(1).getByRole('button', { name: 'Open car' })).toBeDisabled();
  await expect(banner(page)).toContainText('gearbox');
});

test('the project name in the header goes to another project without a dialog', async ({ page }) => {
  await open(page);
  await recent(page, [GEARBOX, CAR, WING], [WING.folder]);
  await cards(page).first().getByRole('button', { name: 'Open gearbox' }).click();
  await expect(trigger(page)).toHaveText('gearbox');
  await trigger(page).click();
  const items = menu(page).getByRole('menuitemradio');
  await expect(items).toHaveCount(3);
  await expect(items.first()).toHaveAttribute('aria-checked', 'true');
  await expect(items.first()).toBeFocused();
  await expect(items.nth(2)).toContainText('Folder not found. Click to look for it.');
  // The open one just closes the menu; Escape does too, and gives the focus back.
  await items.first().click();
  await expect(menu(page)).toHaveCount(0);
  await trigger(page).click();
  await page.keyboard.press('ArrowDown');
  await expect(items.nth(1)).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(trigger(page)).toBeFocused();

  // The mocked core knows no project `car`, so make it one first.
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/nose'));
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: 'New project…' }).click();
  await makeEmpty(page);
  await expect(trigger(page)).toHaveText('nose');
  await trigger(page).click();
  await menu(page).getByRole('menuitemradio', { name: 'gearbox' }).click();
  await expect(trigger(page)).toHaveText('gearbox');
  await expect(panel(page)).toContainText('Motor mount');
  expect((await argsOf(page, 'project_pick_folder'))?.length).toBe(1);

  // The missing one opens the picker instead.
  await trigger(page).click();
  await menu(page).getByRole('menuitemradio', { name: 'wing' }).click();
  await expect.poll(async () => (await argsOf(page, 'project_pick_folder'))?.length).toBe(2);
});

test('no other project opens over what the assistant does', async ({ page }) => {
  await open(page);
  await recent(page, [GEARBOX, CAR]);
  await cards(page).first().getByRole('button', { name: 'Open gearbox' }).click();
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['Because'], end: 'hang' }));
  await page.getByRole('textbox', { name: 'Message to the assistant' }).fill('How thick is the base?');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeVisible();
  await trigger(page).click();
  await expect(menu(page)).toContainText('The assistant is still answering. Stop the reply first.');
  await expect(menu(page).getByRole('menuitemradio', { name: 'car' })).toBeDisabled();
});

test('the palette opens and removes recent projects too', async ({ page }) => {
  await open(page);
  await recent(page, [CAR, GEARBOX]);
  await expect(start(page)).toBeVisible();
  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('Remove car');
  await page.keyboard.press('Enter');
  await expect(cards(page)).toHaveCount(1);
  await page.keyboard.press('Control+k');
  await palette.getByRole('combobox').fill('Open gearbox');
  await page.keyboard.press('Enter');
  await expect(banner(page)).toContainText('gearbox');
});

test.describe('on a German system in the dark', () => {
  test.use({ locale: 'de-DE', colorScheme: 'dark' });

  test('the start page speaks German, and says when the list is not kept', async ({ page }) => {
    await page.goto('/');
    await expect(trigger(page)).toHaveText('Kein Projekt geöffnet');
    await recent(page, [GEARBOX, WING], [WING.folder]);
    await page.evaluate(() => window.__acwMockCore?.failRecent('disk I/O error'));
    const shown = page.getByRole('main', { name: 'Ihre Projekte' });
    await expect(shown).toContainText('Diese Liste lässt sich gerade nicht speichern');
    await expect(shown).toContainText('Ordner nicht gefunden');
    await expect(shown).toContainText('Geöffnet: 22. Dez.');
    await expect(page.locator('.app')).toHaveAttribute('data-theme', 'dark');
  });
});
