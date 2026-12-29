import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// One scale for the whole project (F-103): its form, the button in the header
// and the sizes that follow it. And what the core measures of the vehicle, in
// the Checks tab (F-411). The mocked project `racer` is as large as the real
// thing, with a wheelbase of 430 mm. Which sizes can follow, and what the parts
// measure, is the core's: crates/acw-tools/tests/scale.rs and vehicle.rs.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const form = (page: Page, title: string) => project(page).locator('.layout').getByRole('group', { name: title, exact: true });
const scale = (page: Page) => form(page, 'Scale of the project');
const chip = (page: Page) => page.getByRole('banner').locator('[data-action="layout.scale"]');
/** The field of a parameter in the project's tree. */
const parameter = (page: Page, name: string) => project(page).locator('.parameter').and(project(page).getByRole('group', { name, exact: true }));
const check = (page: Page, key: string) => page.locator(`[data-check="${key}"]`);
const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: unknown; label: string }) ?? []);
const last = async (page: Page) => (await sent(page)).at(-1);

async function assemble(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('racer');
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  return opened;
}

/** Sets the scale to 1 : `to` through its form, with what is ticked there. */
async function setScale(page: Page, to: string) {
  await scale(page).getByLabel('Scale', { exact: true }).fill(to);
  await scale(page).getByRole('button', { name: 'Apply' }).click();
  await expect(scale(page)).toHaveCount(0);
}

test('another scale lists what it changes before it is one undo step (F-103)', async ({ page }) => {
  const { errors, outside } = await assemble(page);
  // As large as the real thing, the header says nothing of it. The sizes are perhaps the model's already, so none is ticked.
  await expect(chip(page)).toHaveCount(0);
  await project(page).locator('[data-scale]').getByRole('button', { name: /^Scale of the project/ }).click();
  await expect(scale(page).getByRole('checkbox', { name: /^wheelbase/ })).not.toBeChecked();
  await expect(scale(page).getByRole('button', { name: 'Apply' })).toBeDisabled();
  await scale(page).getByLabel('Scale', { exact: true }).fill('0');
  await expect(scale(page)).toContainText('A project is 1 : 0.01 to 1 : 1000.');
  await expect(scale(page).getByRole('button', { name: 'Apply' })).toBeDisabled();
  await scale(page).getByLabel('Scale', { exact: true }).fill('7');
  await expect(scale(page)).toContainText('No size of the model changes.');
  await setScale(page, '7');
  expect(await last(page)).toMatchObject({ tool: 'set_scale', input: { one_to: 7 }, label: "Set the project's scale to 1 : 7" });
  await expect(project(page)).toContainText('430.00 mm');

  // From then on the vehicle's own measures are ticked, and each says what it becomes.
  await page.setViewportSize({ width: 1280, height: 640 });
  await expect(chip(page)).toHaveText('1:7');
  await chip(page).click();
  const names = ['ride_height', 'track_width', 'wheelbase'];
  for (const name of names) await expect(scale(page).getByRole('checkbox', { name: new RegExp(`^${name}`) })).toBeChecked();
  await expect(scale(page)).toContainText('Walls, holes, joints, screws and bought parts keep their real size.');
  await scale(page).getByLabel('Scale', { exact: true }).fill('8');
  await expect(scale(page).getByRole('list', { name: 'What changes from 1 : 7 to 1 : 8' }).getByRole('listitem')).toHaveText([
    /ride_height\s*20\.00 → 17\.50 mm/,
    /track_width\s*200\.00 → 175\.00 mm/,
    /wheelbase\s*430\.00 → 376\.25 mm/,
  ]);
  await expect(scale(page)).toContainText('Moves Chassis, Nose, Wheel (wheel_fl');
  // However long the list is, the scale and Apply are both in sight.
  await expect(scale(page).getByLabel('Scale', { exact: true })).toBeInViewport({ ratio: 1 });
  await expect(scale(page).getByRole('button', { name: 'Apply' })).toBeInViewport({ ratio: 1 });
  expect(await sent(page)).toHaveLength(1);
  await scale(page).getByRole('button', { name: 'Apply' }).click();
  await expect(chip(page)).toHaveText('1:8');
  expect(await last(page)).toMatchObject({ tool: 'set_scale', input: { one_to: 8, follow: names } });
  await expect(project(page).locator('[data-layout-parameter="wheelbase"]')).toContainText('376.25 mm');

  // One undo takes all of it back, the ticks included.
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(chip(page)).toHaveText('1:7');
  await expect(project(page).locator('[data-layout-parameter="wheelbase"]')).toContainText('430.00 mm');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a size is typed as large as on the real thing, and shows both (F-103)', async ({ page }) => {
  const { errors } = await assemble(page);
  await project(page).getByRole('button', { name: /^Project tree/ }).click();
  // In a project of full size there is nothing to follow.
  await expect(parameter(page, 'wheelbase')).toBeVisible();
  await expect(parameter(page, 'wheelbase').getByRole('checkbox')).toHaveCount(0);
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox').fill('scale of the project');
  await page.keyboard.press('Enter');
  await setScale(page, '7');

  // It follows from now on at the size it has.
  const wheelbase = parameter(page, 'wheelbase');
  await wheelbase.getByRole('checkbox', { name: 'Follows the scale' }).check();
  expect(await last(page)).toMatchObject({ tool: 'set_scale', input: { one_to: 7, follow: ['wheelbase'] }, label: 'Let wheelbase follow the scale' });
  const field = wheelbase.getByRole('textbox', { name: 'Full size of wheelbase' });
  await expect(field).toHaveValue('3010 mm');
  await expect(wheelbase).toContainText('430.00 mm');
  await expect(wheelbase).toContainText('3010.00 mm at full size');
  // The core does the division.
  await field.fill('3400');
  await field.press('Enter');
  expect(await last(page)).toMatchObject({ tool: 'set_parameter', input: { name: 'wheelbase', value: '3400 mm / scale' } });
  await expect(field).toHaveValue('3400 mm');
  await expect(wheelbase).toContainText('485.71 mm');
  await field.fill('3000 mm + 400 mm');
  await field.press('Enter');
  expect(await last(page)).toMatchObject({ input: { value: '(3000 mm + 400 mm) / scale' } });

  // The form of the layout takes the same size.
  await project(page).locator('[data-layout-parameter="wheelbase"]').getByRole('button').click();
  const card = form(page, 'wheelbase');
  await expect(card.getByLabel('Full size')).toHaveValue('3000 mm + 400 mm');
  await expect(card).toContainText('485.71 mm in the model');
  await card.getByLabel('Follows the scale').uncheck();
  await expect(card.getByLabel('Value')).toHaveValue('(3000 mm + 400 mm) / 7');
  await card.getByLabel('Follows the scale').check();
  await card.getByLabel('Full size').fill('3500');
  await card.getByRole('button', { name: 'Apply' }).click();
  await expect(card).toHaveCount(0);
  expect(await last(page)).toMatchObject({ tool: 'set_parameter', input: { value: '3500 mm / scale' } });

  // The size stays where it is once it no longer follows.
  await wheelbase.getByRole('checkbox', { name: 'Follows the scale' }).uncheck();
  expect(await last(page)).toMatchObject({ tool: 'set_parameter', input: { value: '3500 mm / 7' } });
  await expect(wheelbase).toContainText('500.00 mm');
  await expect(wheelbase).not.toContainText('at full size');
  expect(errors).toEqual([]);
});

test('the Checks tab says what the wheels and the ground clearance measure, and by how much one is off (F-411)', async ({ page }) => {
  const { errors } = await assemble(page);
  await expect(check(page, 'wheelbase')).toHaveText(/Wheelbase\s*430\.00 mm between the wheels, as wheelbase says\s*Pass/);
  await expect(check(page, 'front_track')).toHaveAttribute('data-status', 'pass');
  await expect(check(page, 'rear_track')).toHaveAttribute('data-status', 'pass');
  await expect(check(page, 'ground_clearance')).toHaveText(/Ground clearance\s*20\.00 mm to the ground, and ride_height asks for at least 20\.00 mm\s*Pass/);
  await page.evaluate(() => window.__acwMockCore!.measured({ wheelbase: 'checking', ground_clearance: { mm: 14.5, places: ['chassis'] } }));
  await expect(check(page, 'wheelbase')).toContainText('Measured as soon as the parts are rebuilt…');
  const low = check(page, 'ground_clearance');
  await expect(low).toHaveAttribute('data-status', 'warn');
  await expect(low).toContainText('5.50 mm too low: Chassis is 14.50 mm above the ground, and ride_height asks for at least 20.00 mm');
  // Outside Assemble mode a row stands there only while something is off, and leads back.
  await page.keyboard.press('Control+1');
  await expect(check(page, 'rear_track')).toHaveCount(0);
  await low.getByRole('button', { name: 'Change…' }).click();
  await expect(form(page, 'Chassis')).toBeVisible();
  expect(errors).toEqual([]);
});
