import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Exporting a part (F-702): the menu in the part's row of the project tree,
// or the palette, asks the core for a format. The core names the file.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const menu = (page: Page) => page.getByRole('menu', { name: 'Export motor_mount' });
const trigger = (page: Page) => panel(page).getByRole('button', { name: 'Export motor_mount' });

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  return opened;
}

function exports(page: Page) {
  return page.evaluate(
    () => window.__acwMockCore?.calls.filter((call) => call.command === 'export_call').map((call) => call.args) ?? [],
  );
}

test('the menu exports the part and the row names the file', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await trigger(page).click();
  await expect(menu(page).getByRole('menuitem')).toHaveText([/^3MF/, /^STEP/, /^STL/]);
  // The whole menu is in the window, over the panel's edge if need be.
  const box = await menu(page).boundingBox();
  const size = page.viewportSize();
  if (!box || !size) throw new Error('the menu has no box');
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(size.width);
  await menu(page).getByRole('menuitem', { name: 'STEP' }).click();
  await expect(menu(page)).toBeHidden();
  const said = panel(page).getByText(/^Saved exports\/motor_mount-[0-9a-f]{8}\.step \(48 kB\)$/);
  await expect(said).toBeVisible();
  expect(await exports(page)).toEqual([
    { tool: 'export', input: { part: 'motor_mount', format: 'step' }, label: 'Export motor_mount as STEP' },
  ]);
  // Exporting is no edit: nothing to undo comes of it.
  await expect(page.getByRole('button', { name: 'Redo' })).toBeDisabled();
  // Once the model changes, the file is an earlier version: the line goes.
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(said).toBeHidden();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the keyboard works the menu, and Escape gives the focus back', async ({ page }) => {
  await openGearbox(page);
  await trigger(page).focus();
  await page.keyboard.press('Enter');
  await expect(menu(page).getByRole('menuitem', { name: '3MF' })).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(menu(page).getByRole('menuitem', { name: 'STL' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toBeFocused();
  await expect(trigger(page)).toHaveAttribute('aria-expanded', 'false');
  expect(await exports(page)).toEqual([]);
  // A click elsewhere closes it too.
  await trigger(page).click();
  await page.getByRole('banner').click({ position: { x: 5, y: 5 } });
  await expect(menu(page)).toBeHidden();
});

test('the palette exports without the menu', async ({ page }) => {
  await openGearbox(page);
  await page.keyboard.press('Control+k');
  await page.keyboard.type('motor_mount as 3MF');
  await page.keyboard.press('Enter');
  await expect(panel(page).getByText(/^Saved exports\/motor_mount-.*\.3mf/)).toBeVisible();
});

test('the palette opens the menu with the focus in it', async ({ page }) => {
  await openGearbox(page);
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Export motor_mount');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.locator('[data-action-id="export.menu.motor_mount"]').click();
  await expect(menu(page).getByRole('menuitem', { name: '3MF' })).toBeFocused();
});
