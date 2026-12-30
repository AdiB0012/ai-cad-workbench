import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { expectReason, makeEmpty, open } from './app';
import plateByHand from './plate-by-hand.json' with { type: 'json' };

// A part made by hand (F-107, F-902, AC-23; docs/architecture.md, "Design
// tool bar"): a new part, a shape with its extrusion or cut, and the holes,
// with no model connected. plate-by-hand.json holds the calls;
// crates/acw-app/tests/workflow.rs builds the same ones with the real kernel,
// by hand and as the assistant's.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Design tools' });
const button = (page: Page, name: string) => bar(page).getByRole('button', { name, exact: true });
const shape = (page: Page) => page.getByRole('dialog', { name: 'Add a shape', exact: true });
const add = (page: Page) => shape(page).getByRole('button', { name: 'Add' });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);
const legend = (page: Page) => page.getByText('Preview, not added yet');

async function openFolder(page: Page, folder: string) {
  const opened = await open(page);
  // By hand means with no model to help.
  await page.evaluate((at) => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder(at);
  }, folder);
  return opened;
}

async function newProject(page: Page) {
  const opened = await openFolder(page, '/projects/by-hand');
  await panel(page).getByRole('button', { name: 'New project…' }).click();
  await makeEmpty(page);
  await expect(panel(page)).toContainText('No parts yet.');
  return opened;
}

async function openGearbox(page: Page) {
  const opened = await openFolder(page, '/projects/gearbox');
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  return opened;
}

/** Clicks the canvas where the model's point `at` shows. */
async function clickAt(page: Page, at: [number, number, number], options: Parameters<ReturnType<typeof canvas>['click']>[0] = {}) {
  const point = await page.evaluate((p) => window.__acwScene?.screenPoint(p), at);
  if (!point) throw new Error('no scene');
  await canvas(page).click({ position: { x: point[0], y: point[1] }, ...options });
}

const sent = (page: Page, command: CommandName) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);

/** Each hand edit so far, as its calls and its name in the history. */
const steps = (page: Page) =>
  page.evaluate(
    () =>
      window.__acwMockCore?.calls.flatMap(({ command, args }) => {
        const { tool, input, calls, label } = args as { tool: string; input: unknown; calls: { tool: string; input: unknown }[]; label: string };
        if (command === 'edit_call') return [{ calls: [{ tool, input }], label }];
        return command === 'edit_calls' ? [{ calls, label }] : [];
      }) ?? [],
  );

async function fill(page: Page, fields: Record<string, string>) {
  for (const [name, value] of Object.entries(fields)) {
    await shape(page).getByLabel(name, { exact: true }).fill(value);
  }
}

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('a plate with four holes and a pocket is made by hand, with the calls of the assistant (F-902, AC-23)', async ({ page }, info) => {
      const { errors, outside } = await newProject(page);
      const picture = async (name: string) => info.attach(`${name}, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });
      // There is nothing to draw on, and the tool bar says what to do.
      await expect(button(page, 'Sketch')).toBeDisabled();
      await expectReason(button(page, 'Sketch'), /^There is no part yet\./);

      await panel(page).getByRole('button', { name: 'New part' }).click();
      await expect(panel(page).getByLabel('Name')).toBeFocused();
      await page.keyboard.type('Plate');
      await expect(panel(page)).toContainText('Its id is plate, which stays when you rename the part.');
      await page.keyboard.press('Enter');
      // The new part is selected, and its first shape is the next step.
      await expect(panel(page).locator('[data-action="selection.part.plate"]')).toHaveAttribute('aria-pressed', 'true');
      await expect(panel(page).getByRole('button', { name: 'Add a shape…' })).toBeFocused();
      await page.keyboard.press('Enter');

      // The first body stands on the bottom plane, and there is nothing to cut.
      await expect(shape(page).getByLabel('On', { exact: true })).toHaveValue('XY');
      await expect(shape(page).getByRole('radio', { name: 'Cut' })).toHaveCount(0);
      await expect(shape(page).getByLabel('Length')).toBeFocused();
      await shape(page).getByRole('radio', { name: 'Rounded rectangle' }).check();
      await fill(page, { Length: '60', Width: '40', 'Corner radius': '4', Height: '5', Why: 'The plate' });
      await expect(legend(page)).toBeVisible();
      await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
      await expect(shape(page).getByRole('status')).toContainText('Volume 11931.3 mm³, change 11931.3 mm³');
      await picture('The first shape');
      await add(page).click();
      await expect(shape(page)).toHaveCount(0);
      await expect(legend(page)).toHaveCount(0);
      await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
      await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
      await expect(feature(page, 'plate.body_1')).toHaveAttribute('aria-selected', 'true');

      // Four holes are one feature.
      await clickAt(page, [20, 0, 5]);
      await button(page, 'Hole').click();
      const hole = page.getByRole('dialog', { name: 'Hole', exact: true });
      await hole.getByLabel('Kind').selectOption('clearance');
      await hole.getByLabel('Size, such as M3').fill('M3');
      await hole.getByLabel('Position X').fill('25');
      await hole.getByLabel('Position Y').fill('15');
      const corners: [string, string][] = [['-25', '15'], ['-25', '-15'], ['25', '-15']];
      for (const [i, [x, y]] of corners.entries()) {
        await hole.getByRole('button', { name: 'Another position' }).click();
        await expect(hole.getByLabel(`Position ${i + 2} X`)).toBeFocused();
        await page.keyboard.type(x);
        await hole.getByLabel(`Position ${i + 2} Y`).fill(y);
      }
      await hole.getByLabel('Why').fill('Screws hold the plate down');
      await picture('Four holes');
      await hole.getByRole('button', { name: 'Add' }).click();
      await expect(hole).toHaveCount(0);

      // A pocket from the menu of the top.
      await clickAt(page, [20, 0, 5], { button: 'right' });
      await page.getByRole('menu').getByRole('menuitem', { name: 'Add a shape…' }).click();
      await expect(shape(page).getByLabel('On', { exact: true })).toHaveValue('face');
      await expect(shape(page)).toContainText('Plate: body_1.end');
      await shape(page).getByRole('radio', { name: 'Rounded rectangle' }).check();
      await shape(page).getByRole('radio', { name: 'Cut' }).check();
      await expect(shape(page).getByLabel('Name')).toHaveValue('pocket_1');
      await fill(page, { Length: '24', Width: '16', 'Corner radius': '2', Depth: '2', Why: 'Room for the label' });
      await expect(shape(page).getByRole('status').last()).toContainText('change -761.1 mm³');
      await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
      await picture('A pocket');
      await add(page).click();
      await expect(feature(page, 'plate.pocket_1')).toHaveAttribute('aria-selected', 'true');

      // Each is one undo step, with the calls the assistant makes for it.
      const made = await steps(page);
      expect(made.map(({ calls }) => calls)).toEqual(plateByHand.steps);
      expect(made.map(({ label }) => label)).toEqual(['Add part Plate', 'Add Plate · Body 1', 'Add Plate · Hole 1', 'Add Plate · Pocket 1']);
      const undo = page.getByRole('button', { name: 'Undo' });
      const features = panel(page).getByRole('option');
      for (const left of [3, 2, 0]) {
        await undo.click();
        await expect(features).toHaveCount(left);
      }
      await undo.click();
      await expect(panel(page)).toContainText('No parts yet.');
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });

    test('the view follows the fields before anything is added, and leaving the form leaves nothing (F-107)', async ({ page }) => {
      const { errors } = await openGearbox(page);
      await clickAt(page, [55, 0, 4]);
      await button(page, 'Sketch').click();
      await expect(shape(page).getByLabel('Length')).toBeFocused();
      await shape(page).getByRole('radio', { name: 'Circle' }).check();
      await fill(page, { Diameter: '8', Height: '3' });
      await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
      const line = shape(page).getByRole('status').last();
      await expect(line).toContainText('change 150.8 mm³');
      // A size takes a parameter, and what cannot be made says why.
      await fill(page, { Height: 'base_t' });
      await expect(line).toContainText('change 201.1 mm³');
      await fill(page, { Height: 'no_such' });
      await expect(line).toContainText('Refused:');
      await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
      // A field without its value shows nothing, and there is nothing to add.
      await fill(page, { Height: '' });
      await expect(line).not.toContainText('Refused:');
      await expect(add(page)).toBeDisabled();
      await fill(page, { Height: '3' });
      await expect(canvas(page)).toHaveAttribute('data-ghost', '1');

      await page.keyboard.press('Escape');
      await expect(shape(page)).toHaveCount(0);
      await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
      expect(await steps(page)).toEqual([]);
      expect(errors).toEqual([]);
    });
  });
}

test('a refusal shows in the form, which stays open with what was typed', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByRole('radio', { name: 'Circle' }).check();
  await fill(page, { Diameter: '8', Height: '3', Name: 'base' });
  await add(page).click();
  await expect(shape(page).getByRole('status').last()).toContainText('has a feature base already');
  await expect(shape(page).getByLabel('Diameter')).toHaveValue('8');
  await fill(page, { Name: 'post' });
  await add(page).click();
  await expect(feature(page, 'motor_mount.post')).toHaveAttribute('aria-selected', 'true');
  await expect(feature(page, 'motor_mount.post_sketch')).toHaveCount(1);
});

test('no answer moves the form or hides the field in use', async ({ page }) => {
  // So low that the fields scroll.
  await page.setViewportSize({ width: 1280, height: 720 });
  await openGearbox(page);
  await clickAt(page, [15, 0, 4]);
  await button(page, 'Sketch').click();
  await fill(page, { Length: '10', Width: '8' });
  const height = shape(page).getByLabel('Height');
  while (!(await height.evaluate((field) => field === document.activeElement))) await page.keyboard.press('Tab');
  const [form, field] = [await shape(page).boundingBox(), await height.boundingBox()];
  await page.keyboard.type('6');
  await expect(legend(page)).toBeVisible();
  await expect(shape(page).getByRole('status').last()).toContainText('Volume');
  expect(await shape(page).boundingBox()).toEqual(form);
  expect(await height.boundingBox()).toEqual(field);

  // A refusal is longer: the field stays above it.
  await height.fill('0');
  const refusal = shape(page).getByRole('status').last();
  await expect(refusal).toContainText('It must be above zero');
  await expect(async () => {
    const [low, top] = [await height.boundingBox(), await refusal.boundingBox()];
    expect(low!.y + low!.height).toBeLessThanOrEqual(top!.y);
  }).toPass({ timeout: 5000 });
  expect((await shape(page).boundingBox())!.y).toBe(form!.y);
});

test('a click on another face takes the shape there, and a base plane needs no face', async ({ page }) => {
  await openGearbox(page);
  await button(page, 'Sketch').click();
  // Two parts, and nothing says which one.
  await expect(shape(page).getByRole('status')).toHaveText('Pick a part: here, in the project tree or in the view.');
  await clickAt(page, [55, 0, 4]);
  await expect(shape(page).getByLabel('Part')).toHaveValue('motor_mount');
  await expect(shape(page)).toContainText('Motor mount: base.end');
  await fill(page, { Length: '5', Width: '4', Height: '3' });
  await shape(page).getByLabel('On', { exact: true }).selectOption('YZ');
  await shape(page).getByLabel('Direction').selectOption('symmetric');
  await shape(page).getByLabel(/^Offset/).fill('-2');
  await clickAt(page, [58, -20, 2]);
  await expect(shape(page)).toContainText('Motor mount: base.side[front]');
  await expect(shape(page).getByLabel('Direction')).toHaveCount(0);
  await expect(shape(page).getByLabel('Length')).toHaveValue('5');

  await shape(page).getByLabel('On', { exact: true }).selectOption('YZ');
  await shape(page).getByRole('radio', { name: 'Cut' }).check();
  await shape(page).getByLabel('Through').check();
  await expect(shape(page).getByLabel('Depth')).toBeDisabled();
  await add(page).click();
  await expect(shape(page)).toHaveCount(0);
  const made = await steps(page);
  expect(made.flatMap(({ calls }) => calls.map(({ input }) => input))).toMatchObject([
    { id: 'pocket_1_sketch', on: { plane: 'YZ', offset_mm: -2 } },
    { id: 'pocket_1', operation: 'cut', distance_mm: 'through', direction: 'symmetric' },
  ]);
});

test('a shape asked for again starts on what is selected', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await expect(shape(page).getByLabel('Part')).toHaveValue('motor_mount');
  await fill(page, { Length: '5' });
  await shape(page).getByLabel('Part').selectOption('spur_gear');
  await shape(page).getByLabel('On', { exact: true }).selectOption('YZ');
  // The face is still selected: only the menu can say that it is meant.
  await clickAt(page, [55, 0, 4], { button: 'right' });
  await page.getByRole('menu').getByRole('menuitem', { name: 'Add a shape…' }).click();
  await expect(shape(page).getByLabel('Part')).toHaveValue('motor_mount');
  await expect(shape(page).getByLabel('On', { exact: true })).toHaveValue('face');
  await expect(shape(page).getByLabel('Length')).toHaveValue('5');
});

test('the preview keeps its legend while the fixes of an earlier edit show (F-214)', async ({ page }) => {
  await openGearbox(page);
  await panel(page).getByRole('option', { name: /Corners/ }).click();
  const radius = panel(page).getByRole('textbox', { name: 'Radius (mm) of Motor mount · Corners' });
  await radius.fill('30');
  await radius.press('Enter');
  await expect(page.getByRole('region', { name: 'Guided recovery' })).toBeVisible();
  await button(page, 'Sketch').click();
  await shape(page).getByLabel('Part').selectOption('motor_mount');
  await shape(page).getByLabel('On', { exact: true }).selectOption('XY');
  await fill(page, { Length: '5', Width: '4', Height: '9' });
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(legend(page)).toBeVisible();
});

test('a sketch alone is one call, for a revolve or a loft later', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByRole('radio', { name: 'Polygon' }).check();
  await fill(page, { Sides: '6' });
  await shape(page).getByLabel('Measured across').selectOption('across_corners_mm');
  await fill(page, { 'Across corners': '6' });
  await shape(page).getByLabel('Height').fill('3');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  // The view draws no sketches, so nothing would show in the ghost.
  await shape(page).getByRole('radio', { name: 'Sketch only' }).check();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(shape(page).getByRole('status').last()).toContainText('change 0.0 mm³');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await add(page).click();
  await expect(feature(page, 'motor_mount.sketch_1')).toHaveAttribute('aria-selected', 'true');
  const made = await steps(page);
  expect(made).toMatchObject([{ calls: [{ tool: 'add_sketch', input: { id: 'sketch_1', entities: [{ polygon: { sides: 6, across_corners_mm: 6 } }] } }], label: 'Add Motor mount · Sketch 1' }]);
  await button(page, 'Extrude').click();
  await expect(page.getByRole('dialog', { name: 'Extrude' }).getByLabel('Sketch')).toHaveValue('sketch_1');
});

test('a sketch on a tilted plane goes with its tilt, and its properties turn it (F-101)', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByRole('radio', { name: 'Circle' }).check();
  // A face stands as it does; a base plane leans about one of the axes in it.
  await expect(shape(page).getByLabel(/^Tilt/)).toHaveCount(0);
  await shape(page).getByLabel('On', { exact: true }).selectOption('XY');
  await expect(shape(page).getByLabel('Tilt axis')).toHaveCount(0);
  await shape(page).getByLabel(/^Tilt/).fill('30');
  await expect(shape(page).getByLabel('Tilt axis').getByRole('option')).toHaveText(['X', 'Y']);
  await shape(page).getByLabel('Tilt axis').selectOption('Y');
  await shape(page).getByLabel(/^Hinge at/).fill('10 * base_t');
  await expect(shape(page).getByLabel(/^Hinge at/)).toHaveAccessibleDescription(/like a door/);
  await fill(page, { Diameter: '16', Height: '3' });
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await shape(page).getByRole('radio', { name: 'Sketch only' }).check();
  await add(page).click();
  await expect(feature(page, 'motor_mount.sketch_1')).toHaveAttribute('aria-selected', 'true');
  const on = { plane: 'XY', tilt: { about: 'Y', angle_deg: 30, hinge_mm: { expr: '10 * base_t' } } };
  expect(await steps(page)).toMatchObject([{ calls: [{ tool: 'add_sketch', input: { on } }] }]);

  const field = (name: string) => panel(page).getByRole('textbox', { name: `${name} of Motor mount · Sketch 1` });
  await expect(field('Tilt axis')).toHaveValue('Y');
  await expect(field('Hinge at (mm)')).toHaveValue('10 * base_t');
  await field('Tilt (°)').fill('45');
  await field('Tilt (°)').press('Enter');
  await expect.poll(() => steps(page)).toMatchObject([
    {},
    { calls: [{ tool: 'set_feature', input: { id: 'sketch_1', set: { on: { ...on, tilt: { ...on.tilt, angle_deg: 45 } } } } }], label: 'Change Motor mount · Sketch 1: Tilt = 45°' },
  ]);
});

test('a flat sketch is tilted from its properties (F-101, F-107)', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByRole('radio', { name: 'Circle' }).check();
  await shape(page).getByLabel('On', { exact: true }).selectOption('YZ');
  await fill(page, { Diameter: '16' });
  await shape(page).getByRole('radio', { name: 'Sketch only' }).check();
  await add(page).click();
  await expect(feature(page, 'motor_mount.sketch_1')).toHaveAttribute('aria-selected', 'true');

  const tilt = panel(page).getByRole('textbox', { name: 'Tilt (°) of Motor mount · Sketch 1' });
  await expect(tilt).toHaveValue('0');
  // Nobody chose this 0, so there is nothing to ask why about.
  await expect(panel(page).locator('[data-action="feature.why.on.tilt.angle_deg"]')).toHaveCount(0);
  await tilt.fill('15');
  await tilt.press('Enter');
  await expect(panel(page).getByRole('textbox', { name: 'Tilt axis of Motor mount · Sketch 1' })).toHaveValue('Y');
  await expect(tilt).toHaveValue('15');
  await expect(tilt).toBeFocused();
  await expect(panel(page).locator('[data-action="feature.why.on.tilt.angle_deg"]')).toBeVisible();
  const made = await steps(page);
  expect(made.at(-1)!.calls).toMatchObject([{ tool: 'set_feature', input: { set: { on: { plane: 'YZ', tilt: { about: 'Y', angle_deg: 15 } } } } }]);

  // It leans about the origin until its hinge is moved.
  const hinge = panel(page).getByRole('textbox', { name: 'Hinge at (mm) of Motor mount · Sketch 1' });
  await expect(hinge).toHaveValue('0');
  await hinge.fill('12');
  await hinge.press('Enter');
  await expect.poll(async () => (await steps(page)).at(-1)!.calls).toMatchObject([
    { tool: 'set_feature', input: { set: { on: { plane: 'YZ', tilt: { about: 'Y', angle_deg: 15, hinge_mm: 12 } } } } },
  ]);
  await expect(hinge).toHaveValue('12');
});

test('a wing goes by the number of its profile and its chord (F-101)', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByLabel('On', { exact: true }).selectOption('YZ');
  await shape(page).getByRole('radio', { name: 'Wing' }).check();
  await fill(page, { Profile: '6412', Chord: '45', Height: '230' });
  await expect(shape(page).getByLabel('Nose X')).toHaveValue('0');
  await shape(page).getByLabel('Turned by').fill('8');
  await shape(page).getByRole('checkbox', { name: 'Upside down, to push down' }).check();
  await expect(shape(page).getByLabel('Tail thickness')).toHaveAccessibleDescription('Left empty, as thin as the nozzle prints');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await add(page).click();
  await expect(feature(page, 'motor_mount.boss_1')).toHaveAttribute('aria-selected', 'true');
  const wing = { naca: '6412', leading_edge_mm: [0, 0], chord_mm: 45, angle_deg: 8, flipped: true };
  expect(await steps(page)).toMatchObject([{ calls: [{ tool: 'add_sketch', input: { entities: [{ id: 'outline', wing }] } }, { tool: 'add_extrude' }] }]);
});

test('a slot runs from point to point, and follows the parameter one of them moves by (F-102)', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByRole('radio', { name: 'Slot' }).check();
  await fill(page, { 'Between centres': '20', Width: '6', Height: '5' });
  await expect(shape(page).getByLabel('Centre X')).toHaveValue('0');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');

  // Its two ends take the place of its centre, length and angle, and neither starts somewhere.
  await shape(page).getByLabel('Drawn').selectOption('Point to point');
  for (const gone of ['Between centres', 'Centre X', 'Turned by']) await expect(shape(page).getByLabel(gone)).toHaveCount(0);
  await expect(shape(page).getByLabel('Width')).toHaveValue('6');
  await expect(shape(page).getByLabel('From X')).toHaveValue('');
  await expect(add(page)).toBeDisabled();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await fill(page, { 'From X': '0', 'From Y': '9', 'To X': '10 * base_t', 'To Y': '0' });
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  // 41 mm from middle to middle: √(40² + 9²) mm, 6 mm wide and 5 mm high, and its two round ends.
  await expect(shape(page).getByRole('status').last()).toContainText('change 1371.4 mm³');

  await fill(page, { Name: 'arm' });
  await add(page).click();
  await expect(feature(page, 'motor_mount.arm')).toHaveAttribute('aria-selected', 'true');
  const made = await steps(page);
  expect(made).toHaveLength(1);
  const { entities } = made[0]!.calls[0]!.input as { entities: unknown[] };
  expect(entities).toEqual([{ id: 'outline', slot: { from_mm: [0, 9], to_mm: [{ expr: '10 * base_t' }, 0], width_mm: 6 } }]);
});

test('a new part needs a name no other part has, and Escape leaves it', async ({ page }) => {
  await openGearbox(page);
  await panel(page).getByRole('button', { name: 'New part' }).click();
  const name = panel(page).getByRole('form', { name: 'New part' }).getByLabel('Name');
  const create = panel(page).getByRole('button', { name: 'Create' });
  await expect(create).toBeDisabled();
  await name.fill('Motor Mount');
  await expect(panel(page)).toContainText('There is a part called Motor Mount already.');
  await expect(create).toBeDisabled();
  // An id takes Latin letters alone; the part is called what was typed all the same.
  await name.fill('Крышка');
  await expect(panel(page)).toContainText('Its id is part, which stays when you rename the part.');
  await expect(create).toBeEnabled();
  await name.press('Escape');
  await expect(name).toHaveCount(0);
  await expect(panel(page).getByRole('button', { name: 'New part' })).toBeFocused();
  expect(await steps(page)).toEqual([]);
});

test('values typed while the core is at work are dropped for the newest (architecture, "Live edits")', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByRole('radio', { name: 'Circle' }).check();
  // The core is still at the first value when the newest is typed: only the newest shows.
  const release = await page.evaluateHandle(() => window.__acwMockCore!.hold('edit_calls_preview'));
  await fill(page, { Diameter: '8', Height: '3' });
  await fill(page, { Height: '4' });
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await release.evaluate((go) => go());
  await expect(shape(page).getByRole('status').last()).toContainText('change 201.1 mm³');
  const asked = (await sent(page, 'edit_calls_preview')) as { calls: { input: { distance_mm?: number } }[] }[];
  expect(asked.at(-1)?.calls[1]?.input.distance_mm).toBe(4);
});

test('the form waits with its values while a change of the assistant does, whose ghost shows alone (AD-16, F-205)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.connectModel('Mock model'));
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Sketch').click();
  await shape(page).getByRole('radio', { name: 'Circle' }).check();
  await fill(page, { Diameter: '8', Height: '3' });
  await expect(legend(page)).toBeVisible();
  await page.evaluate(() => {
    const call = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null, result: null });
    const plan = {
      summary: 'A thicker base plate',
      steps: ['Make the base 5 mm thick'],
      assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.1 }],
    };
    for (const reply of [
      { pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] },
      { pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] },
      { pieces: ['Done.'] },
    ]) {
      window.__acwMockCore?.scriptReply(reply);
    }
  });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('textbox').first().fill('Make the base thicker.');
  await page.keyboard.press('Enter');
  await assistant.getByRole('button', { name: 'Approve and build' }).click();
  await expect(page.getByText("Assistant's change, not applied")).toBeVisible();
  await expect(legend(page)).toHaveCount(0);
  await expect(add(page)).toBeDisabled();
  await expect(shape(page)).toContainText('Accept or reject the preview first.');
  await expect(panel(page).getByRole('button', { name: 'New part' })).toBeDisabled();
  await assistant.getByRole('button', { name: 'Accept' }).first().click();
  // The shape shows again, on the plate as it is now.
  await expect(legend(page)).toBeVisible();
  await add(page).click();
  await expect(feature(page, 'motor_mount.boss_1')).toHaveAttribute('aria-selected', 'true');
  expect(errors).toEqual([]);
});
