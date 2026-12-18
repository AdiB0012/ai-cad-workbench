import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Local-only mode and the connection log (F-304, NF-17): a switch in
// Settings, Privacy, and an indicator in the status bar while it is on.

const status = (page: Page) => page.getByRole('contentinfo', { name: 'Status' });
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });

test('local-only mode is switched in the privacy settings and shows in the status bar', async ({ page }) => {
  const { errors, outside } = await open(page);
  await expect(status(page)).not.toContainText('Local only');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Privacy' }).click();
  const toggle = settings(page).getByRole('button', { name: 'Local-only mode' });
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(settings(page)).toContainText('No connection was asked for in this session.');
  await expect(settings(page)).toContainText('a packet capture checks them');

  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  const sent = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'privacy_set_local_only').map((c) => c.args),
  );
  expect(sent).toEqual([{ on: true }]);
  await page.keyboard.press('Escape');
  await expect(settings(page)).toBeHidden();

  // The indicator stays in view and opens the privacy settings.
  const indicator = status(page).getByRole('button', { name: 'Local only' });
  await expect(indicator).toBeVisible();
  await indicator.click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Privacy');
  await settings(page).getByRole('button', { name: 'Local-only mode' }).click();
  await page.keyboard.press('Escape');
  await expect(status(page)).not.toContainText('Local only');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the connection log lists each connection, sent or refused (NF-17)', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const mock = window.__acwMockCore;
    mock?.logConnection({
      at: '2026-12-18T20:00:00Z',
      purpose: 'model: Mock model',
      host: '127.0.0.1',
      port: 11434,
      allowed: true,
      local_only: true,
    });
    mock?.logConnection({
      at: '2026-12-18T20:00:05Z',
      purpose: 'model: Mock model',
      host: 'api.example.com',
      port: 443,
      allowed: false,
      local_only: true,
    });
  });
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Privacy' }).click();
  const rows = settings(page).getByRole('table', { name: 'Connections in this session' }).getByRole('row');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(1)).toHaveText(/2026-12-18T20:00:00Z\s*127\.0\.0\.1:11434\s*model: Mock model\s*Local only\s*Sent/);
  await expect(rows.nth(2)).toHaveText(/api\.example\.com:443\s*model: Mock model\s*Local only\s*Refused/);
  await expect(settings(page).getByText('Older connections not shown')).toHaveCount(0);
  await page.evaluate(() => window.__acwMockCore?.dropConnections(4));
  await expect(settings(page).getByText('Older connections not shown: 4')).toBeVisible();
});
