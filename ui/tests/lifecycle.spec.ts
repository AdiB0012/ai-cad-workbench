import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Each part's lifecycle status in the project tree (F-900, spec section
// 4.9). The mocked core derives it the way the core does, from the part's
// version, its checks and its prints; the tree only shows it.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const statuses = (page: Page) => panel(page).getByRole('region', { name: 'Parts' }).locator('.status');

async function openProject(page: Page, folder: string) {
  const opened = await open(page);
  await page.evaluate((f) => window.__acwMockCore?.pickFolder(f), folder);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(folder.split('/').pop() ?? '');
  return opened;
}

test('each part shows its lifecycle status beside its name', async ({ page }) => {
  const { errors } = await openProject(page, '/projects/workshop');
  await expect(panel(page).getByRole('region', { name: 'Parts' }).locator('.part')).toHaveText([
    'motor_mount',
    'spur_gear',
    'cover',
  ]);
  await expect(statuses(page)).toHaveText(['Modeled · 1 warning', 'Printed', 'Planned']);
  // The tooltip says what the status means, and why a part is held (AD-17).
  await expect(statuses(page).nth(1)).toHaveAttribute('title', 'A print of this version is recorded.');
  await expect(statuses(page).first()).toHaveAttribute(
    'title',
    'The geometry exists and rebuilds without errors. Check findings hold the part at Modeled until they are fixed.',
  );
  expect(errors).toEqual([]);
});

test('a geometry edit returns a printed part to Modeled, an edit elsewhere leaves it, undo brings it back', async ({
  page,
}) => {
  await openProject(page, '/projects/workshop');
  const features = panel(page).getByRole('listbox', { name: 'Features of spur_gear' });
  await features.getByRole('option', { name: /^blank/ }).click();
  const properties = panel(page).getByRole('region', { name: 'Properties' });
  const distance = properties.getByRole('textbox', { name: 'distance_mm of spur_gear.blank' });
  await distance.fill('10');
  await distance.press('Enter');
  // The gear's print is of the version before (F-903); the motor mount
  // keeps its status, as its geometry did not change.
  await expect(statuses(page)).toHaveText(['Modeled · 1 warning', 'Modeled · print outdated', 'Planned']);
  await expect(statuses(page).nth(1)).toHaveAttribute('title', /An earlier version was printed/);

  // Undo goes back to the printed version: its print counts again.
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(statuses(page).nth(1)).toHaveText('Printed');

  // base_t shapes the motor mount alone: its check finding was on the
  // version before, so it no longer counts, and the gear stays Printed.
  const base = panel(page).getByRole('list', { name: 'Parameters' }).getByRole('textbox', { name: 'Expression of base_t' });
  await base.fill('5 mm');
  await base.press('Enter');
  await expect(statuses(page)).toHaveText(['Modeled', 'Printed', 'Planned']);
});

test('parts that rebuild are Modeled until checks and prints come in', async ({ page }) => {
  await openProject(page, '/projects/gearbox');
  await expect(statuses(page)).toHaveText(['Modeled', 'Modeled']);
  await expect(statuses(page).first()).toHaveAttribute('data-status', 'modeled');
});

test('a part that does not rebuild is Planned, and says why', async ({ page }) => {
  await openProject(page, '/projects/stuck');
  await expect(statuses(page)).toHaveText(['Modeled', 'Modeled', 'Planned · does not rebuild']);
  await expect(statuses(page).nth(2)).toHaveAttribute(
    'title',
    'The part does not rebuild, so it has no geometry to build on.',
  );
});
