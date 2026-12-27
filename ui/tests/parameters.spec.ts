import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open, steps } from './app';

// Named sizes (F-102, F-107): a parameter is added, renamed and deleted in
// the project panel, a number of a feature becomes one in its properties,
// and the plan card names the sizes the user can change later.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const parameter = (page: Page, name: string) => panel(page).getByRole('group', { name, exact: true });
const properties = (page: Page) => panel(page).getByRole('region', { name: 'Properties' });
const pick = (page: Page, feature: RegExp) =>
  panel(page).getByRole('listbox', { name: 'Features of Motor mount' }).getByRole('option', { name: feature }).click();

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  return opened;
}

function sent(page: Page, command: CommandName) {
  return page.evaluate(
    (c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [],
    command,
  );
}

test('a new parameter gets a name of its own and a slider', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await panel(page).getByRole('button', { name: 'Add a parameter' }).click();
  const form = panel(page).getByRole('form', { name: 'New parameter' });
  const name = form.getByRole('textbox', { name: 'Name' });
  await expect(name).toBeFocused();
  // A taken name would change that parameter, so the form refuses it.
  await name.fill('base_t');
  await form.getByRole('textbox', { name: 'Value' }).fill('60 mm');
  await expect(form.getByRole('status')).toHaveText('There is a parameter base_t already.');
  await expect(form.getByRole('button', { name: 'Create' })).toBeDisabled();
  await name.fill('Plate');
  await expect(form.getByRole('status')).toContainText('A name starts with a letter');
  await name.fill('plate_l');

  // The core says why a value cannot be, and the form keeps what was typed.
  await form.getByRole('textbox', { name: 'Value' }).fill('60 mm + nothing');
  await form.getByRole('button', { name: 'Create' }).click();
  await expect(form.getByRole('status')).toHaveText('Refused: There is no parameter nothing.');
  await form.getByRole('textbox', { name: 'Value' }).fill('60 mm');
  await form.getByRole('textbox', { name: 'Value' }).press('Enter');
  await expect(form).toHaveCount(0);
  const made = parameter(page, 'plate_l');
  await expect(made.getByRole('button', { name: 'Rename plate_l' })).toBeFocused();
  await expect(made.getByRole('slider', { name: 'Value of plate_l' })).toHaveValue('60');
  expect((await sent(page, 'edit_call')).at(-1)).toMatchObject({
    tool: 'set_parameter',
    input: { name: 'plate_l', value: '60 mm' },
    label: 'Add parameter plate_l = 60 mm',
  });

  // Escape puts the form away, and the focus back on its button.
  await panel(page).getByRole('button', { name: 'Add a parameter' }).click();
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);
  await expect(panel(page).getByRole('button', { name: 'Add a parameter' })).toBeFocused();
  expect(errors).toEqual([]);
});

test('the row of a parameter leaves room for the focus ring of its fields', async ({ page }) => {
  await openGearbox(page);
  const row = parameter(page, 'base_t');
  await row.getByRole('textbox').first().focus();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  // The browser draws nothing outside a row that it lays out only when it is in view.
  const room = await row.getByRole('textbox').first().evaluate((field) => {
    const { outlineWidth, outlineOffset } = getComputedStyle(field);
    const [at, clip] = [field.getBoundingClientRect(), field.closest('li')!.getBoundingClientRect()];
    const ring = parseFloat(outlineWidth) + parseFloat(outlineOffset);
    return { ring, least: Math.min(at.left - clip.left, clip.right - at.right, at.top - clip.top, clip.bottom - at.bottom) };
  });
  expect(room.ring).toBeGreaterThan(0);
  expect(room.least).toBeGreaterThanOrEqual(room.ring);
});

test('a parameter says what uses it, and only one nothing uses can be deleted', async ({ page }) => {
  await openGearbox(page);
  const base = parameter(page, 'base_t');
  await expect(base).toContainText('Used by Motor mount · Base, plate_h');
  const remove = base.getByRole('button', { name: 'Delete base_t' });
  await expect(remove).toBeDisabled();
  await expect(remove).toHaveAttribute('title', 'base_t is in use and cannot be deleted: Motor mount · Base, plate_h');

  await expect(parameter(page, 'plate_h')).toContainText('Not used yet');
  await parameter(page, 'plate_h').hover();
  await parameter(page, 'plate_h').getByRole('button', { name: 'Delete plate_h' }).click();
  await expect(parameter(page, 'plate_h')).toHaveCount(0);
  // The focus goes on to the row that follows.
  await expect(panel(page).getByRole('button', { name: 'Rename wall_t' })).toBeFocused();
  // Nothing but the feature holds it now.
  await expect(base.getByText('Used by Motor mount · Base', { exact: true })).toBeVisible();

  await page.keyboard.press('Control+z');
  await expect(parameter(page, 'plate_h')).toContainText('48.00 mm');
});

test('a new name follows to everything that uses the parameter', async ({ page }) => {
  await openGearbox(page);
  await parameter(page, 'base_t').hover();
  await parameter(page, 'base_t').getByRole('button', { name: 'Rename base_t' }).click();
  const field = panel(page).getByRole('textbox', { name: 'New name of base_t' });
  await expect(field).toBeFocused();
  await expect(field).toHaveValue('base_t');
  // Escape and the same name change nothing.
  await field.press('Escape');
  await expect(field).toHaveCount(0);
  await expect(parameter(page, 'base_t').getByRole('button', { name: 'Rename base_t' })).toBeFocused();
  await parameter(page, 'base_t').getByRole('button', { name: 'Rename base_t' }).click();
  await field.fill('plate_h');
  await field.press('Enter');
  await expect(parameter(page, 'base_t').getByRole('status')).toHaveText('There is a parameter plate_h already.');
  await field.fill('thickness');
  await field.press('Enter');

  await expect(parameter(page, 'base_t')).toHaveCount(0);
  await expect(parameter(page, 'thickness').getByRole('button', { name: 'Rename thickness' })).toBeFocused();
  await expect(parameter(page, 'plate_h').getByRole('textbox', { name: 'Expression of plate_h' })).toHaveValue('thickness * 12');
  await pick(page, /^Base/);
  await expect(properties(page).getByRole('textbox', { name: 'Distance (mm) of Motor mount · Base' })).toHaveValue('thickness');
  expect(await sent(page, 'edit_call')).toEqual([
    { tool: 'rename_parameter', input: { name: 'base_t', to: 'thickness' }, label: 'Rename base_t to thickness', based_on: 0 },
  ]);
  await page.keyboard.press('Escape');
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText('Rename base_t to thickness');
});

test('a number of a feature becomes a parameter, with the numbers in line with it', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await pick(page, /^Bolt holes/);
  const props = properties(page);
  const sizes = props.getByRole('list', { name: 'Sizes in its lists' }).getByRole('listitem');
  await expect(sizes).toHaveText([/^Span along X\s*48 mm/, /^Span along Y\s*28 mm/]);

  // A field of its own has the button beside it.
  await props.getByRole('button', { name: 'Make a parameter: Diameter' }).click();
  const diameter = props.getByRole('textbox', { name: 'Name for Diameter' });
  await expect(diameter).toBeFocused();
  await expect(diameter).toHaveValue('bolt_holes_diameter');
  await diameter.press('Enter');
  await expect(props.getByRole('textbox', { name: 'Diameter (mm) of Motor mount · Bolt holes' })).toHaveValue('bolt_holes_diameter');
  await expect(props.getByRole('button', { name: 'Make a parameter: Diameter' })).toHaveCount(0);
  // The button went with the size, so the focus stays with the feature.
  await expect(props).toBeFocused();

  // The holes' spacing is the whole span between them.
  await sizes.first().getByRole('button', { name: 'Make a parameter: Span along X' }).click();
  await expect(sizes.first()).toContainText('4 numbers in line follow it.');
  const spacing = props.getByRole('textbox', { name: 'Name for Span along X' });
  await spacing.press('Escape');
  await expect(sizes.first().getByRole('button', { name: 'Make a parameter: Span along X' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(spacing).toHaveValue('bolt_holes_spacing_x');
  await spacing.fill('base_t');
  await expect(sizes.first().getByRole('status')).toHaveText('There is a parameter base_t already.');
  await spacing.fill('hole_gap');
  await sizes.first().getByRole('button', { name: 'Create' }).click();
  await expect(sizes).toHaveText([/^Span along Y/]);
  await expect(props).toContainText('X -hole_gap / 2, Y -14 mm');
  const gap = parameter(page, 'hole_gap');
  await expect(gap).toContainText('48.00 mm');
  await expect(gap).toContainText('Used by Motor mount · Bolt holes');
  await expect(gap.getByRole('slider', { name: 'Value of hole_gap' })).toHaveValue('48');
  expect((await sent(page, 'edit_call')).at(-1)).toMatchObject({
    tool: 'make_parameter',
    input: { part: 'motor_mount', id: 'bolt_holes', field: 'at[h1].at_mm[0]', name: 'hole_gap' },
    label: 'Make hole_gap a parameter of Motor mount · Bolt holes',
  });
  expect(errors).toEqual([]);
});

test('the plan card names the sizes to change later, and the user can take one out (F-204)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const plan = {
    summary: 'A 60 x 40 mm plate',
    parameters: [
      { name: 'length', value: '60 mm' },
      { name: 'width', value: '40 mm' },
      { name: 'edge', value: '5 mm' },
    ],
    steps: ['Sketch the plate', 'Extrude it'],
    tools: ['add_sketch', 'add_extrude'],
    assertions: [{ id: 'long', kind: 'size', part: 'motor_mount', axis: 'X', min_mm: 59.9, max_mm: 60.1 }],
  };
  await page.evaluate(
    (input) => {
      const core = window.__acwMockCore;
      core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
      // A failed Verify sends the model back at once, three rounds in all: the last one stays.
      for (let round = 0; round < 3; round += 1) {
        core?.scriptReply({
          pieces: ['Built.'],
          verdict: {
            checks: [
              { id: 'long', status: 'passed', measured_mm: 60, detail: null },
              { id: 'parameters.length', status: 'passed', measured_mm: null, detail: null },
              { id: 'parameters.edge', status: 'failed', measured_mm: null, detail: 'no feature uses edge' },
            ],
          },
        });
      }
    },
    plan,
  );
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  const box = assistant.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('A plate.');
  await box.press('Enter');
  const card = assistant.getByRole('region', { name: 'Plan from the assistant' });
  const sizes = card.getByRole('list', { name: 'Sizes you can change later' }).getByRole('listitem');
  await expect(sizes).toHaveText([/length = 60 mm/, /width = 40 mm/, /edge = 5 mm/]);

  await card.getByRole('button', { name: 'Edit' }).click();
  await card.getByRole('button', { name: 'Take out width' }).click();
  await card.getByRole('button', { name: 'Approve and build' }).click();
  const [approved] = (await sent(page, 'chat_approve')) as [{ edited: { parameters: unknown; tools: unknown } }];
  expect(approved.edited.parameters).toEqual([plan.parameters[0], plan.parameters[2]]);
  // The build keeps the tools the assistant named (F-307).
  expect(approved.edited.tools).toEqual(plan.tools);

  await expect(card).toContainText('The app checked the build 3 times.');
  // Each size has the app's mark, and the plan's own check keeps its place.
  await expect(sizes).toHaveText([/Holds\s*length = 60 mm/, /Fails\s*edge = 5 mm\s*no feature uses edge/]);
  await expect(card.getByRole('list', { name: 'Done when' }).getByRole('listitem')).toHaveText([/Holds\s*Motor mount: size along X/]);
  await expect(card).toContainText('2 of 3 hold');
  expect(errors).toEqual([]);
});
