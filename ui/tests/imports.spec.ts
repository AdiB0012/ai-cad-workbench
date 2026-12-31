import { expect, test, type Page } from '@playwright/test';
import { MOCK_FILES } from '../src/lib/core/mock-imports';
import type { CommandName, EditCall, Failure, PickedDrawing, PickedFile } from '../src/lib/core/types';
import { frames, historyRows, open, said } from './app';

// Files the user brings in (F-700, F-701, F-704, F-709, F-103;
// docs/architecture.md, "Files brought in"): a model as a reference in a part,
// the outlines of a drawing as a sketch, and an image laid as a blueprint at
// its true size, by the Design tool bar's Import. The core reads the real files in
// crates/acw-app/tests/imported_files.rs.

/** Those of the mock, which are the golden project's (`mock-imports.ts`). */
const MOTOR: PickedFile = {
  file: '4c13b192e9de9955e5f04619261cccd9a6e08049841d82848c9001b374e4111b.step',
  name: 'motor.step',
  bytes: 28_079,
  size_px: null,
  model: { size_mm: [28, 28, 38], solids: 1, faces: 14, triangles: 1_204 },
  drawing: null,
  restored: false,
};
const WHEEL: PickedFile = {
  file: '8ecbc1b16fadd6f5b6ef4699c27c8f071e49701872e512e6cea99bf42f3adb8a.stl',
  name: 'wheel.stl',
  bytes: 24_484,
  size_px: null,
  model: { size_mm: [0.66, 0.3, 0.66], solids: 0, faces: 4, triangles: 488 },
  drawing: null,
  restored: false,
};
const SIDE_VIEW: PickedFile = {
  file: '1fd156ac32deab56b63b12ec4fad3289d2246c0e01591522e7419c1af580f8d5.png',
  name: 'side view.png',
  bytes: 7_031,
  size_px: [900, 300],
  model: null,
  drawing: null,
  restored: false,
};

/** A club's badge whose unit is half a millimetre, with two open lines and a text, and a carbon plate in millimetres. */
const BADGE = structuredClone(MOCK_FILES.badge) as unknown as PickedFile & { drawing: PickedDrawing };
const PLATE = structuredClone(MOCK_FILES.plate) as unknown as PickedFile & { drawing: PickedDrawing };

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const tools = (page: Page) => page.getByRole('toolbar', { name: 'Design tools' });
const model = (page: Page) => page.getByRole('dialog', { name: 'Import a model', exact: true });
const outlines = (page: Page) => page.getByRole('dialog', { name: 'Import outlines', exact: true });
const lay = (page: Page) => page.getByRole('dialog', { name: 'Lay an image as a blueprint', exact: true });
const change = (page: Page) => page.getByRole('dialog', { name: 'Change the blueprint', exact: true });
const files = (page: Page) => panel(page).getByRole('list', { name: 'Imported files' });
const file = (page: Page, name: string) => files(page).locator(`li[data-file="${name}"]`);
const row = (page: Page) => page.locator('[data-blueprint="side_view"]');
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);

const sent = async (page: Page, command: CommandName) => page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);
/** The calls of the last undo step the window made of several. */
const lastCalls = async (page: Page) => ((await sent(page, 'edit_calls')) as { calls: EditCall[] }[]).at(-1)!.calls;

async function start(page: Page, folder = '/projects/gearbox', bodies = 2) {
  const opened = await open(page);
  // By hand means with no model to help.
  await page.evaluate((at) => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder(at);
  }, folder);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(bodies));
  return opened;
}

/** Picks `picked` in the dialog that Import opens, or none with `null`. */
async function bring(page: Page, picked: PickedFile | Failure | null) {
  await page.evaluate((answer) => window.__acwMockCore?.pickImport(answer), picked);
  await tools(page).getByRole('button', { name: 'Import', exact: true }).click();
}

/** Where the pixel `px` of the blueprint `id` lies in the model, in mm. */
const placeOf = (page: Page, px: [number, number], id?: string) =>
  page.evaluate(
    ([[x, y], which]) => {
      const { sheet } = window.__acwScene!.sheets.find((s) => which === undefined || s.id === which)!;
      return [0, 1, 2].map((i) => sheet.corner_mm[i]! + (sheet.right[i]! * x + sheet.down[i]! * y) * sheet.mm_per_px) as [number, number, number];
    },
    [px, id] as const,
  );

/** Clicks the point `at` of the model. */
async function clickAt(page: Page, at: [number, number, number]) {
  await frames(page);
  const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint(p), at);
  await canvas(page).click({ position: { x, y } });
}

/** Clicks the pixel `px` of the image that shows. */
const clickPx = async (page: Page, px: [number, number]) => clickAt(page, await placeOf(page, px));

test('a STEP file comes in as a reference at its size, in one undo step (F-700, F-709)', async ({ page }) => {
  const { errors } = await start(page);
  await bring(page, MOTOR);
  await expect(model(page)).toContainText('motor.step');
  await expect(model(page)).toContainText('14 faces');
  // A STEP file knows its unit.
  await expect(model(page).getByLabel('Unit')).toHaveCount(0);
  // It shows before it is added, and nothing is kept yet.
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(model(page)).toContainText('28 × 28 × 38 mm in the model');
  await expect(files(page)).toHaveCount(0);

  await model(page).getByLabel('Part').selectOption('Motor mount');
  await model(page).getByLabel('Name', { exact: true }).fill('motor');
  await model(page).getByLabel('Source').fill('The maker’s download page');
  await model(page).getByLabel('License', { exact: true }).fill('For own use only');
  await expect(model(page)).toContainText('Git leaves the file out');
  await model(page).getByRole('button', { name: 'Add' }).click();
  await expect(model(page)).toHaveCount(0);

  expect((await lastCalls(page)).map(({ tool }) => tool)).toEqual(['keep_reference', 'add_import']);
  await expect(feature(page, 'motor_mount.motor')).toContainText('Import');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '3');
  await expect(file(page, 'motor.step')).toContainText('The maker’s download page · For own use only');
  await expect(file(page, 'motor.step')).toContainText('In Motor mount');
  // Its properties name the file as the user knows it, and where it comes from.
  const properties = page.getByRole('region', { name: 'Motor', exact: true }).or(panel(page));
  await expect(properties.first()).toContainText('motor.step');

  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(files(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await page.getByRole('button', { name: 'Redo' }).click();
  await expect(file(page, 'motor.step')).toBeVisible();
  // The step says what was made, and not the name of the file: the assistant may read the history (NF-12).
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(said(historyRows(page)).first()).not.toContainText('motor.step');
  expect(errors).toEqual([]);
});

test('an STL file asks for its unit, and one of the real thing comes in at the project\'s scale (F-103)', async ({ page }) => {
  const { errors } = await start(page);
  await bring(page, WHEEL);
  await expect(model(page)).toContainText('0.7 × 0.3 × 0.7 mm in the model');
  await model(page).getByLabel('Unit').selectOption('Metres');
  await expect(model(page)).toContainText('660 × 300 × 660 mm in the model');
  await model(page).getByLabel('Size').selectOption('Real thing, scaled');
  await model(page).getByLabel('Scale').fill('0');
  await expect(model(page)).toContainText('A project is 1 : 0.01 to 1 : 1000.');
  await expect(model(page).getByRole('button', { name: 'Add' })).toBeDisabled();
  await model(page).getByLabel('Scale').fill('7');
  await expect(model(page)).toContainText('94.3 × 42.9 × 94.3 mm in the model');
  // Enter sends the form.
  await model(page).getByLabel('Scale').press('Enter');
  await expect(model(page)).toHaveCount(0);
  expect((await lastCalls(page)).map(({ tool }) => tool)).toEqual(['set_scale', 'create_part', 'keep_reference', 'add_import']);

  // A part that only holds a file is there to design around: it has no status to reach, no next step and no checks (F-704).
  const row = panel(page).locator('li[data-part="reference"]');
  await expect(row).toContainText('Imported');
  await expect(row).not.toContainText('Planned');
  await expect(page.locator('[data-next-step]')).toHaveCount(0);
  await expect(page.locator('section[data-part="motor_mount"]')).toHaveCount(1);
  await expect(page.locator('section[data-part="reference"]')).toHaveCount(0);
  await expect(panel(page)).toContainText('Nothing of it is printed or checked.');
  await expect(panel(page).getByRole('button', { name: 'Mark as printed…' })).toHaveCount(0);

  // The project keeps its scale, and what is as large as the real thing follows it.
  await expect(panel(page)).toContainText('1 : 7');
  await panel(page).locator('.scale').getByRole('button', { name: 'Change…' }).click();
  const scale = panel(page).getByRole('group', { name: 'Scale of the project', exact: true });
  await scale.getByLabel('Scale', { exact: true }).fill('10');
  await expect(scale).toContainText('Imported files and blueprints at full size follow it too.');
  await scale.getByRole('button', { name: 'Apply' }).click();
  await expect(scale).toHaveCount(0);
  const sizes = () => page.evaluate(() => window.__acwScene!.boxes().map(({ min, max }) => max.map((v, i) => Math.round(v - min[i]!)).join(' × ')));
  await expect.poll(sizes).toContain('66 × 30 × 66');
  expect(errors).toEqual([]);
});

test('one file after the other goes into a part of its own (F-700, F-701, D-03)', async ({ page }) => {
  const { errors } = await start(page);
  const called = (id: string) => panel(page).locator(`li[data-part="${id}"]`);
  for (const [picked, id, name] of [[MOTOR, 'reference', 'Reference'], [WHEEL, 'reference_2', 'Reference 2'], [MOTOR, 'reference_3', 'Reference 3']] as const) {
    await bring(page, picked);
    await model(page).getByLabel('Part').selectOption('New part');
    await model(page).getByRole('button', { name: 'Add' }).click();
    await expect(model(page)).toHaveCount(0);
    await expect(called(id)).toContainText(name);
  }
  for (const [id, name] of [['plate', 'Plate'], ['plate_2', 'Plate 2']] as const) {
    await bring(page, PLATE);
    await outlines(page).getByLabel('Part').selectOption('New part');
    await outlines(page).getByLabel('Height').fill('2');
    await outlines(page).getByRole('button', { name: 'Add' }).click();
    await expect(outlines(page)).toHaveCount(0);
    await expect(called(id)).toContainText(name);
  }
  // Each step says which part it made.
  const labels = ((await sent(page, 'edit_calls')) as { label: string }[]).map(({ label }) => label);
  expect(labels.map((label) => /(Reference|Plate)( \d)?/.exec(label)?.[0])).toEqual(['Reference', 'Reference 2', 'Reference 3', 'Plate', 'Plate 2']);
  expect(errors).toEqual([]);
});

test('a part that only holds a file needs no printer either (F-704)', async ({ page }) => {
  const { errors } = await start(page, '/projects/no-target');
  await bring(page, WHEEL);
  await model(page).getByRole('button', { name: 'Add' }).click();
  await expect(panel(page).locator('li[data-part="reference"]')).toContainText('Imported');
  await expect(page.locator('section[data-part="motor_mount"]')).toContainText('made for no printer yet');
  await expect(page.locator('section[data-part="reference"]')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a badge from an SVG file is engraved into the picked face, as wide as typed (F-701, F-107)', async ({ page }) => {
  const { errors } = await start(page);
  await bring(page, BADGE);
  const form = outlines(page);
  await expect(form).toContainText('badge.svg');
  await expect(form).toContainText('Outlines: 6');
  await expect(form.getByRole('img', { name: 'The outlines in the file' })).toBeVisible();
  // The picture is no wider than the form, which would scroll sideways.
  expect(await form.evaluate((element) => [element, ...element.querySelectorAll('div')].filter((box) => box.clientWidth > 0 && box.scrollWidth > box.clientWidth).length)).toBe(0);
  // The file says how large it is.
  const width = form.getByLabel('Width');
  await expect(width).toHaveValue('30');
  await width.fill('20');
  await expect(form).toContainText('20 × 20 mm in the model');
  // What stays out is named, with what helps.
  await expect(form.locator('li').first()).toBeHidden();
  await form.getByText('Not as drawn: open lines (2), texts (1)').click();
  await expect(form.locator('li')).toHaveText([/^open lines \(2\) .*Stroke to Path/, /^texts \(1\) .*Object to Path/]);
  // Without a face picked there is nowhere to engrave it.
  await form.getByLabel('Part').selectOption('Motor mount');
  await expect(form).toContainText('Pick a flat face in the view.');
  await expect(form.getByRole('button', { name: 'Add' })).toBeDisabled();
  await clickAt(page, [15, 12, 5]);
  await expect(form.getByLabel('Depth')).toHaveValue('0.6');
  await expect(form.getByRole('button', { name: 'Add' })).toBeEnabled();
  await form.getByLabel('Leave out the outline round everything else').check();
  await expect(form.locator('path.out')).toHaveAttribute('d', /^M /);
  await expect(width).toHaveValue('20');
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form).toHaveCount(0);

  const calls = await lastCalls(page);
  expect(calls.map(({ tool }) => tool)).toEqual(['keep_reference', 'add_drawing', 'add_extrude']);
  expect(calls[1]!.input).toMatchObject({ part: 'motor_mount', file: BADGE.file, width_mm: 20, frame: false });
  expect(calls[2]!.input).toMatchObject({ profile: 'drawing_1_sketch', distance_mm: 0.6, operation: 'cut', direction: 'reverse' });
  // The file is listed with its part, and the sketch says what it holds.
  await expect(file(page, 'badge.svg')).toContainText('In Motor mount');
  // The part keeps the outlines, which the list says as the form did.
  await file(page, 'badge.svg').getByRole('button', { name: /^Change source and license/ }).click();
  await expect(file(page, 'badge.svg')).toContainText('the part keeps its outlines');
  await file(page, 'badge.svg').getByRole('button', { name: 'Cancel' }).click();
  await feature(page, 'motor_mount.drawing_1_sketch').click();
  await expect(page.getByText('outlines from a drawing, 20 mm wide')).toBeVisible();
  // One step brings it all, and one takes it back.
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(feature(page, 'motor_mount.drawing_1')).toHaveCount(0);
  await expect(file(page, 'badge.svg')).toHaveCount(0);
  // With the part in view, the width is ready to be typed over.
  await bring(page, BADGE);
  await expect(form.getByLabel('Part')).toHaveValue('motor_mount');
  await expect(width).toBeFocused();
  await page.keyboard.type('25');
  await expect(form).toContainText('25 × 25 mm in the model');
  expect(errors).toEqual([]);
});

test('a carbon plate from a DXF file becomes a part of its own at its size (F-701)', async ({ page }) => {
  const { errors } = await start(page);
  await bring(page, { ...PLATE, drawing: { ...PLATE.drawing, unit_mm: null } });
  const form = outlines(page);
  await expect(form.getByLabel('Width')).toHaveValue('92');
  await expect(form).toContainText('92 × 48 mm in the model');
  await expect(form).toContainText('The file does not name its unit.');
  await expect(form.getByLabel('Part')).toHaveValue('');
  // How thick it is, only the user knows.
  await expect(form.getByRole('button', { name: 'Add' })).toBeDisabled();
  await expect(form.getByLabel('Height')).toBeFocused();
  await form.getByLabel('Height').fill('2');
  await expect(form.getByRole('button', { name: 'Add' })).toBeEnabled();
  await form.getByLabel('Height').press('Enter');
  await expect(form).toHaveCount(0);
  expect((await lastCalls(page)).map(({ tool }) => tool)).toEqual(['create_part', 'keep_reference', 'add_drawing', 'add_extrude']);
  // A part to print, unlike one that only holds a file.
  await expect(panel(page).locator('li[data-part="plate"]')).not.toContainText('Imported');
  const sizes = () => page.evaluate(() => window.__acwScene!.boxes().map(({ min, max }) => max.map((v, i) => Math.round(v - min[i]!)).join(' × ')));
  await expect.poll(sizes).toContain('92 × 48 × 2');
  expect(errors).toEqual([]);
});

test('a drawing without a closed outline says what to do in the drawing program (F-701)', async ({ page }) => {
  await start(page);
  await bring(page, { ...BADGE, drawing: { ...BADGE.drawing, size: [0, 0], inside: null, curves: 0, loops: [] } });
  await expect(outlines(page)).toContainText('The file holds no closed outline the app can use.');
  await expect(outlines(page)).toContainText('Join the ends in your drawing program.');
  await expect(outlines(page).getByLabel('Width')).toHaveCount(0);
  await expect(outlines(page).getByRole('button', { name: 'Add' })).toBeDisabled();
  // Another file takes its place in the same window.
  await page.evaluate((next) => window.__acwMockCore?.pickImport(next), MOTOR);
  await outlines(page).getByRole('button', { name: 'Another file…' }).click();
  await expect(model(page)).toContainText('motor.step');
});

test('a file that cannot come in says so, and leaves the project as it was (F-700)', async ({ page }) => {
  const { errors } = await start(page);
  const reading = page.getByRole('dialog', { name: 'Import a file' });
  await bring(page, { code: 'import_broken', detail: 'the STEP file holds no shape that can be read' });
  await expect(reading.getByRole('alert')).toContainText('The file is damaged.');
  // The app is fine: there is nothing to report.
  await expect(reading.getByRole('button', { name: /report/ })).toHaveCount(0);
  // A model that is fine takes its place, and another one that one's.
  for (const [picked, name] of [[MOTOR, 'motor.step'], [WHEEL, 'wheel.stl']] as const) {
    await page.evaluate((answer) => window.__acwMockCore?.pickImport(answer), picked);
    await page.getByRole('button', { name: 'Another file…' }).click();
    await expect(model(page)).toContainText(name);
  }
  await page.evaluate((answer) => window.__acwMockCore?.pickImport(answer), SIDE_VIEW);
  await page.getByRole('button', { name: 'Another file…' }).click();
  await expect(lay(page)).toContainText('900 × 300 pixels');
  // A dialog that is left alone leaves the form as it was.
  await page.evaluate(() => window.__acwMockCore?.pickImport(null));
  await page.getByRole('button', { name: 'Another file…' }).click();
  await expect(lay(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(lay(page)).toHaveCount(0);

  // And with none picked, there is nothing to do.
  await bring(page, null);
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(await sent(page, 'edit_calls')).toEqual([]);
  expect(errors).toEqual([]);
});

test('a side view scaled by its wheelbase puts both axles at 1:7 of the real car (F-700, F-103)', async ({ page }) => {
  const { errors, outside } = await start(page);
  await bring(page, SIDE_VIEW);
  // The view turns to it, beside the form, and says what to do.
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '1');
  await expect(page.locator('[data-action="viewport.views"]')).toHaveText('View: Front');
  await expect(lay(page)).toContainText('Click the first of two points');
  await expect(lay(page).getByRole('button', { name: 'Add' })).toBeDisabled();
  await clickPx(page, [200, 220]);
  await expect(lay(page)).toContainText('Now click the second point.');
  await clickPx(page, [700, 220]);
  await expect(lay(page)).toContainText('Type how far the two points are apart.');
  // What a click gives is within a pixel or two of the point on the drawing.
  const typed = await Promise.all(['Point 1 X', 'Point 1 Y', 'Point 2 X', 'Point 2 Y'].map((name) => lay(page).getByLabel(name).inputValue()));
  for (const [i, wanted] of [200, 220, 700, 220].entries()) expect(Math.abs(Number(typed[i]) - wanted)).toBeLessThan(2.5);

  // The distance has the focus.
  await page.keyboard.type('3.6');
  await lay(page).getByLabel('Unit of the distance').selectOption('m');
  await lay(page).getByLabel('Scale').fill('7');
  for (const [name, value] of [['Point 1 X', '200'], ['Point 1 Y', '220'], ['Point 2 X', '700'], ['Point 2 Y', '220']] as const) await lay(page).getByLabel(name).fill(value);
  await expect(lay(page)).toContainText('The image is 925.7 × 308.6 mm on the model.');
  await lay(page).getByLabel('Name').fill('Side view');
  await lay(page).getByLabel('Point 1 at Z').fill('47');
  await lay(page).getByRole('button', { name: 'Add' }).click();
  await expect(lay(page)).toHaveCount(0);

  // The ticket: both axles within 0.5 mm of 1:7 of the real value.
  const [front, rear] = [await placeOf(page, [200, 220], 'side_view'), await placeOf(page, [700, 220], 'side_view')];
  for (const [at, wanted] of [[front, [0, 0, 47]], [rear, [3600 / 7, 0, 47]]] as const) {
    for (const i of [0, 1, 2]) expect(Math.abs(at[i]! - wanted[i]!)).toBeLessThan(1e-6);
  }
  await expect(row(page)).toContainText('Side view');
  await expect(file(page, 'side view.png')).toContainText('No source and no license stated');

  // It stands in the modes that show the model to work on, and not on the plate.
  const mode = (name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name }).click();
  await mode('Print prep');
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '0');
  await mode('Assemble');
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '1');
  expect(outside).toEqual([]);
  expect(errors).toEqual([]);
});

test('a form that is cancelled gives the view back (F-109)', async ({ page }) => {
  await start(page);
  await bring(page, SIDE_VIEW);
  await expect(page.locator('[data-action="viewport.views"]')).toHaveText('View: Front');
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '1');
  await lay(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '0');
  await expect(page.locator('[data-action="viewport.views"]')).toHaveText('View: Iso');
});

test('a blueprint is hidden, changed, unlocked and removed from the list (F-704)', async ({ page }) => {
  const { errors } = await start(page, '/projects/traced', 3);
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '1');
  await row(page).getByRole('button', { name: 'Hide the blueprint “Side view”' }).click();
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '0');
  // Hiding changes nothing of the project.
  await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled();
  await row(page).getByRole('button', { name: 'Show the blueprint “Side view”' }).click();
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '1');

  // Locked, a click goes through it.
  await page.keyboard.press('1');
  await clickPx(page, [190, 160]);
  await expect(change(page)).toHaveCount(0);

  await row(page).getByRole('button', { name: 'Change the blueprint “Side view”' }).click();
  await expect(change(page).getByLabel('Distance', { exact: true })).toHaveValue('3600');
  await expect(change(page).getByLabel('Distance', { exact: true })).toBeDisabled();
  await change(page).getByRole('checkbox', { name: /^Locked/ }).uncheck();
  await expect(change(page).getByLabel('Distance', { exact: true })).toBeEnabled();
  await change(page).getByLabel('Opacity').fill('25');
  await change(page).getByRole('button', { name: 'Apply' }).click();
  await expect(change(page)).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => window.__acwScene!.sheets[0]!.opacity_pct)).toBe(25);

  // Unlocked, a click on it opens its form, where the size can be taken anew.
  await clickPx(page, [190, 160]);
  await expect(change(page)).toBeVisible();
  await change(page).getByRole('button', { name: 'Point 2: click it on the image' }).click();
  await clickPx(page, [600, 220]);
  await expect.poll(async () => Number(await change(page).getByLabel('Point 2 X').inputValue())).toBeLessThan(605);
  await page.keyboard.press('Escape');

  await row(page).getByRole('button', { name: 'Remove the blueprint “Side view”' }).click();
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '0');
  await expect(file(page, 'side view.png')).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(row(page)).toBeVisible();
  expect(errors).toEqual([]);
});

test('a blueprint form that is open while the scale changes takes the new one, and never sets the old one again (F-103)', async ({ page }) => {
  const { errors } = await start(page, '/projects/traced', 3);
  const chip = page.getByRole('banner').locator('[data-action="layout.scale"]');
  const scale = panel(page).getByRole('group', { name: 'Scale of the project', exact: true });
  const setTo = async (to: string) => {
    await chip.click();
    await scale.getByLabel('Scale', { exact: true }).fill(to);
    await scale.getByRole('button', { name: 'Apply' }).click();
    await expect(chip).toHaveText(`1:${to}`);
    await page.keyboard.press('Control+1');
  };
  await expect(chip).toHaveText('1:7');
  await setTo('8');
  await row(page).getByRole('button', { name: 'Change the blueprint “Side view”' }).click();
  await change(page).getByRole('checkbox', { name: /^Locked/ }).uncheck();
  await expect(change(page).getByLabel('Scale')).toHaveValue('8');
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(chip).toHaveText('1:7');
  await expect(change(page).getByLabel('Scale')).toHaveValue('7');
  await change(page).getByLabel('Opacity').fill('25');
  await change(page).getByRole('button', { name: 'Apply' }).click();
  await expect(change(page)).toHaveCount(0);
  await expect(chip).toHaveText('1:7');

  // As large as the real thing, the button is still where the forms say that it is: a file goes by it.
  await setTo('1');
  await panel(page).getByRole('button', { name: 'Remove the blueprint “Side view”' }).click();
  await expect(chip).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a file that must not be passed on is said so before the export (F-709)', async ({ page }) => {
  const { errors } = await start(page, '/projects/traced', 3);
  const note = panel(page).getByText('Uses “motor.step”, which you may not pass on.', { exact: false });
  await expect(note).toBeVisible();
  await expect(file(page, 'motor.step')).toContainText('Not to be passed on');
  await file(page, 'motor.step').getByRole('button', { name: 'Change source and license of “motor.step”' }).click();
  const form = file(page, 'motor.step').getByRole('form');
  await expect(form.getByLabel('Source')).toBeFocused();
  await form.getByLabel('License', { exact: true }).fill('CC BY 4.0');
  await form.getByRole('checkbox').check();
  await expect(form).toContainText('The file goes along when you share');
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(form).toHaveCount(0);
  await expect(file(page, 'motor.step')).toContainText('The maker’s download page · CC BY 4.0');
  await expect(note).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(note).toBeVisible();
  expect(errors).toEqual([]);
});

test('a file Git left out is asked for, and picked again it is back (F-709)', async ({ page }) => {
  await start(page, '/projects/cloned', 3);
  // Nobody can show an image that is not there.
  await expect(page.getByRole('status', { name: 'View status' })).toContainText('The image of the blueprint “Side view” cannot be shown.');
  const missing = file(page, 'side view.png').getByText('The project\'s folder does not have this file, or only a changed copy.', { exact: false });
  await expect(missing).toBeVisible();
  await page.evaluate((answer) => window.__acwMockCore?.pickImport(answer), SIDE_VIEW);
  await file(page, 'side view.png').getByRole('button', { name: 'Pick it again…' }).click();
  const back = page.getByRole('dialog', { name: 'Import a file' });
  await expect(back).toContainText('“side view.png” is back in its place.');
  await back.getByRole('button', { name: 'Done' }).click();
  await expect(missing).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-blueprints', '1');
  // There was nothing to undo: the project was right all along.
  await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled();
});

test('a cut names the imported file it goes through, in the colour of a component (F-109, F-700)', async ({ page }) => {
  await start(page, '/projects/traced', 3);
  await page.getByRole('button', { name: 'Section view' }).click();
  const cut = page.getByRole('group', { name: 'Section' }).getByRole('list', { name: 'The cut goes through' });
  await expect(cut).toContainText('motor.step');
  await expect(cut.locator('[data-cut-color="component"]')).toHaveCount(1);
});
