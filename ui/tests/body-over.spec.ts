import { expect, test, type Page } from '@playwright/test';
import type { CommandName, EditCall, PickedFile } from '../src/lib/core/types';
import { open } from './app';

// A smooth body of the user's own over an imported model (F-704, F-101;
// docs/architecture.md, "Files brought in"): asked for at the model, shown
// before it is added, and one undo step. The mocked core knows the model as a
// box; the real one is asked in crates/acw-app/tests/imported_files.rs.

/** The motor of the mock (`mock-imports.ts`), 28 x 28 x 38 mm. */
const MOTOR: PickedFile = {
  file: '4c13b192e9de9955e5f04619261cccd9a6e08049841d82848c9001b374e4111b.step',
  name: 'motor.step',
  bytes: 28_079,
  size_px: null,
  model: { size_mm: [28, 28, 38], solids: 1, faces: 14, triangles: 1_204 },
  drawing: null,
  restored: false,
};

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const form = (page: Page) => page.getByRole('dialog', { name: 'Build a body over a model' });
const file = (page: Page) => panel(page).getByRole('list', { name: 'Imported files' }).locator('li[data-file="motor.step"]');
const feature = (page: Page, id: string) => page.locator(`[data-feature="reference.${id}"]`);
const press = (page: Page, name: string) => form(page).getByRole('button', { name, exact: true }).click();
const sent = (page: Page, command: CommandName) => page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);

/** A project with the motor in a part of its own. */
async function start(page: Page) {
  const opened = await open(page);
  await page.evaluate((picked) => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder('/projects/gearbox');
    window.__acwMockCore?.pickImport(picked);
  }, MOTOR);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Import', exact: true }).click();
  await page.getByRole('dialog', { name: 'Import a model', exact: true }).getByRole('button', { name: 'Add' }).click();
  await expect(file(page)).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '3');
  return opened;
}

test('a hollow body is laid over an imported model, seen first and added in one undo step (F-704)', async ({ page }) => {
  const { errors } = await start(page);
  await file(page).getByRole('button', { name: 'Build a body over it…' }).click();
  await expect(form(page)).toContainText('The app measures Reference');
  // Hollow, flat where the model stands, and open there.
  await expect(form(page).getByLabel('Wall thickness')).toBeFocused();
  await expect(form(page).getByLabel('Wall thickness')).toHaveValue('1.6');
  await expect(form(page).getByLabel('Flat at Z')).toHaveValue('0');
  await expect(form(page).getByRole('checkbox', { name: 'Underneath' })).toBeChecked();

  // The model takes a while to measure, so nothing is asked until the user does.
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  const before = (await sent(page, 'edit_calls_preview')).length;
  await press(page, 'Preview');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(form(page)).toContainText('Runs along X from -14 to 14 mm, through 3 sections.');
  await expect(form(page)).toContainText('Mostly 0.4 mm from the model');
  expect((await sent(page, 'edit_calls_preview')).length).toBe(before + 1);

  // Another value makes that answer old, and Enter asks again.
  await form(page).getByLabel('Wall thickness').fill('2');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(form(page)).not.toContainText('Runs along X');
  await form(page).getByLabel('Wall thickness').press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');

  await press(page, 'Add');
  await expect(form(page)).toHaveCount(0);
  const call = ((await sent(page, 'edit_call')) as EditCall[]).at(-1)!;
  expect(call).toMatchObject({ tool: 'add_body_over', input: { part: 'reference', id: 'body', over: 'reference_1', flat_at_mm: 0, wall_mm: 2, open: ['under'] } });
  await expect(feature(page, 'body')).toHaveAttribute('aria-selected', 'true');
  await expect(feature(page, 'body_hollow')).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  // The part is one to make now, and the file stays known for its license.
  const row = panel(page).locator('li[data-part="reference"]');
  await expect(row).not.toContainText('Imported');
  await feature(page, 'reference_1').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Delete' }).click();
  await expect(feature(page, 'reference_1')).toHaveCount(0);
  await expect(file(page)).toContainText('In Reference');
  await expect(file(page).getByRole('button', { name: 'Build a body over it…' })).toHaveCount(0);

  for (let steps = 0; steps < 2; steps += 1) await page.getByRole('button', { name: 'Undo' }).click();
  await expect(feature(page, 'body')).toHaveCount(0);
  await expect(row).toContainText('Imported');
  expect(errors).toEqual([]);
});

test('the form says what is missing and what does not work, and changes nothing until it does (F-704, NF-19)', async ({ page }) => {
  const { errors } = await start(page);
  // The picked model's properties lead there too.
  await feature(page, 'reference_1').click();
  await panel(page).getByRole('region', { name: 'Properties' }).getByRole('button', { name: 'Build a body over it…' }).click();
  await expect(form(page)).toBeVisible();

  // Round all about, it opens at its end; without any opening it cannot be printed.
  await form(page).getByLabel('Underside').selectOption('As the model has it');
  await expect(form(page).getByRole('checkbox', { name: 'Underneath' })).toHaveCount(0);
  await expect(form(page).getByRole('checkbox', { name: 'Where it ends' })).toBeChecked();
  await form(page).getByRole('checkbox', { name: 'Where it ends' }).uncheck();
  await expect(form(page)).toContainText('A hollow body needs an opening.');
  await expect(form(page).getByRole('button', { name: 'Add' })).toBeDisabled();
  await expect(form(page).getByRole('button', { name: 'Preview' })).toBeDisabled();
  // A solid one has none to choose.
  await form(page).getByLabel('Wall thickness').fill('');
  await expect(form(page).getByRole('group', { name: 'Left open' })).toHaveCount(0);
  await expect(form(page).getByRole('button', { name: 'Add' })).toBeEnabled();

  await form(page).getByText('More', { exact: true }).click();
  await form(page).getByLabel('Sections every').fill('some');
  await expect(form(page)).toContainText('Type a length in mm, such as 12.');
  await expect(form(page).getByRole('button', { name: 'Preview' })).toBeDisabled();
  await form(page).getByLabel('Sections every').fill('');

  // The core's refusal stands in words, with the place it is about.
  await form(page).getByLabel('Underside').selectOption('Flat');
  await form(page).getByLabel('Wall thickness').fill('6');
  await press(page, 'Preview');
  await expect(form(page)).toContainText('Smallest detail. At X 0 mm the body bends too tightly for a wall of 6 mm.');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await page.keyboard.press('Escape');
  await expect(form(page)).toHaveCount(0);
  expect(await sent(page, 'edit_call')).toHaveLength(0);
  expect(errors).toEqual([]);
});
