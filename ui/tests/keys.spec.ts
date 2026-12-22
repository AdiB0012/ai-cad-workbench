import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// API keys (F-306): Settings, AI providers saves each provider's key in the
// OS keychain, in the provider's card. The window sends a key once and
// never shows or keeps it.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const KEY = 'sk-ant-api03-Zq8xT4mK2pL9vR7nW3yB6cD1fG5hJ0sA';

async function providers(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'AI providers' }).click();
  // The cards whose provider takes a key.
  return settings(page).getByRole('group').filter({ has: page.getByLabel(/^API key for /) });
}

test('a key is saved to the keychain and removed again, and the window never shows it', async ({ page }) => {
  const { errors, outside } = await open(page);
  const rows = await providers(page);
  await expect(rows).toHaveCount(2);
  const anthropic = rows.filter({ hasText: 'Claude with an API key' });
  await expect(anthropic).toContainText('No key');
  await expect(rows.filter({ hasText: 'Local model or other server' })).toContainText('No key');
  await expect(settings(page)).toContainText('never in a file or a log');

  const field = anthropic.getByLabel('API key for Anthropic');
  await expect(field).toHaveAttribute('type', 'password');
  const save = anthropic.getByRole('button', { name: 'Save', exact: true });
  const remove = anthropic.getByRole('button', { name: 'Remove' });
  await expect(save).toBeDisabled();
  await expect(remove).toBeDisabled();

  await field.fill(KEY);
  await field.press('Enter');
  await expect(anthropic).toContainText('Key saved');
  // The field empties once the key is sent; the page holds no copy.
  await expect(field).toHaveValue('');
  await expect(remove).toBeEnabled();
  const sent = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command.startsWith('keys_')).map((c) => c.args),
  );
  expect(sent).toEqual([{ provider: 'anthropic', key: KEY }]);
  expect(await page.content()).not.toContain(KEY);

  await remove.click();
  await expect(anthropic).toContainText('No key');
  await expect(remove).toBeDisabled();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a locked keychain says so in the settings', async ({ page }) => {
  await open(page);
  await page.evaluate(() =>
    window.__acwMockCore?.failKeychain({ code: 'keychain_locked', detail: 'the keychain is locked: no' }),
  );
  const rows = await providers(page);
  const field = rows.filter({ hasText: 'Local model or other server' }).getByLabel('API key for OpenAI-compatible');
  await field.fill('qwertzuiop9876543210mnbvcxylkjhg');
  await rows.filter({ hasText: 'Local model or other server' }).getByRole('button', { name: 'Save', exact: true }).click();
  await expect(settings(page).getByRole('alert')).toContainText('The system keychain is locked');
  await expect(settings(page).getByRole('alert')).toContainText('The key was not changed.');
  await expect(rows.filter({ hasText: 'Local model or other server' })).toContainText('No key');
  // The key was not saved, so it stays in the field to try again.
  await expect(field).toHaveValue('qwertzuiop9876543210mnbvcxylkjhg');
  await page.evaluate(() => window.__acwMockCore?.failKeychain(null));
  await rows.filter({ hasText: 'Local model or other server' }).getByRole('button', { name: 'Save', exact: true }).click();
  await expect(rows.filter({ hasText: 'Local model or other server' })).toContainText('Key saved');
  await expect(field).toHaveValue('');
  await expect(settings(page).getByRole('alert')).toHaveCount(0);
});

test('the command palette removes a saved key', async ({ page }) => {
  await open(page);
  const rows = await providers(page);
  const anthropic = rows.filter({ hasText: 'Claude with an API key' });
  await anthropic.getByLabel('API key for Anthropic').fill(KEY);
  await anthropic.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(anthropic).toContainText('Key saved');
  await page.keyboard.press('Escape');
  await expect(settings(page)).toBeHidden();
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox', { name: 'Command palette' }).fill('Remove the Anthropic key');
  await page.keyboard.press('Enter');
  await expect(palette).toBeHidden();
  await expect((await providers(page)).filter({ hasText: 'Claude with an API key' })).toContainText('No key');
});
