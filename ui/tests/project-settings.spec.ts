import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open, steps } from './app';

// The settings of the open project (spec section 7, "Settings"), with how
// fine its exports are (F-702). The core works out the sides, the pin and
// the sizes; crates/acw-app/tests/rebuild.rs has the real files.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const card = (page: Page, name: string) => settings(page).getByRole('group', { name, exact: true });
const fineness = (page: Page) => card(page, 'Export resolution');
const picture = (page: Page) => fineness(page).getByTestId('hole-edge');

const sent = (page: Page, command: CommandName) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);

async function openProject(page: Page, folder: string) {
  const opened = await open(page);
  await page.evaluate((path) => window.__acwMockCore?.pickFolder(path), folder);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(folder.split('/').pop() ?? '');
  return opened;
}

/** Opens the page from the project's own menu in the header. */
async function openSettings(page: Page) {
  await page.getByTestId('project-menu').click();
  await page.getByRole('menuitem', { name: 'Project settings' }).click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Project settings');
}

test('the page says what holds for the whole project and leads to where it changes', async ({ page }) => {
  const { errors, outside } = await openProject(page, '/projects/gearbox');
  await openSettings(page);
  const project = card(page, 'The project');
  await expect(project).toContainText('gearbox');
  await expect(project).toContainText('Millimetres');
  const target = card(page, 'What the project is made for');
  await expect(target).toContainText('Bambu Lab P1S');
  await expect(target).toContainText('0.4 mm nozzle');
  await expect(target).toContainText('Default, not calibrated');

  // The scale is one undo step (F-103).
  const scale = project.getByRole('textbox', { name: 'Scale of the project' });
  await expect(scale).toHaveValue('1');
  await scale.fill('7');
  await scale.press('Enter');
  await expect.poll(async () => (await sent(page, 'edit_call')).at(-1)).toMatchObject({ tool: 'set_scale', input: { one_to: 7 } });
  await scale.fill('0');
  await scale.press('Enter');
  await expect(project.getByRole('status')).toHaveText('A project is 1 : 0.01 to 1 : 1000.');

  // What has its own place opens there, with the settings out of the way.
  await target.getByRole('button', { name: 'Change…' }).click();
  await expect(settings(page)).toBeHidden();
  await expect(page.getByRole('dialog', { name: 'What the project is made for' })).toBeVisible();
  await page.keyboard.press('Escape');
  await openSettings(page);
  await project.getByRole('button', { name: 'Show' }).click();
  await expect(settings(page)).toBeHidden();
  await expect(panel(page).getByRole('region', { name: 'Decisions', exact: true })).toContainText('Nothing yet.');
  await openSettings(page);
  await target.getByRole('button', { name: 'Calibrate' }).click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Printers and calibration');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a resolution says what it does before it is used, as one undo step', async ({ page }) => {
  const { errors } = await openProject(page, '/projects/gearbox');
  await openSettings(page);
  const choice = (name: string) => fineness(page).getByRole('radio', { name });
  await expect(choice('Fine')).toBeChecked();
  await expect(picture(page)).toContainText(/M3 screw hole, Ø.3\.80.mm: 144 flat sides\./);
  // The sizes come a moment later, for the part the user picks.
  const coarse = fineness(page).locator('label', { hasText: 'Coarse' });
  await expect(coarse).toContainText('At most 0.10\u00a0mm off');
  await expect(coarse).toContainText('7,296 triangles');
  await expect(coarse).toContainText('3MF 104 kB, STL 365 kB');
  const parts = fineness(page).getByRole('combobox', { name: 'Sizes for' });
  await parts.selectOption('Spur gear');
  await expect.poll(async () => (await sent(page, 'export_sizes')).at(-1)).toEqual({ part: 'spur_gear' });

  // Looking at a choice sends nothing. What it does comes into view with its buttons.
  await choice('Coarse').check();
  const change = fineness(page).getByTestId('resolution-change');
  await expect(change.getByRole('button', { name: 'Use Coarse' })).toBeInViewport({ ratio: 1 });
  await expect(change).toContainText('What changing to Coarse does');
  await expect(change).toContainText(/An M3 screw hole lets a pin of Ø.3\.77.mm through, instead of Ø.3\.80.mm\./);
  await expect(change).toContainText('Round holes get a little tighter');
  await expect(picture(page)).toContainText('24 flat sides');
  await expect(picture(page).getByRole('img')).toHaveAccessibleName(/3\.80 mm wide, has 24 flat sides .* 3\.77 mm\.$/);
  await change.getByRole('button', { name: 'Keep Fine' }).click();
  await expect(change).toBeHidden();
  await expect(choice('Fine')).toBeChecked();
  expect(await sent(page, 'edit_call')).toEqual([]);

  await choice('Coarse').check();
  await change.getByRole('button', { name: 'Use Coarse' }).click();
  await expect(change).toBeHidden();
  await expect(choice('Coarse')).toBeChecked();
  await expect(coarse).toContainText('in use');
  expect(await sent(page, 'edit_call')).toMatchObject([
    { tool: 'set_export_resolution', input: { resolution: 'coarse' }, label: 'Set the export resolution to Coarse' },
  ]);
  // Finer than the one in use is wider, and only Fine is as the coupon.
  await choice('Standard').check();
  await expect(change).toContainText(/lets a pin of Ø.3\.79.mm through, instead of Ø.3\.77.mm\./);
  await expect(change).toContainText('Round holes get a little wider');
  await expect(change).not.toContainText('match the fit coupon again');
  await choice('Fine').check();
  await expect(change).toContainText('match the fit coupon again');
  await settings(page).getByRole('button', { name: 'Close settings' }).click();

  // It is a step like any other, and undo takes it back.
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText('Set the export resolution to Coarse');
  await page.getByRole('button', { name: 'Undo' }).click();
  await openSettings(page);
  await expect(choice('Fine')).toBeChecked();
  await expect(change).toBeHidden();
  expect(errors).toEqual([]);
});

test('without a project, a part or a target the page says what is missing', async ({ page }) => {
  await open(page);
  await page.keyboard.press('Control+K');
  await page.keyboard.type('this project');
  await page.keyboard.press('Enter');
  await expect(settings(page)).toContainText('No project is open.');
  await expect(fineness(page)).toBeHidden();
});

test('the page fits its dialog in German and in the dark', async ({ page }) => {
  await openProject(page, '/projects/gearbox');
  await page.keyboard.press('Control+K');
  await page.keyboard.type('Deutsch');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Control+K');
  await page.keyboard.type('dieses Projekt');
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: 'Einstellungen' });
  await dialog.getByRole('radio', { name: 'Grob' }).check();
  await expect(dialog.getByTestId('hole-edge')).toContainText(/Ein Stift bis Ø.3,77.mm passt\./);
  // Nothing is cut off at the side.
  const section = dialog.locator('section');
  expect(await section.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
});
