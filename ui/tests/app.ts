import { expect, type Locator, type Page } from '@playwright/test';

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
