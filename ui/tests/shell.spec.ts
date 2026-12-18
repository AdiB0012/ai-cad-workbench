import { expect, test, type Page } from '@playwright/test';

// The app shell against the mocked core (docs/architecture.md, "Tests").

async function open(page: Page) {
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

test('R1 shows the Design and Print prep modes', async ({ page }) => {
  await open(page);
  const modes = page.getByRole('navigation', { name: 'Mode' }).getByRole('button');
  await expect(modes).toHaveText(['Design', 'Print prep']);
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

test('theme switches between light and dark', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await open(page);
  const app = page.locator('.app');
  await expect(app).toHaveAttribute('data-theme', 'light');
  await page.getByRole('button', { name: 'Switch to dark theme' }).click();
  await expect(app).toHaveAttribute('data-theme', 'dark');
  await expect(app).toHaveCSS('background-color', 'rgb(12, 12, 13)');
  await page.getByRole('button', { name: 'Switch to light theme' }).click();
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
  await open(page);
  await expect(page.getByRole('alert')).toHaveText(/needs WebGL 2/);
  await expect(page.getByRole('button', { name: 'Fit view' })).toHaveCount(0);
});
