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
    'Motor mount Modeled · 1 warning',
    'Spur gear Printed',
    'Cover Planned',
  ]);
  await expect(statuses(page)).toHaveText(['Modeled · 1 warning', 'Printed', 'Planned']);
  // The tooltip says what the status means, and why a part is held (AD-17).
  await expect(statuses(page).nth(1)).toHaveAttribute('title', 'A print of this version is recorded.');
  await expect(statuses(page).first()).toHaveAttribute(
    'title',
    'The geometry exists and rebuilds without errors. Check findings hold the part at Modeled until you fix them, accept a warning, or say that you print the part with the supports that hold them.',
  );
  expect(errors).toEqual([]);
});

test('a geometry edit outdates a print, an edit elsewhere leaves it, undo brings it back', async ({ page }) => {
  await openProject(page, '/projects/workshop');
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click();
  const features = panel(page).getByRole('listbox', { name: 'Features of Spur gear' });
  await features.getByRole('option', { name: /^Blank/ }).click();
  const properties = panel(page).getByRole('region', { name: 'Properties' });
  const distance = properties.getByRole('textbox', { name: 'Distance (mm) of Spur gear · Blank' });
  await distance.fill('10');
  await distance.press('Enter');
  // The gear's print is of the version before (F-903). Its checks pass, so
  // it is back at Checked. The motor mount keeps its status, as its
  // geometry did not change.
  await expect(statuses(page)).toHaveText(['Modeled · 1 warning', 'Checked · print outdated', 'Planned']);
  await expect(statuses(page).nth(1)).toHaveAttribute('title', /An earlier version was printed/);

  // Undo goes back to the printed version: its print counts again.
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(statuses(page).nth(1)).toHaveText('Printed');

  // base_t shapes the motor mount alone: the gear stays Printed.
  const base = panel(page).getByRole('list', { name: 'Parameters' }).getByRole('textbox', { name: 'Expression of base_t' });
  await base.fill('5 mm');
  await base.press('Enter');
  await expect(statuses(page)).toHaveText(['Modeled · 1 warning', 'Printed', 'Planned']);
});

test('passing checks make a part Checked, its slicer file Print-ready, and a finding holds it', async ({ page }) => {
  const { errors } = await openProject(page, '/projects/gearbox');
  await expect(statuses(page)).toHaveText(['Checked', 'Checked']);
  await expect(statuses(page).first()).toHaveAttribute('data-status', 'checked');

  // F-509: a file for the slicer holds this version of the motor mount.
  await panel(page).getByRole('button', { name: 'Export Motor mount' }).click();
  await page.getByRole('menu', { name: 'Export Motor mount' }).getByRole('menuitem', { name: /^For the slicer/ }).click();
  await expect(statuses(page)).toHaveText(['Print-ready', 'Checked']);
  await expect(statuses(page).first()).toHaveAttribute('title', 'Checked, and placed in a 3MF for the slicer.');
  // The status stays beside the part's name, and the lines that name the
  // file keep the panel's whole width.
  const status = await statuses(page).first().boundingBox();
  const name = await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).boundingBox();
  const saved = await panel(page).getByText(/^Saved exports\/Motor mount-/).boundingBox();
  const parts = await panel(page).getByRole('region', { name: 'Parts' }).boundingBox();
  if (!status || !name || !saved || !parts) throw new Error('a box is missing');
  expect(Math.abs(status.y + status.height / 2 - (name.y + name.height / 2))).toBeLessThan(4);
  expect(saved.width).toBeGreaterThan(parts.width * 0.8);
  // A click on the status is a click beside the menu: it closes.
  await panel(page).getByRole('button', { name: 'Export Motor mount' }).click();
  await expect(page.getByRole('menu', { name: 'Export Motor mount' })).toBeVisible();
  await statuses(page).first().click();
  await expect(page.getByRole('menu', { name: 'Export Motor mount' })).toBeHidden();

  // A geometry edit makes the file an earlier version's; undo brings it back.
  const base = panel(page).getByRole('list', { name: 'Parameters' }).getByRole('textbox', { name: 'Expression of base_t' });
  await base.fill('5 mm');
  await base.press('Enter');
  await expect(statuses(page)).toHaveText(['Checked', 'Checked']);
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(statuses(page)).toHaveText(['Print-ready', 'Checked']);

  // A check finding holds the gear at Modeled as a warning (AD-17).
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('spur_gear', [
      { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['blank.end'] },
    ]),
  );
  await expect(statuses(page)).toHaveText(['Print-ready', 'Modeled · 1 warning']);
  expect(errors).toEqual([]);
});

test("a project's check findings stay with it when another opens", async ({ page }) => {
  await openProject(page, '/projects/workshop');
  await expect(statuses(page).first()).toHaveText('Modeled · 1 warning');
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Open project');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('banner')).toContainText('gearbox');
  await expect(statuses(page)).toHaveText(['Checked', 'Checked']);
});

test('a part that does not rebuild is Planned, and says why', async ({ page }) => {
  await openProject(page, '/projects/stuck');
  await expect(statuses(page)).toHaveText(['Checked', 'Checked', 'Planned · does not rebuild']);
  await expect(statuses(page).nth(2)).toHaveAttribute(
    'title',
    'The part does not rebuild, so it has no geometry to build on.',
  );
});
