import { expect, test, type Page } from '@playwright/test';
import { open, viewPicture } from './app';

// Command palette, keyboard shortcuts and the settings dialog (spec section
// 7, key interactions and settings; NF-05, NF-20).

const palette = (page: Page) => page.getByRole('dialog', { name: 'Command palette' });
const search = (page: Page) => palette(page).getByRole('combobox', { name: 'Command palette' });
const options = (page: Page) => palette(page).getByRole('option');
const titles = (page: Page) => options(page).locator('.title');
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });

test('Ctrl+K opens the palette; typing filters and Enter runs the command', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  const { errors } = await open(page);

  await page.keyboard.press('Control+K');
  await expect(palette(page)).toBeVisible();
  await expect(search(page)).toBeFocused();
  expect(await options(page).count()).toBeGreaterThan(10);

  await page.keyboard.type('dark');
  await expect(titles(page)).toHaveText(['Dark theme']);
  await expect(search(page)).toHaveAttribute('aria-activedescendant', 'palette-theme.dark');
  await page.keyboard.press('Enter');

  await expect(palette(page)).toBeHidden();
  await expect(page.locator('.app')).toHaveAttribute('data-theme', 'dark');
  expect(errors).toEqual([]);
});

test('arrow keys pick a command, and a disabled one does not run', async ({ page }) => {
  await open(page);
  await page.keyboard.press('Control+K');
  await page.keyboard.type('switch mode');
  await expect(titles(page)).toHaveText(['Switch to Analyze mode', 'Switch to Assemble mode', 'Switch to Design mode', 'Switch to Print prep mode']);
  await expect(options(page).nth(3).locator('kbd')).toHaveText(['Ctrl', '3']);
  await expect(options(page).nth(0)).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await expect(options(page).nth(3)).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Enter');
  await expect(palette(page)).toBeHidden();
  await expect(page.getByRole('button', { name: 'Print prep' })).toHaveAttribute('aria-pressed', 'true');

  await page.keyboard.press('Control+K');
  await search(page).fill('undo');
  const undo = options(page).filter({ hasText: 'Undo' });
  await expect(undo).toHaveAttribute('aria-disabled', 'true');
  await expect(undo).toContainText('not available now');
  // Playwright itself will not click a disabled option; force it, so the
  // palette's own guard is what keeps the command from running.
  await undo.click({ force: true });
  await page.keyboard.press('Enter');
  await expect(palette(page)).toBeVisible();

  await search(page).fill('no such command');
  await expect(options(page)).toHaveCount(0);
  await expect(palette(page).getByRole('status')).toHaveText('Nothing matches.');
});

test('the palette closes on Escape, on Ctrl+K and beside it, and gives the focus back', async ({ page }) => {
  await open(page);
  const toggle = page.getByRole('button', { name: 'Show or hide the project panel' });
  await toggle.focus();

  await page.keyboard.press('Control+K');
  await expect(palette(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(palette(page)).toBeHidden();
  await expect(toggle).toBeFocused();

  await page.keyboard.press('Control+K');
  await expect(palette(page)).toBeVisible();
  await page.keyboard.press('Control+K');
  await expect(palette(page)).toBeHidden();

  // A text selection dragged out of the box ends on the backdrop, but the
  // press started inside: the palette stays.
  await page.keyboard.press('Control+K');
  await page.keyboard.type('selection');
  const field = await search(page).boundingBox();
  if (!field) throw new Error('the search field has no box');
  await page.mouse.move(field.x + 20, field.y + field.height / 2);
  await page.mouse.down();
  await page.mouse.move(5, 5, { steps: 5 });
  await page.mouse.up();
  await expect(palette(page)).toBeVisible();

  await page.mouse.click(5, 5);
  await expect(palette(page)).toBeHidden();
  await expect(page.getByRole('complementary', { name: 'Project', exact: true })).toBeVisible();
});

test('every button is in the palette (NF-20)', async ({ page }) => {
  await open(page);
  const actionsOf = (selector: string) =>
    page.locator(selector).evaluateAll((nodes) => nodes.map((n) => n.getAttribute('data-action') ?? ''));

  const buttons = new Set(await actionsOf('button[data-action]'));
  // Each mode can show its own buttons.
  for (const mode of ['Print prep', 'Design']) {
    await page.getByRole('button', { name: mode, exact: true }).click();
    for (const action of await actionsOf('button[data-action]')) buttons.add(action);
  }
  await page.keyboard.press('Control+,');
  await expect(settings(page)).toBeVisible();
  for (const action of await actionsOf('dialog button[data-action]')) buttons.add(action);
  await page.keyboard.press('Escape');

  await page.keyboard.press('Control+K');
  const listed = new Set(
    await options(page).evaluateAll((nodes) => nodes.map((n) => n.getAttribute('data-action-id') ?? '')),
  );
  // Buttons that only make sense where they are: the dialog's own close
  // button, the search field, which opens the palette itself, and the status
  // bar's language toggle (the palette lists each language by its name).
  const notListed = new Set(['settings.close', 'palette.toggle', 'language.toggle']);
  for (const action of buttons) {
    expect(listed.has(action) || notListed.has(action), action).toBe(true);
  }
  expect(listed.has('viewport.fit')).toBe(true);
});

test('shortcuts run actions in the window, and stop while a dialog is open', async ({ page }) => {
  await open(page);
  const project = page.getByRole('complementary', { name: 'Project', exact: true });

  await page.keyboard.press('Control+B');
  await expect(project).toBeHidden();
  await page.keyboard.press('Control+B');
  await expect(project).toBeVisible();

  await page.keyboard.press('Control+3');
  await expect(page.getByRole('button', { name: 'Print prep' })).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Control+1');
  await expect(page.getByRole('button', { name: 'Design' })).toHaveAttribute('aria-pressed', 'true');

  await page.keyboard.press('Control+J');
  await expect(page.getByText('No checks have run yet.')).toBeHidden();
  await page.keyboard.press('Control+J');
  await expect(page.getByText('No checks have run yet.')).toBeVisible();

  await page.keyboard.press('Control+,');
  await expect(settings(page)).toBeVisible();
  await page.keyboard.press('Control+B');
  await page.keyboard.press('Control+K');
  await expect(palette(page)).toBeHidden();
  await page.keyboard.press('Escape');
  await expect(settings(page)).toBeHidden();
  await expect(project).toBeVisible();
});

test('F fits the view again from where it looks, and 0 goes back to iso (F-109)', async ({ page }) => {
  await open(page);
  const canvas = page.locator('canvas');
  await expect(page.getByRole('button', { name: 'Fit view' })).toBeVisible();
  const fitted = await viewPicture(canvas);
  const shows = async (picture: Buffer) => (await viewPicture(canvas)).equals(picture);

  // After a zoom, F brings the same picture back.
  const box = await canvas.boundingBox();
  if (!box) throw new Error('the canvas has no box');
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, 400);
  await expect.poll(() => shows(fitted)).toBe(false);
  await page.keyboard.press('f');
  await expect.poll(() => shows(fitted)).toBe(true);

  // After an orbit, F keeps the way the user turned the view, however far they zoom.
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 160, box.y + box.height / 2 + 40, { steps: 8 });
  await page.mouse.up();
  await expect.poll(() => shows(fitted)).toBe(false);
  await page.keyboard.press('f');
  const turned = await viewPicture(canvas);
  expect(turned.equals(fitted)).toBe(false);
  await page.mouse.wheel(0, 400);
  await expect.poll(() => shows(turned)).toBe(false);
  await page.keyboard.press('f');
  await expect.poll(() => shows(turned)).toBe(true);

  await page.keyboard.press('0');
  await expect.poll(() => shows(fitted)).toBe(true);
});

test('buttons name their shortcut', async ({ page }) => {
  await open(page);
  const undo = page.getByRole('button', { name: 'Undo' });
  await expect(undo).toHaveAttribute('title', 'Undo (Ctrl+Z)');
  await expect(undo).toHaveAttribute('aria-keyshortcuts', 'Control+Z');
  await expect(page.getByRole('button', { name: 'Print prep' })).toHaveAttribute(
    'title',
    'Switch to Print prep mode (Ctrl+3)',
  );
});

test('settings show the section of the project and the six of the app', async ({ page }) => {
  const { errors } = await open(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const dialog = settings(page);
  await expect(dialog).toBeVisible();

  const sections = dialog.getByRole('navigation', { name: 'Settings sections' }).getByRole('button');
  await expect(sections).toHaveText([
    'Project settings',
    'General',
    'AI providers',
    'Printers and calibration',
    'Materials',
    'Other programs',
    'Privacy',
  ]);
  await expect(sections.nth(1)).toHaveAttribute('aria-pressed', 'true');
  await expect(dialog.getByRole('heading', { level: 3 })).toHaveText('General');
  await expect(dialog.getByRole('group', { name: 'Theme' })).toBeVisible();

  await sections.nth(2).click();
  await expect(dialog.getByRole('heading', { level: 3 })).toHaveText('AI providers');
  // One card for each way to reach a model (F-300, F-313), then the test
  // of a model (F-312), the limits of each request (F-209) and the
  // pictures of a build (F-206).
  await expect(dialog.getByRole('heading', { level: 4 })).toHaveText([
    'Claude with your plan',
    'Claude with an API key',
    'Local model or other server',
    'How good is your model?',
    'Limits per request',
    'Pictures of the result',
  ]);

  await sections.nth(6).click();
  await expect(sections.nth(6)).toHaveAttribute('aria-pressed', 'true');
  await expect(dialog.getByRole('heading', { level: 3 })).toHaveText('Privacy');
  await expect(dialog.getByRole('button', { name: 'Local-only mode' })).toHaveAttribute('aria-pressed', 'false');
  await expect(dialog).toContainText('Connections in this session');

  // The window behind a modal dialog takes no clicks.
  const behind = page.getByRole('button', { name: 'Show or hide the project panel' });
  await expect(behind.click({ trial: true, timeout: 500 })).rejects.toThrow();

  await dialog.getByRole('button', { name: 'Close settings' }).click();
  await expect(dialog).toBeHidden();

  // The palette opens the settings at a section.
  await page.keyboard.press('Control+K');
  await page.keyboard.type('materials');
  await page.keyboard.press('Enter');
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Materials');
  expect(errors).toEqual([]);
});

test('Ctrl+A marks what a field holds, and nothing of the window outside one', async ({ page }) => {
  await open(page);
  const marked = () => page.evaluate(() => document.getSelection()?.toString() ?? '');
  await page.locator('body').click({ position: { x: 5, y: 300 } });
  await page.keyboard.press('Control+A');
  expect(await marked()).toBe('');
  await page.keyboard.press('Control+K');
  await page.keyboard.type('fillet');
  await page.keyboard.press('Control+A');
  await page.keyboard.type('x');
  await expect(page.locator('dialog input')).toHaveValue('x');
});

test('the palette answers a key press within 100 ms (NF-05)', async ({ page }) => {
  await open(page);
  // Measured in the page, from the key event to the frame that shows the
  // palette, so the test runner's own delay does not count.
  const elapsed = await page.evaluate(
    () =>
      new Promise<number>((resolve) => {
        const start = performance.now();
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));
        const check = () => {
          if (document.querySelector('dialog[open]')) {
            resolve(performance.now() - start);
          } else {
            requestAnimationFrame(check);
          }
        };
        requestAnimationFrame(check);
      }),
  );
  console.log(`palette opened in ${elapsed.toFixed(1)} ms`);
  expect(elapsed).toBeLessThan(100);
});
