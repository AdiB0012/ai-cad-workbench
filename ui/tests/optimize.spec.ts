import { expect, test, type Page } from '@playwright/test';
import { called, open, steps } from './app';

// "Optimize for printing" (F-505, F-506): the tab beside the assistant in
// Print prep. The mocked core finds the ways and the changes (mock-optimize.ts);
// crates/acw-app/tests/optimize.rs has the same on the real kernel.

const right = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Print prep tools' });
const panel = (page: Page) => right(page).getByRole('region', { name: 'Optimize for printing', exact: true });
const card = (page: Page, name: string) => panel(page).getByRole('region', { name, exact: true });
const ways = (page: Page) => panel(page).getByRole('radio');
/** The text of a way to lie, by its place in the list. */
const wayRow = (page: Page, i: number) => panel(page).getByRole('radio').nth(i).locator('xpath=..');
const changes = (page: Page) => card(page, 'Changes').getByRole('checkbox');
const fact = (page: Page, id: string) => panel(page).locator(`[data-fact="${id}"] td`);
const button = (page: Page, name: string | RegExp) => panel(page).getByRole('button', { name, exact: typeof name === 'string' });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const checks = (page: Page, id: string) => page.getByRole('region', { name: 'Checks and history' }).getByRole('region', { name: called(id), exact: true });

async function openPrep(page: Page, part = 'Motor mount') {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  await mode(page, 'Print prep').click();
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: new RegExp(`^${part}`) }).first().click();
  return opened;
}

const optimize = (page: Page) => bar(page).getByRole('button', { name: 'Optimize', exact: true }).click();
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const texts = (page: Page) => card(page, 'Changes').locator('.what');

/** The bolt holes of the motor mount, as if they lay on their side and the part printed best so: it needs support. */
async function withWideHoles(page: Page) {
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    core.checkAs('motor_mount', [
      { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] },
      { check: 'horizontal_hole', status: 'warn', value_mm: 13, limit_mm: 6.35, faces: ['bolt_holes[h1].wall', 'bolt_holes[h2].wall'] },
    ]);
    core.waysAs('motor_mount', { 'base.start': { support_mm3: 1200, support_score: 60, score: 80 }, 'base.end': { score: 70 } });
  });
}

/** A ledge that hangs over as the part lies: upside down it does not. */
const withLedge = (page: Page) =>
  page.evaluate(() =>
    window.__acwMockCore!.waysAs('motor_mount', { 'base.start': { overhang_deg: 90, hangs: ['base.side[front]'], support_mm3: 1200, support_score: 60, score: 70 } }),
  );

test('one click finds what a part needs to print well, and Apply is one step (F-505, F-506)', async ({ page }) => {
  const { errors, outside } = await openPrep(page);
  await withWideHoles(page);
  await optimize(page);
  await expect(page.getByRole('tab', { name: 'Optimize', exact: true })).toHaveAttribute('aria-selected', 'true');
  await expect(panel(page).getByRole('heading', { level: 2 })).toHaveText('Optimize Motor mount for printing');

  // The ways it tried, with the best one picked: here the part lies well already.
  await expect(ways(page)).toHaveCount(4);
  await expect(panel(page)).toContainText('4 ways compared');
  await expect(ways(page).nth(0)).toBeChecked();
  await expect(wayRow(page, 0)).toContainText('As it lies now, as modeled');
  await expect(wayRow(page, 0)).toContainText('Best');
  await expect(wayRow(page, 0)).toContainText('96 of 100 points · No support');

  // Each change with its reason, all ticked, and shown together in the view.
  await expect(texts(page)).toHaveText(['Give Bolt holes a teardrop top', 'Give the edges on the plate a chamfer of 0.4 mm']);
  await expect(card(page, 'Changes')).toContainText('A round top this wide sags without support.');
  await expect(card(page, 'Changes')).toContainText('2 of 2 kept');
  await expect(changes(page).nth(0)).toBeChecked();
  await expect(changes(page).nth(1)).toBeChecked();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(page.getByRole('main')).toContainText('Preview, not applied yet');

  // What the print takes before and after, as the slicer says it.
  await expect(fact(page, 'time')).toHaveText(['34 min 23 s', '26 min 47 s']);
  await expect(fact(page, 'filament')).toHaveText(['9.1 g', '6.7 g']);
  await expect(fact(page, 'support')).toHaveText(['2.4 g', 'none']);
  await expect(fact(page, 'findings')).toHaveText(['1', '0']);
  await expect(card(page, 'Before and after')).toContainText('Bambu Studio · 0.20 mm layers');
  await expect(panel(page)).toContainText('With this, no print check of Motor mount warns any more.');

  await button(page, 'Apply 2 changes').click();
  await expect(panel(page).getByRole('status')).toContainText('Applied. It is one step in the history.');
  await expect(panel(page)).toBeFocused();
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText('Optimize Motor mount for printing');
  await page.getByRole('tab', { name: 'Checks' }).click();
  await expect(checks(page, 'motor_mount').locator('li[data-check="horizontal_hole"]')).toHaveCount(0);
  // One undo takes all of it back, from the panel too.
  await button(page, 'Undo').click();
  await expect(checks(page, 'motor_mount').locator('li[data-check="horizontal_hole"]')).toHaveAttribute('data-status', 'warn');
  await expect(undo(page)).toBeEnabled();
  await expect(panel(page)).not.toContainText('Applied.');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a better way to lie makes a fix needless, and any other can be picked (F-506)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await withLedge(page);
  // Its checks offer it as well.
  await page.getByRole('tab', { name: 'Checks' }).click();
  await checks(page, 'motor_mount').getByRole('button', { name: 'Optimize for printing' }).click();
  await expect(ways(page).nth(1)).toBeChecked();
  await expect(wayRow(page, 1)).toContainText('Lay it on base.end');
  await expect(texts(page)).toHaveText(['Give the edges on the plate a chamfer of 0.4 mm']);
  await expect(button(page, 'Apply 2 changes')).toBeEnabled();
  await expect(fact(page, 'findings')).toHaveText(['1', '0']);

  // As it lies the warning stays, and the app says so.
  await ways(page).nth(0).check();
  await expect(wayRow(page, 0)).toContainText('1 warning stays');
  await expect(panel(page)).toContainText('1 print warning stays. Its row in Checks says what it is.');
  // No change helps there. What is only good practice is on offer, and without it there is nothing to apply.
  await expect(card(page, 'Changes')).toContainText('0 of 1 kept');
  await expect(button(page, 'Apply 0 changes')).toBeDisabled();
  await expect(card(page, 'As it is')).toBeVisible();
  await expect(canvas(page)).not.toHaveAttribute('data-ghost', '1');
  await changes(page).nth(0).check();
  await expect(button(page, 'Apply 1 change')).toBeEnabled();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');

  await ways(page).nth(1).check();
  // Going back to the best way has its changes as they were left.
  await button(page, 'Apply 2 changes').click();
  const row = checks(page, 'motor_mount');
  await expect(row.locator('li[data-check="overhang"]')).toHaveAttribute('data-status', 'pass');
  await expect(row.locator('li[data-check="orientation"]')).toContainText('It lies on base.end');
  expect(errors).toEqual([]);
});

test('a part that is good says so and changes nothing (F-505)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await page.evaluate(() => window.__acwMockCore!.waysAs('motor_mount', { 'base.end': { score: 60 } }));
  await optimize(page);
  await expect(panel(page).getByRole('status').first()).toContainText('Motor mount is already good to print. Nothing has to change.');
  // Good practice is on offer, and nothing of it is ticked.
  await expect(panel(page)).toContainText('Tick it if you want it.');
  await expect(changes(page)).toHaveCount(1);
  await expect(changes(page).nth(0)).not.toBeChecked();
  await expect(button(page, /^Apply/)).toBeDisabled();
  await expect(canvas(page)).not.toHaveAttribute('data-ghost', '1');
  await button(page, 'Close').click();
  await expect(button(page, 'Optimize for printing')).toBeVisible();
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText('Set plate_h');
  expect(errors).toEqual([]);
});

test('the main load is named in the panel, and the search goes by it (F-506)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await withWideHoles(page);
  await optimize(page);
  const load = panel(page).getByRole('combobox', { name: 'Main load' });
  await expect(load).toHaveValue('auto');
  await expect(panel(page)).toContainText('Name the axis the part is pulled or pushed along');
  await load.focus();
  await load.selectOption('Z');
  // The axis is a step of its own, and the ways are tried anew.
  await expect(button(page, 'Apply 2 changes')).toBeEnabled();
  await expect(load).toHaveValue('Z');
  await expect(load).toBeFocused();
  await expect(panel(page)).toContainText('The inside corners across this load are rounded');
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText('Main load of Motor mount: Along Z');
  expect(errors).toEqual([]);
});

test('a search that ends without a way can be started again (F-505)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await withWideHoles(page);
  await page.evaluate(() => window.__acwMockCore!.optimizeAs([], 'WORKER_CRASHED: the geometry worker stopped', 0));
  await optimize(page);
  await expect(panel(page).getByRole('status')).toContainText('The app could not work out how to print Motor mount best.');
  await page.evaluate(() => window.__acwMockCore!.optimizeAs([]));
  await button(page, 'Optimize for printing').click();
  await expect(button(page, 'Apply 2 changes')).toBeEnabled();
  expect(errors).toEqual([]);
});

test('the preview waits in another mode, and holds other changes back (F-209, F-505)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await withWideHoles(page);
  await optimize(page);
  await expect(button(page, 'Apply 2 changes')).toBeEnabled();

  // The tab of the assistant: the card over the model says what the ghost is.
  await page.getByRole('tab', { name: 'Assistant', exact: true }).click();
  const waits = page.getByRole('main').getByRole('region', { name: 'Optimize for printing' });
  await expect(waits).toContainText('Motor mount is being optimized for printing. The preview shows the changes.');
  await expect(right(page)).toContainText('Locked while an optimization is in the preview.');
  await mode(page, 'Design').click();
  await expect(waits).toBeVisible();
  await waits.getByRole('button', { name: 'Show', exact: true }).click();
  await expect(mode(page, 'Print prep')).toHaveAttribute('aria-pressed', 'true');
  await expect(waits).toHaveCount(0);
  await expect(changes(page)).toHaveCount(2);

  // A name shows as text, also in what is left alone.
  await button(page, 'Discard').click();
  await expect(panel(page)).toBeFocused();
  await expect(canvas(page)).not.toHaveAttribute('data-ghost', '1');
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    core.optimizeAs(
      [{ kind: 'shared', feature: 'base', field: 'height', mm: 4, expression: 'base_t', parts: ['spur_gear'], layout: false }],
      'WORKER_CRASHED: the geometry worker <b>stopped</b>',
    );
  });
  await button(page, 'Optimize for printing').click();
  await expect(card(page, 'Left as it is')).toContainText('Spur gear goes by base_t too.');
  await expect(panel(page).getByRole('status').first()).toContainText('Something went wrong, so not everything was tried. The geometry worker <b>stopped</b>.');
  await expect(ways(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the palette starts it, and the panel speaks German (NF-19, NF-20)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await withWideHoles(page);
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Find the best way to lay Motor mount down');
  await page.keyboard.press('Enter');
  await expect(changes(page)).toHaveCount(2);
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog').getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  const german = page.getByRole('region', { name: 'Für den Druck optimieren', exact: true });
  await expect(german.getByRole('button', { name: '2 Änderungen übernehmen' })).toBeEnabled();
  await expect(german).toContainText('Motor mount');
  expect(errors).toEqual([]);
});
