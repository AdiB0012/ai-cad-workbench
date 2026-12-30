import { expect, test, type Page } from '@playwright/test';
import type { CommandName, EditCall, PickedFile } from '../src/lib/core/types';
import { frames, open } from './app';

// A body shaped from blueprints (F-700, F-101; docs/architecture.md, "Files
// brought in"): the user traces its edges on a side and a top view, and the
// body along them shows with its largest distance from the lines. The mocked
// core draws the lines straight and the body as a box; the real one is asked
// in crates/acw-app/tests/traced_body.rs.

/** The side view that the mocked project "traced" has as a blueprint, at 1:7: 500 pixels are 3.6 m of the car. */
const SIDE_VIEW: PickedFile = {
  file: '1fd156ac32deab56b63b12ec4fad3289d2246c0e01591522e7419c1af580f8d5.png',
  name: 'side view.png',
  bytes: 7_031,
  size_px: [900, 300],
  model: null,
  drawing: null,
  restored: false,
};

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const form = (page: Page) => page.getByRole('dialog', { name: /^(Trace|Change) a line$/ });
const body = (page: Page) => page.getByRole('dialog', { name: 'Build a body along lines' });
const files = (page: Page) => panel(page).getByRole('list', { name: 'Imported files' });
const feature = (page: Page, id: string) => page.locator(`[data-feature="body.${id}"]`);
const sent = (page: Page, command: CommandName) => page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);
const lastCalls = async (page: Page) => ((await sent(page, 'edit_calls')) as { calls: EditCall[] }[]).at(-1)!.calls;
const drawn = (page: Page) => page.evaluate(() => window.__acwScene!.traced);

async function start(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder('/projects/traced');
  });
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(files(page)).toContainText('Side view');
  return opened;
}

/** Lays the same picture flat, as a view from above whose middle is at Y 0. */
async function layTopView(page: Page) {
  await page.evaluate((picked) => window.__acwMockCore?.pickImport(picked), SIDE_VIEW);
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Import', exact: true }).click();
  const lay = page.getByRole('dialog', { name: 'Lay an image as a blueprint', exact: true });
  await lay.getByLabel('Shows it from').selectOption('Top');
  for (const [name, value] of [['Point 1 X', '200'], ['Point 1 Y', '150'], ['Point 2 X', '700'], ['Point 2 Y', '150'], ['Distance', '3600'], ['Name', 'Top view']] as const) {
    await lay.getByLabel(name, { exact: true }).fill(value);
  }
  await lay.getByRole('button', { name: 'Add' }).click();
  await expect(lay).toHaveCount(0);
}

/** Clicks the pixels `points` of the blueprint `id`, one after the other. */
async function click(page: Page, id: string, points: [number, number][]) {
  for (const px of points) {
    await frames(page);
    const [x, y] = await page.evaluate(
      ([[px, py], which]) => {
        const { sheet } = window.__acwScene!.sheets.find((s) => s.id === which)!;
        const at = [0, 1, 2].map((i) => sheet.corner_mm[i]! + (sheet.right[i]! * px + sheet.down[i]! * py) * sheet.mm_per_px) as [number, number, number];
        return window.__acwScene!.screenPoint(at);
      },
      [px, id] as const,
    );
    await canvas(page).click({ position: { x, y } });
  }
}

const near = (points: unknown, wanted: [number, number][]) => {
  const at = points as [number, number][];
  expect(at).toHaveLength(wanted.length);
  wanted.forEach((px, i) => px.forEach((v, axis) => expect(Math.abs(at[i]![axis]! - v)).toBeLessThan(2.5)));
};

test('edges traced on two blueprints become a body that says how near it is to them (F-700, F-101)', async ({ page }) => {
  test.setTimeout(120_000);
  const { errors, outside } = await start(page);
  await layTopView(page);

  // The upper edge, into a part of its own.
  await page.locator('[data-action="trace.line.side_view"]').click();
  await expect(form(page)).toContainText('Click points along the upper edge');
  await expect(form(page).getByRole('button', { name: 'Add', exact: true })).toBeDisabled();
  await click(page, 'side_view', [[40, 206], [300, 175]]);
  await expect(form(page)).toContainText('Points: 2');
  // The curve shows before it is added, and follows each point, wherever along the edge it is clicked.
  await expect.poll(async () => (await drawn(page)).lines.length).toBe(1);
  await click(page, 'side_view', [[60, 190]]);
  await expect.poll(async () => (await drawn(page)).lines[0]?.along_mm.length).toBe(3);
  await expect.poll(async () => (await drawn(page)).dots?.at.length).toBe(3);
  // A click on a point takes it away, and one more puts it back.
  await click(page, 'side_view', [[60, 190]]);
  await expect(form(page)).toContainText('Points: 2');
  await click(page, 'side_view', [[60, 190]]);
  await expect(form(page)).toContainText('Points: 3');
  await form(page).getByRole('button', { name: 'Add', exact: true }).click();

  // Nothing is worked out in the window: it sends the pixels.
  await expect.poll(async () => (await sent(page, 'edit_calls')).length).toBeGreaterThan(0);
  const [made, upper] = await lastCalls(page);
  expect(made).toEqual({ tool: 'create_part', input: { part: 'body', name: undefined } });
  expect(upper).toMatchObject({ tool: 'trace_line', input: { part: 'body', id: 'upper_edge', blueprint: 'side_view', edge: 'top' } });
  near((upper!.input as { points_px: unknown }).points_px, [[40, 206], [300, 175], [60, 190]]);

  // It goes on with the lower edge, and ends once the image has no more.
  await expect(form(page)).toContainText('Click points along the lower edge');
  await expect(form(page).getByLabel('Part')).toHaveValue('body');
  await click(page, 'side_view', [[40, 212], [300, 216]]);
  await form(page).getByRole('button', { name: 'Add', exact: true }).click();
  await expect(form(page)).toHaveCount(0);
  await expect(feature(page, 'lower_edge')).toBeVisible();
  // Without a line that says how wide it is, there is no body yet.
  const build = panel(page).getByRole('button', { name: 'Build a body along the lines of “Body”…' });
  await expect(build).toHaveCount(0);

  await page.locator('[data-action="trace.line.top_view"]').click();
  await expect(form(page)).toContainText('Click points along one side');
  await click(page, 'top_view', [[40, 140], [300, 60]]);
  await form(page).getByRole('button', { name: 'Add', exact: true }).click();
  await expect(form(page)).toHaveCount(0);

  // The body follows all three lines, with a wall, open at its end.
  await build.click();
  for (const line of ['Upper edge', 'Lower edge', 'Side edge']) await expect(body(page).getByRole('checkbox', { name: line })).toBeChecked();
  await expect(body(page).getByLabel('Wall thickness')).toHaveValue('1.2');
  await expect(body(page).getByRole('checkbox', { name: 'Where it ends' })).toBeChecked();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(body(page).getByRole('list', { name: 'Largest distance from each line' })).toContainText('Upper edge0.02 mm');
  // The view says it too, on the line, over the ghost.
  await expect.poll(async () => (await drawn(page)).tags.map(({ text }) => text)).toEqual(['0.02 mm away']);
  await body(page).getByRole('button', { name: 'Add a section' }).click();
  await expect(body(page).getByRole('button', { name: 'Add', exact: true })).toBeDisabled();
  // The body stays in view while a section still lacks its name or its place.
  await expect(body(page)).toContainText('A section needs a name and a place.');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await body(page).getByLabel('Section 1, name').fill('Front of cockpit');
  // A click on a drawing places it, and the view names it there.
  await click(page, 'side_view', [[200, 100]]);
  const at = body(page).getByLabel('Section 1, position along the body in mm');
  await expect(at).toHaveValue(/^-?\d+(\.\d)?$/);
  await expect.poll(async () => (await drawn(page)).tags.map(({ text }) => text)).toEqual(['0.02 mm away', 'Front of cockpit']);
  await expect(body(page).getByRole('button', { name: 'Add', exact: true })).toBeEnabled();
  await at.fill('60');
  await body(page).getByLabel('Section 1, shape').selectOption('Boxy');
  await body(page).getByRole('button', { name: 'Add', exact: true }).click();
  await expect(body(page)).toHaveCount(0);
  const call = ((await sent(page, 'edit_call')) as EditCall[]).at(-1)!;
  expect(call).toMatchObject({ tool: 'add_traced_body', input: { part: 'body', id: 'body', wall_mm: 1.2, open: ['end'], sections: [{ id: 'front_of_cockpit', at_mm: 60, shape: 'boxy' }] } });
  expect(call.input).not.toHaveProperty('lines');

  // It is picked, and its properties keep the distance.
  await expect(feature(page, 'body')).toHaveAttribute('aria-selected', 'true');
  await expect(feature(page, 'body_front_of_cockpit')).toBeVisible();
  const properties = panel(page).getByRole('region', { name: 'Properties' });
  await expect(properties.getByRole('list', { name: 'Largest distance from each line' })).toContainText('Lower edge 0.02 mm');
  await expect.poll(async () => (await drawn(page)).tags.length).toBe(1);
  await expect(build).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(feature(page, 'body')).toHaveCount(0);
  await expect(build).toBeVisible();
  expect(outside).toEqual([]);
  expect(errors).toEqual([]);
});

test('a line is drawn anew with its points, and one that turns round says where (F-700, NF-19)', async ({ page }) => {
  const { errors } = await start(page);
  await page.locator('[data-action="trace.line.side_view"]').click();
  await click(page, 'side_view', [[40, 206], [100, 185], [300, 175]]);
  await form(page).getByRole('button', { name: 'Add', exact: true }).click();
  await expect(form(page)).toContainText('lower edge');
  await page.keyboard.press('Escape');
  await expect(form(page)).toHaveCount(0);
  // The lines go out of sight with their blueprint, and come back with it.
  await expect.poll(async () => (await drawn(page)).lines.length).toBe(1);
  await page.locator('[data-action="blueprint.eye.side_view"]').click();
  await expect.poll(async () => (await drawn(page)).lines.length).toBe(0);
  await page.locator('[data-action="blueprint.eye.side_view"]').click();

  await feature(page, 'upper_edge').click();
  await expect.poll(async () => (await drawn(page)).lines[0]?.stands_out).toBe(true);
  await panel(page).getByRole('region', { name: 'Properties' }).getByRole('button', { name: 'Change the line “Body · Upper edge”' }).click();
  await expect(form(page)).toContainText('Points: 3');
  await expect(form(page).getByLabel('What it traces')).toBeDisabled();
  await form(page).getByText('Points as numbers, in pixels').click();
  await expect(form(page).getByLabel('Point 2, Y')).toHaveValue(/^18[3-7]/);
  // Two points above each other: the core refuses the line, and both are marked.
  const first = await form(page).getByLabel('Point 1, X').inputValue();
  await form(page).getByLabel('Point 2, X').fill(first);
  await form(page).getByLabel('Point 2, X').press('Tab');
  await expect(form(page)).toContainText('The line turns round between points 1 and 2');
  await expect.poll(async () => (await drawn(page)).dots?.wrong).toEqual([0, 1]);
  await expect(form(page).locator('li.wrong')).toHaveCount(2);
  // A number that is not on the image goes back.
  await form(page).getByLabel('Point 2, X').fill('9000');
  await form(page).getByLabel('Point 2, X').press('Tab');
  await expect(form(page).getByLabel('Point 2, X')).toHaveValue(first);
  await form(page).getByLabel('Point 2, X').fill('120');
  await form(page).getByLabel('Point 2, X').press('Tab');
  await form(page).getByRole('button', { name: 'Apply' }).click();
  await expect(form(page)).toHaveCount(0);
  const call = ((await sent(page, 'edit_call')) as EditCall[]).at(-1)!;
  expect(call).toMatchObject({ tool: 'trace_line', input: { part: 'body', id: 'upper_edge', edge: 'top' } });
  expect((call.input as { points_px: [number, number][] }).points_px[1]![0]).toBe(120);
  expect(errors).toEqual([]);
});
