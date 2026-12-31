import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The app shell against the mocked core (docs/architecture.md, "Tests").

test('shows the four areas and reports ready once', async ({ page }) => {
  const { outside, errors } = await open(page);

  await expect(page.getByRole('complementary', { name: 'Project' })).toBeVisible();
  await expect(page.getByRole('main')).toBeVisible();
  await expect(page.getByRole('region', { name: 'Checks and history' })).toBeVisible();
  await expect(page.getByRole('complementary', { name: 'Assistant' })).toBeVisible();
  await expect(page.getByRole('contentinfo', { name: 'Status' })).toContainText('Version 0.1.0');

  await expect
    .poll(() => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'ui_ready').length))
    .toBe(1);

  // F-810: the UI loads no remote resource and runs under the app's CSP.
  expect(outside).toEqual([]);
  expect(errors).toEqual([]);
});

test('shows a tab for each mode the app has', async ({ page }) => {
  await open(page);
  const modes = page.getByRole('navigation', { name: 'Mode' }).getByRole('button');
  await expect(modes).toHaveText(['Design', 'Assemble', 'Print prep', 'Analyze']);
  await expect(modes.nth(0)).toHaveAttribute('aria-pressed', 'true');

  await modes.nth(1).click();
  await expect(modes.nth(1)).toHaveAttribute('aria-pressed', 'true');
  await expect(modes.nth(0)).toHaveAttribute('aria-pressed', 'false');
});

test('panels hide, minimize and expand', async ({ page }) => {
  await open(page);
  const project = page.getByRole('complementary', { name: 'Project', exact: true });
  const rail = page.getByRole('complementary', { name: 'Project, minimized' });

  await page.getByRole('button', { name: 'Minimize the project panel' }).click();
  await expect(project).toBeHidden();
  await expect(rail).toBeVisible();

  await page.getByRole('button', { name: 'Expand the project panel' }).click();
  await expect(project).toBeVisible();

  const toggle = page.getByRole('button', { name: 'Show or hide the project panel' });
  await toggle.click();
  await expect(project).toBeHidden();
  await expect(rail).toBeHidden();
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await toggle.click();
  await expect(project).toBeVisible();

  await page.getByRole('button', { name: 'Minimize checks and history' }).click();
  await expect(page.getByText('No checks have run yet.')).toBeHidden();
  await page.getByRole('button', { name: 'Expand checks and history' }).click();
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(page.getByText('No history yet.')).toBeVisible();
});

test('the theme is chosen in the general settings', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await open(page);
  const app = page.locator('.app');
  await expect(app).toHaveAttribute('data-theme', 'light');
  // The header has no theme switch.
  await expect(page.getByRole('banner').getByRole('button', { name: /theme/ })).toHaveCount(0);

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  // The settings open at their first section, General.
  await expect(dialog.getByRole('heading', { level: 3 })).toHaveText('General');
  const theme = dialog.getByRole('group', { name: 'Theme' });
  await expect(theme.getByRole('button')).toHaveText(['Light', 'Dark']);
  await expect(theme.getByRole('button', { name: 'Light' })).toHaveAttribute('aria-pressed', 'true');

  await theme.getByRole('button', { name: 'Dark' }).click();
  await expect(app).toHaveAttribute('data-theme', 'dark');
  await expect(app).toHaveCSS('background-color', 'rgb(12, 12, 13)');
  await expect(theme.getByRole('button', { name: 'Dark' })).toHaveAttribute('aria-pressed', 'true');
  await expect(theme.getByRole('button', { name: 'Light' })).toHaveAttribute('aria-pressed', 'false');
  await theme.getByRole('button', { name: 'Light' }).click();
  await expect(app).toHaveAttribute('data-theme', 'light');
});

test('starts in the system theme', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await open(page);
  await expect(page.locator('.app')).toHaveAttribute('data-theme', 'dark');
});

test('undo and redo wait for a project', async ({ page }) => {
  await open(page);
  await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Redo' })).toBeDisabled();
});

test('every button runs a registered action (NF-20)', async ({ page }) => {
  await open(page);
  const buttons = page.getByRole('button');
  const count = await buttons.count();
  expect(count).toBeGreaterThan(5);
  for (let i = 0; i < count; i++) {
    await expect(buttons.nth(i)).toHaveAttribute('data-action', /^[a-z]+\.[A-Za-z.]+$/);
  }
});

test('the viewport draws the build plane with WebGL 2', async ({ page }) => {
  const { errors } = await open(page);
  const canvas = page.getByRole('main').locator('canvas');
  await expect(page.getByRole('button', { name: 'Fit view' })).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);

  // The drawing buffer matches the canvas size times the pixel ratio (NF-20).
  const size = await canvas.evaluate((c: HTMLCanvasElement) => ({
    buffer: [c.width, c.height],
    css: [c.clientWidth, c.clientHeight],
    ratio: window.devicePixelRatio,
  }));
  expect(size.css[0]).toBeGreaterThan(0);
  expect(size.buffer).toEqual([Math.round(size.css[0]! * size.ratio), Math.round(size.css[1]! * size.ratio)]);

  await page.getByRole('button', { name: 'Fit view' }).click();
  expect(errors).toEqual([]);
});

test('without WebGL 2 the viewport says why', async ({ page }) => {
  await page.addInitScript(() => {
    const original = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement, kind: string, ...rest: unknown[]) {
      return kind === 'webgl2' ? null : (original as (...a: unknown[]) => unknown).call(this, kind, ...rest);
    } as typeof original;
  });
  const { errors } = await open(page);
  await expect(page.getByRole('alert')).toHaveText(/needs WebGL 2/);
  await expect(page.getByRole('button', { name: 'Fit view' })).toHaveCount(0);

  // What is picked in the tree still goes with a message to the assistant.
  await page.evaluate(() => window.__acwMockCore?.invoke('project_open', { folder: '/projects/gearbox' }));
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_set', { target: { part: { part: 'motor_mount' } }, add: false }));
  await expect(page.getByRole('complementary', { name: 'Assistant', exact: true })).toContainText('Motor mount');
  expect(errors).toEqual([]);
});

test('the side panels resize by drag, by keys and back from the palette', async ({ page }) => {
  await open(page);
  const project = page.getByRole('complementary', { name: 'Project', exact: true });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  const width = async (panel: typeof project) => Math.round((await panel.boundingBox())!.width);
  const projectStart = await width(project);
  const assistantStart = await width(assistant);

  // Drag the project panel's edge 80 px to the right: it grows by 80.
  const projectGrip = page.getByRole('separator', { name: 'Resize the project panel' });
  const box = (await projectGrip.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 80, box.y + box.height / 2, { steps: 5 });
  await page.mouse.up();
  await expect.poll(() => width(project)).toBe(projectStart + 80);
  await expect(projectGrip).toHaveAttribute('aria-valuenow', String(projectStart + 80));

  // The assistant's edge is on its left: the right arrow narrows it.
  const assistantGrip = page.getByRole('separator', { name: 'Resize the assistant' });
  await assistantGrip.focus();
  await page.keyboard.press('ArrowLeft');
  await expect.poll(() => width(assistant)).toBe(assistantStart + 16);
  await page.keyboard.press('Shift+ArrowRight');
  await expect.poll(() => width(assistant)).toBe(assistantStart + 16 - 64);
  await page.keyboard.press('Home');
  await expect(assistantGrip).toHaveAttribute('aria-valuenow', '280');

  // A double-click puts one panel back; the palette puts every panel back.
  await projectGrip.dblclick();
  await expect.poll(() => width(project)).toBe(projectStart);
  await projectGrip.focus();
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => width(project)).toBe(projectStart + 16);
  await page.keyboard.press('Control+K');
  await page.getByRole('combobox', { name: 'Command palette' }).fill('Reset panel sizes');
  await page.keyboard.press('Enter');
  await expect.poll(() => width(project)).toBe(projectStart);
  await expect.poll(() => width(assistant)).toBe(assistantStart);
});

test('a panel never takes more than a third of the window', async ({ page }) => {
  await open(page);
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  const grip = page.getByRole('separator', { name: 'Resize the assistant' });
  const width = async () => Math.round((await assistant.boundingBox())!.width);
  const third = Math.floor(page.viewportSize()!.width / 3);

  // End goes to the room the window leaves; the separator reports what shows.
  await grip.focus();
  await page.keyboard.press('End');
  await expect.poll(width).toBe(third);
  await expect(grip).toHaveAttribute('aria-valuenow', String(third));
  await expect(grip).toHaveAttribute('aria-valuemax', String(third));
  // So the next key moves the edge at once, with no dead zone.
  await page.keyboard.press('ArrowRight');
  await expect.poll(width).toBe(third - 16);
  // A key with Ctrl belongs to the app's shortcuts, not to the separator.
  await page.keyboard.press('Control+Home');
  await expect.poll(width).toBe(third - 16);
});

test('the bottom panel resizes from its top edge', async ({ page }) => {
  await open(page);
  const list = page.getByRole('region', { name: 'Checks and history' }).getByRole('tabpanel');
  const height = async () => Math.round((await list.boundingBox())!.height);
  const start = await height();

  // Drag the top edge up by 60 px: the list grows by 60.
  const grip = page.getByRole('separator', { name: 'Resize checks and history' });
  await expect(grip).toHaveAttribute('aria-orientation', 'horizontal');
  const box = (await grip.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 - 60, { steps: 5 });
  await page.mouse.up();
  await expect.poll(height).toBe(start + 60);

  // Up grows it, down shrinks it; a double-click puts it back.
  await grip.focus();
  await page.keyboard.press('ArrowDown');
  await expect.poll(height).toBe(start + 60 - 16);
  await grip.dblclick();
  await expect.poll(height).toBe(start);

  // A minimized panel has no edge to drag.
  await page.getByRole('button', { name: 'Minimize checks and history' }).click();
  await expect(grip).toBeHidden();
});

const kept = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'panel_set').map((c) => c.args) ?? []);

test('the core hears once of a dragged edge, and of panels put back', async ({ page }) => {
  await open(page);
  const grip = page.getByRole('separator', { name: 'Resize the assistant' });
  const box = (await grip.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 - 60, box.y + box.height / 2, { steps: 12 });
  await page.mouse.up();
  await expect.poll(() => kept(page)).toEqual([{ closed: [], sizes: { assistant: 400 } }]);
  await grip.dblclick();
  await expect.poll(() => kept(page)).toEqual([
    { closed: [], sizes: { assistant: 400 } },
    { closed: [], sizes: {} },
  ]);
});

test('the window starts with the panels as large as they were left', async ({ page }) => {
  // What the core kept from the last start is there before the window asks.
  await page.addInitScript(() => {
    let mock: Window['__acwMockCore'];
    Object.defineProperty(window, '__acwMockCore', {
      get: () => mock,
      set: (made: NonNullable<Window['__acwMockCore']>) => {
        mock = made;
        // The project panel's is of a wider window: it gets what this one leaves it.
        void made.invoke('panel_set', { closed: [], sizes: { project: 540, assistant: 410, checks: 96 } });
      },
    });
  });
  await open(page);
  const third = Math.floor(page.viewportSize()!.width / 3);
  const size = (name: string) => page.getByRole('separator', { name }).getAttribute('aria-valuenow');
  await expect.poll(() => size('Resize the assistant')).toBe('410');
  expect(await size('Resize the project panel')).toBe(String(third));
  expect(await size('Resize checks and history')).toBe('96');
  // Nothing of it is sent back, and another change keeps the wider window's size.
  await page.getByRole('separator', { name: 'Resize the assistant' }).press('ArrowRight');
  await expect
    .poll(() => kept(page))
    .toEqual([
      { closed: [], sizes: { project: 540, assistant: 410, checks: 96 } },
      { closed: [], sizes: { project: 540, assistant: 394, checks: 96 } },
    ]);
});

test('the browser offers no reload on a right-click, and still copies and pastes', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const menus: boolean[] = [];
    Object.assign(window, { menus });
    // After the app's own listener, which the window has first.
    window.addEventListener('contextmenu', (event) => {
      menus.push(!event.defaultPrevented);
      event.preventDefault();
    });
  });
  const offered = () => page.evaluate(() => (window as unknown as { menus: boolean[] }).menus);
  const title = page.getByRole('complementary', { name: 'Assistant', exact: true }).getByRole('heading', { name: 'Assistant' });
  await title.click({ button: 'right' });
  await page.getByRole('contentinfo', { name: 'Status' }).click({ button: 'right' });
  await page.getByRole('main').locator('canvas').click({ button: 'right' });
  expect(await offered()).toEqual([false, false, false]);

  await page.keyboard.press('Control+K');
  await page.getByRole('combobox', { name: 'Command palette' }).click({ button: 'right' });
  await page.keyboard.press('Escape');
  await title.evaluate((heading) => document.getSelection()?.selectAllChildren(heading));
  await title.click({ button: 'right' });
  // Elsewhere the selection does not count.
  await page.getByRole('contentinfo', { name: 'Status' }).click({ button: 'right' });
  expect((await offered()).slice(3)).toEqual([true, true, false]);
});
