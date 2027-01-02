import { expect, test, type Page } from '@playwright/test';
import { called, open, steps } from './app';

// The issues panel shows each part's print checks against its target with
// green, yellow and red badges, and a finding's Show button selects its
// faces and frames them in the viewport (F-504, F-802). The mocked core
// checks a box as the core would: nothing hangs over, and its walls are
// 4 mm thick.

const panel = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const part = (page: Page, id: string) => panel(page).getByRole('region', { name: called(id), exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

/** The background colour of a row's badge. */
function badge(page: Page, id: string, check: string) {
  return part(page, id)
    .locator(`li[data-check="${check}"] .badge`)
    .evaluate((el) => getComputedStyle(el).backgroundColor);
}

/** A CSS colour token of the page, as the browser computes it. */
function token(page: Page, name: string) {
  return page.evaluate((name) => {
    const probe = document.createElement('span');
    probe.style.background = `var(${name})`;
    document.body.append(probe);
    const colour = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return colour;
  }, name);
}

test('each part shows its checks against its target with a green badge', async ({ page }) => {
  const { errors, outside } = await open(page);
  await expect(panel(page)).toContainText('No checks have run yet.');
  await openGearbox(page);

  for (const id of ['motor_mount', 'spur_gear']) {
    await expect(part(page, id)).toContainText('Checked against Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate');
    const row = part(page, id).locator('li[data-check="overhang"]');
    await expect(row).toHaveAttribute('data-status', 'pass');
    await expect(row).toContainText('Overhangs');
    await expect(row).toContainText('Nothing hangs free more than 45° from vertical.');
    await expect(row).toContainText('Pass');
    // A passing check names no faces, so it has nothing to show. Its limit
    // still has a reason (F-208).
    await expect(row.getByRole('button')).toHaveText(['Why?']);
    const wall = part(page, id).locator('li[data-check="min_wall"]');
    await expect(wall).toHaveAttribute('data-status', 'pass');
    await expect(wall).toContainText('Minimum wall');
    await expect(wall).toContainText('Within a layer the thinnest wall is 4.00 mm; from 0.84 mm a wall prints well.');
    const detail = part(page, id).locator('li[data-check="smallest_feature"]');
    await expect(detail).toHaveAttribute('data-status', 'pass');
    await expect(detail).toContainText('Smallest feature');
    await expect(detail).toContainText('Within a layer the thinnest detail is 4.00 mm; the nozzle draws down to 0.40 mm.');
  }
  expect(await badge(page, 'motor_mount', 'overhang')).toBe(await token(page, '--ok'));
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a warning shows yellow, and Show selects its face and frames it (F-504)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['base.side[front]'] },
    ]),
  );
  const row = part(page, 'motor_mount').locator('li[data-check="overhang"]');
  await expect(row).toHaveAttribute('data-status', 'warn');
  await expect(row).toContainText('Overhang 90°');
  await expect(row).toContainText('base.side[front] hangs over more than 45° from vertical and may need support.');
  await expect(row).toContainText('Warning');
  expect(await badge(page, 'motor_mount', 'overhang')).toBe(await token(page, '--warn'));

  // The motor mount's front face runs along y = -20 mm, from x 0 to 60.
  const centre: [number, number, number] = [30, -20, 2];
  const before = await page.evaluate((at) => window.__acwScene?.screenPoint(at), centre);
  await row.getByRole('button', { name: 'Show' }).click();
  const selection = page.getByRole('region', { name: 'Selection' });
  await expect(selection.getByRole('listitem')).toHaveText(['Motor mount: base.side[front]']);
  const sent = await page.evaluate(
    () => window.__acwMockCore?.calls.filter((c) => c.command === 'selection_set').map((c) => c.args) ?? [],
  );
  expect(sent).toEqual([{ target: { face: { handle: expect.stringMatching(/^[0-9a-f]{64}$/), face: 2, part: 'motor_mount' } }, add: false }]);
  // The view turned to the face: its middle is now in the middle of the canvas.
  const box = (await canvas(page).boundingBox())!;
  const after = (await page.evaluate((at) => window.__acwScene?.screenPoint(at), centre))!;
  expect(after).not.toEqual(before);
  expect(Math.abs(after[0] - box.width / 2)).toBeLessThan(2);
  expect(Math.abs(after[1] - box.height / 2)).toBeLessThan(2);

  // The palette lists the Show button too (NF-20).
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_clear'));
  await expect(selection).toHaveCount(0);
  await page.keyboard.press('Control+K');
  await page
    .getByRole('dialog', { name: 'Command palette' })
    .getByRole('combobox')
    .fill('Show the faces of motor_mount that the Overhangs check names');
  await page.keyboard.press('Enter');
  await expect(selection.getByRole('listitem')).toHaveText(['Motor mount: base.side[front]']);
  expect(errors).toEqual([]);
});

test('holes, bridges and islands name their faces, and what a part has none of shares one line (F-504)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  // A plain box has none of these: one line says so.
  const rows = part(page, 'motor_mount').locator('li[data-check]');
  const nothing = part(page, 'motor_mount').locator('li[data-check="nothing"]');
  await expect(nothing).toContainText('Also checked');
  await expect(nothing).toContainText('The part has none of these: Horizontal holes, Bridges, Floating islands, Trapped support.');
  await expect(nothing.locator('.status')).toHaveText('Pass');
  await expect(part(page, 'motor_mount').locator('li[data-check="bridge"]')).toHaveCount(0);

  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] },
      { check: 'horizontal_hole', status: 'warn', value_mm: 13, limit_mm: 6.35, faces: ['base.side[front]'] },
      { check: 'bridge', status: 'pass', value_mm: 8, limit_mm: 10, faces: [] },
      { check: 'island', status: 'fail', count: 1, faces: ['base.start'] },
      { check: 'trapped_volume', status: 'pass', count: 0, faces: [] },
    ]),
  );
  await expect(rows).toHaveCount(6);
  const hole = part(page, 'motor_mount').locator('li[data-check="horizontal_hole"]');
  await expect(hole).toContainText('Horizontal hole 13.00 mm');
  await expect(hole).toContainText('base.side[front] lies on its side and is 13.00 mm wide. Above 6.35 mm the top sags without support.');
  expect(await badge(page, 'motor_mount', 'horizontal_hole')).toBe(await token(page, '--warn'));
  // A bridge that was measured keeps its own row.
  await expect(part(page, 'motor_mount').locator('li[data-check="bridge"]')).toContainText('The longest bridge spans 8.00 mm');
  const island = part(page, 'motor_mount').locator('li[data-check="island"]');
  await expect(island).toContainText('Floating island');
  await expect(island.locator('.status')).toHaveText('Fail');
  expect(await badge(page, 'motor_mount', 'island')).toBe(await token(page, '--bad'));
  await expect(nothing).toContainText('The part has none of these: Trapped support.');

  await hole.getByRole('button', { name: 'Show' }).click();
  const selected = page.getByRole('region', { name: 'Selection' }).getByRole('listitem');
  await expect(selected).toHaveText(['Motor mount: base.side[front]']);
  // An underside shows from nowhere above, so the view goes below it: a click in the middle picks it.
  await island.getByRole('button', { name: 'Show' }).click();
  await expect(selected).toHaveText(['Motor mount: base.start']);
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_clear'));
  await expect(selected).toHaveCount(0);
  await canvas(page).click();
  await expect(selected).toHaveText(['Motor mount: base.start']);
  expect(errors).toEqual([]);
});

test('a sharp corner is a note: it names its faces and leaves the part green (F-504)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] },
      { check: 'horizontal_hole', status: 'pass', limit_mm: 6.35, faces: [] },
      { check: 'bridge', status: 'pass', limit_mm: 10, faces: [] },
      { check: 'island', status: 'pass', count: 0, faces: [] },
      { check: 'trapped_volume', status: 'pass', count: 0, faces: [] },
      { check: 'min_wall', status: 'pass', value_mm: 4, limit_mm: 0.84, faces: [] },
      { check: 'smallest_feature', status: 'pass', value_mm: 4, limit_mm: 0.4, faces: [] },
      { check: 'sharp_corner', status: 'note', count: 1, faces: ['base.end', 'base.side[front]'] },
      { check: 'build_volume', status: 'pass', size_mm: [60, 40, 4], usable_mm: [256, 256, 250] },
    ]),
  );
  const corner = part(page, 'motor_mount').locator('li[data-check="sharp_corner"]');
  await expect(corner).toHaveAttribute('data-status', 'note');
  await expect(corner).toContainText('base.end, base.side[front] meet at sharp inside corners across the main load');
  await expect(corner.locator('.status')).toHaveText('Note');
  await expect(corner.getByRole('button', { name: 'Show' })).toBeVisible();
  // The badge of the row is empty, that of the part green, and the part counts as Checked.
  expect(await corner.locator('.badge').evaluate((el) => getComputedStyle(el).backgroundColor)).toBe('rgba(0, 0, 0, 0)');
  const head = part(page, 'motor_mount').locator('.head .badge');
  expect(await head.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe(await token(page, '--ok'));
  const parts = page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('region', { name: 'Parts' });
  await expect(parts.locator('.status')).toHaveText(['Checked', 'Checked']);
  expect(errors).toEqual([]);
});

test('a failure shows red', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('spur_gear', [
      { check: 'overhang', status: 'pass', angle_deg: 30, limit_deg: 45, faces: [] },
      { check: 'build_volume', status: 'fail', excess_mm: [12, 0, 5] },
    ]),
  );
  const fail = part(page, 'spur_gear').locator('li[data-check="build_volume"]');
  await expect(fail).toHaveAttribute('data-status', 'fail');
  await expect(fail).toContainText('Too big for the printer');
  await expect(fail).toContainText('Too big by 12.00 mm along X and 5.00 mm along Z.');
  await expect(fail).toContainText('Fail');
  expect(await badge(page, 'spur_gear', 'build_volume')).toBe(await token(page, '--bad'));
  await expect(part(page, 'spur_gear').locator('li[data-check="overhang"]')).toContainText(
    'The steepest overhang is 30° from vertical; up to 45° prints without support.',
  );
});

/** A motor mount whose slab hangs over at `angle`, with nothing else to say. */
async function hangOver(page: Page, angle: number, faces = ['base.side[front]']) {
  await page.evaluate(
    ([angle, faces]) =>
      window.__acwMockCore?.checkAs('motor_mount', [
        { check: 'overhang', status: 'warn', angle_deg: angle, limit_deg: 45, faces },
        { check: 'horizontal_hole', status: 'pass', limit_mm: 6.35, faces: [] },
        { check: 'bridge', status: 'pass', limit_mm: 10, faces: [] },
        { check: 'island', status: 'pass', count: 0, faces: [] },
        { check: 'trapped_volume', status: 'pass', count: 0, faces: [] },
        { check: 'min_wall', status: 'pass', value_mm: 4, limit_mm: 0.84, faces: [] },
        { check: 'smallest_feature', status: 'pass', value_mm: 4, limit_mm: 0.4, faces: [] },
        { check: 'build_volume', status: 'pass', size_mm: [60, 40, 4], usable_mm: [256, 256, 250] },
      ]),
    [angle, faces] as const,
  );
}

test('a warning can be accepted with a reason, and the part goes on to the slicer (F-900)', async ({ page }, info) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await hangOver(page, 60);
  const project = page.getByRole('complementary', { name: 'Project', exact: true });
  const status = project.getByRole('region', { name: 'Parts' }).locator('.status').first();
  await expect(status).toHaveText('Modeled · 1 warning');

  const row = part(page, 'motor_mount').locator('li[data-check="overhang"]');
  await row.getByRole('button', { name: 'Accept…' }).click();
  const form = row.getByRole('group', { name: 'Accept a warning of Motor mount' });
  const reason = form.getByRole('textbox', { name: 'Why it is fine (optional)' });
  await expect(reason).toBeFocused();
  await expect(reason).toHaveAttribute('placeholder', 'Such as: print it with supports');
  // Escape closes it, and nothing is accepted.
  await reason.press('Escape');
  await expect(form).toHaveCount(0);
  await expect(row).toBeFocused();
  await expect(row).toHaveAttribute('data-status', 'warn');

  await row.getByRole('button', { name: 'Accept…' }).click();
  await reason.fill('  print it with supports ');
  await page.screenshot({ path: info.outputPath('accept.png') });
  await reason.press('Enter');
  await expect(row).toHaveAttribute('data-status', 'accepted');
  await expect(row).toBeFocused();
  await expect(row).toContainText('Overhang 60°');
  await expect(row).toContainText('You accepted this: “print it with supports”. Turn supports on in the slicer.');
  await expect(row.locator('.status')).toHaveText('Accepted');
  await expect(status).toHaveText('Checked · 1 accepted');
  // The part's own badge is green again: an accepted warning holds nothing.
  const head = part(page, 'motor_mount').locator('.head .badge');
  expect(await head.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe(await token(page, '--ok'));
  const sent = await page.evaluate(
    () => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args) ?? [],
  );
  expect(sent).toEqual([
    {
      tool: 'accept_warning',
      input: { part: 'motor_mount', check: 'overhang', reason: 'print it with supports' },
      label: 'Accept a warning of Motor mount: Overhangs',
      based_on: expect.any(Number),
    },
  ]);

  // The file for the slicer makes it Print-ready, and says to turn supports on.
  await project.getByRole('button', { name: 'Export Motor mount' }).click();
  await page.getByRole('menu', { name: 'Export Motor mount' }).getByRole('menuitem', { name: /^For the slicer/ }).click();
  await expect(status).toHaveText('Print-ready · 1 accepted');
  const settings = 'Turn supports on in the slicer. Set “Threshold angle” to 44 there and switch “Remove small overhangs” off (shown with “Advanced” on).';
  await expect(project.getByText(settings)).toBeVisible();
  await page.screenshot({ path: info.outputPath('accepted.png') });
  // Print prep says so too, beside the printer.
  await page.keyboard.press('Control+3');
  await expect(page.getByRole('region', { name: 'Printer', exact: true })).toContainText(settings);
  await page.keyboard.press('Control+1');

  // A steeper one is a new finding: the warning is back.
  await hangOver(page, 75);
  await expect(row).toHaveAttribute('data-status', 'warn');
  await expect(status).toHaveText('Modeled · 1 warning');
  // The one the user saw stays accepted.
  await hangOver(page, 60);
  await expect(status).toHaveText('Print-ready · 1 accepted');
  // One undo takes the acceptance back.
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(row).toHaveAttribute('data-status', 'warn');
  await expect(status).toHaveText('Modeled · 1 warning');
  expect(errors).toEqual([]);
});

/** ACW-281 (F-900, F-504): the user's word on the whole part. What supports hold is no open finding, and a thin wall stays one. */
test('a part the user prints with supports keeps only what supports do not solve', async ({ page }, info) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { results } = (await core.invoke('project_snapshot')).slices.checks!.find((row) => row.part === 'motor_mount')!;
    const found = [
      { check: 'overhang' as const, status: 'warn' as const, angle_deg: 62, limit_deg: 45, faces: ['base.side[front]'] },
      { check: 'island' as const, status: 'fail' as const, count: 1, faces: ['base.end'] },
      { check: 'min_wall' as const, status: 'warn' as const, value_mm: 0.6, limit_mm: 0.84, faces: ['base.side[left]'] },
    ];
    core.checkAs('motor_mount', results.map((passed) => found.find(({ check }) => check === passed.check) ?? passed));
  });
  const mount = part(page, 'motor_mount');
  const row = (check: string) => mount.locator(`li[data-check="${check}"]`);
  const signs = page.locator('.label.sign');
  await expect(signs).toHaveCount(3);
  await page.screenshot({ path: info.outputPath('without.png') });
  await mount.getByRole('button', { name: 'I print this part with supports' }).click();

  // The signs of both are gone. Their rows stay, with what was found.
  await expect(signs).toHaveCount(1);
  await expect(row('overhang')).toContainText('Overhang 62°');
  await expect(row('overhang')).toContainText('Supports hold this.');
  for (const check of ['overhang', 'island']) {
    await expect(row(check)).toHaveAttribute('data-status', 'accepted');
    await expect(row(check).locator('.status')).toHaveText('With supports');
    // The part's own row takes it back, and nothing is left to mend.
    await expect(row(check).getByRole('button', { name: /^(Accept…|Take back|Fix…)$/ })).toHaveCount(0);
  }
  await expect(row('min_wall')).toHaveAttribute('data-status', 'warn');
  const project = page.getByRole('complementary', { name: 'Project', exact: true });
  const status = project.getByRole('region', { name: 'Parts' }).locator('.status').first();
  await expect(status).toHaveText('Modeled · 1 warning · 2 accepted');
  await expect(row('with_supports')).toContainText('You print this part with supports');
  await expect(row('with_supports')).toContainText('Set “Threshold angle” to 44 there');
  await expect(mount).toBeFocused();
  await page.screenshot({ path: info.outputPath('with.png') });

  // With the wall accepted it goes on to the slicer.
  await row('min_wall').getByRole('button', { name: 'Accept…' }).click();
  await page.keyboard.press('Enter');
  await expect(status).toHaveText('Checked · 3 accepted');

  // Taken back, both count again.
  await row('with_supports').getByRole('button', { name: 'Take back' }).click();
  await expect(row('island')).toHaveAttribute('data-status', 'fail');
  await expect(row('with_supports')).toHaveCount(0);
  await expect(signs).toHaveCount(2);
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(row('island')).toHaveAttribute('data-status', 'accepted');
  expect(errors).toEqual([]);
});

/** F-900: a reason typed for one finding never goes to a worse one. */
test('an open Accept form closes once the model changes', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await hangOver(page, 60);
  const row = part(page, 'motor_mount').locator('li[data-check="overhang"]');
  const form = row.getByRole('group', { name: 'Accept a warning of Motor mount' });
  await row.getByRole('button', { name: 'Accept…' }).click();
  await form.getByRole('textbox').fill('print it with supports');
  const project = page.getByRole('complementary', { name: 'Project', exact: true });
  const expression = project.getByRole('textbox', { name: 'Expression of base_t' });
  await expression.fill('5 mm');
  await expression.press('Enter');
  await expect(form).toHaveCount(0);
  await expect(row).toHaveAttribute('data-status', 'warn');
  // The focus stays where the user works.
  await expect(expression).toBeFocused();

  // Opened again, it starts empty. An undo closes it too, and what had the
  // focus in it gives it to the row.
  await row.getByRole('button', { name: 'Accept…' }).click();
  await expect(form.getByRole('textbox')).toHaveValue('');
  await form.getByRole('button', { name: 'Cancel' }).focus();
  await page.keyboard.press('Control+Z');
  await expect(form).toHaveCount(0);
  await expect(row).toBeFocused();
  await expect(row).toHaveAttribute('data-status', 'warn');
  expect(errors).toEqual([]);
});

test('an accepted warning can be taken back, from the palette too, and a failure has no Accept (F-900, AD-17)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await hangOver(page, 60);
  const row = part(page, 'motor_mount').locator('li[data-check="overhang"]');
  const palette = async (action: string) => {
    await page.keyboard.press('Control+K');
    await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill(action);
    await page.keyboard.press('Enter');
  };
  // The palette opens the form too (NF-20). A reason is optional.
  await palette('Accept the warning of the Overhangs check, so motor_mount can go on to print');
  await expect(row.getByRole('textbox', { name: 'Why it is fine (optional)' })).toBeFocused();
  await row.getByRole('button', { name: 'Accept', exact: true }).click();
  await expect(row).toContainText('You accepted this. Turn supports on in the slicer.');
  await palette('Let the warning of the Overhangs check hold motor_mount back again');
  await expect(row).toHaveAttribute('data-status', 'warn');
  await expect(row.getByRole('button', { name: 'Accept…' })).toBeVisible();
  await row.getByRole('button', { name: 'Accept…' }).click();
  await row.getByRole('button', { name: 'Cancel' }).click();
  await expect(row).toBeFocused();

  // Too big for the printer is a failure, and a sharp corner only a note.
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] },
      { check: 'build_volume', status: 'fail', excess_mm: [4, 0, 0], size_mm: [260, 40, 4], usable_mm: [256, 256, 250] },
      { check: 'sharp_corner', status: 'note', count: 1, faces: ['base.side[front]'] },
    ]),
  );
  await expect(part(page, 'motor_mount').locator('li[data-check="build_volume"]')).toHaveAttribute('data-status', 'fail');
  await expect(part(page, 'motor_mount').getByRole('button', { name: 'Accept…' })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a detail thinner than the nozzle shows red, and Show selects it (F-504)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] },
      { check: 'min_wall', status: 'warn', value_mm: 0.3, limit_mm: 0.84, faces: ['base.side[front]'] },
      { check: 'smallest_feature', status: 'fail', value_mm: 0.3, limit_mm: 0.4, faces: ['base.side[front]'] },
    ]),
  );
  const fail = part(page, 'motor_mount').locator('li[data-check="smallest_feature"]');
  await expect(fail).toHaveAttribute('data-status', 'fail');
  await expect(fail).toContainText('Detail 0.30 mm');
  await expect(fail).toContainText(
    "base.side[front] is thinner than the nozzle's 0.40 mm, 0.30 mm at the thinnest, and does not print.",
  );
  await expect(fail).toContainText('Fail');
  expect(await badge(page, 'motor_mount', 'smallest_feature')).toBe(await token(page, '--bad'));
  const warn = part(page, 'motor_mount').locator('li[data-check="min_wall"]');
  await expect(warn).toContainText('Wall 0.30 mm');
  expect(await badge(page, 'motor_mount', 'min_wall')).toBe(await token(page, '--warn'));

  await fail.getByRole('button', { name: 'Show' }).click();
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText([
    'Motor mount: base.side[front]',
  ]);
  expect(errors).toEqual([]);
});

test('a check the target cannot measure shows an empty badge and why', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const reason =
    'the line width of the Voron 2.4 with a 0.4 mm nozzle is not known, so its minimum wall of 2 perimeters has no length';
  await page.evaluate(
    (reason) =>
      window.__acwMockCore?.checkAs(
        'spur_gear',
        [
          { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] },
          { check: 'smallest_feature', status: 'pass', value_mm: 4, limit_mm: 0.4, faces: [] },
        ],
        [{ check: 'min_wall', reason }],
      ),
    reason,
  );
  const row = part(page, 'spur_gear').locator('li[data-check="min_wall"]');
  await expect(row).toHaveAttribute('data-status', 'not_checked');
  await expect(row).toContainText('Minimum wall');
  await expect(row).toContainText(`Not checked: ${reason}.`);
  await expect(row.locator('.status')).toHaveText('Not checked');
  await expect(row.getByRole('button')).toHaveCount(0);
  expect(await row.locator('.badge').evaluate((el) => getComputedStyle(el).backgroundColor)).toBe('rgba(0, 0, 0, 0)');
  // What did run passes, but a check that did not run keeps the part from showing green.
  const head = part(page, 'spur_gear').locator('.head .badge');
  expect(await head.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe('rgba(0, 0, 0, 0)');
  // A warning still shows, whatever did not run.
  await page.evaluate(
    (reason) =>
      window.__acwMockCore?.checkAs(
        'spur_gear',
        [
          { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['gear.end'] },
          { check: 'smallest_feature', status: 'pass', value_mm: 4, limit_mm: 0.4, faces: [] },
        ],
        [{ check: 'min_wall', reason }],
      ),
    reason,
  );
  await expect(part(page, 'spur_gear').locator('li[data-check="overhang"]')).toHaveAttribute('data-status', 'warn');
  expect(await head.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe(await token(page, '--warn'));
  expect(errors).toEqual([]);
});

test('a part that grows past the printer turns red at once, with the excess per axis (F-802, AC-14)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const row = part(page, 'motor_mount').locator('li[data-check="build_volume"]');
  await expect(row).toHaveAttribute('data-status', 'pass');
  await expect(row).toContainText('Fits the printer');
  await expect(row).toContainText('The part measures 60 × 40 × 4 mm and fits the printer’s 256 × 256 × 250 mm.');
  expect(await badge(page, 'motor_mount', 'build_volume')).toBe(await token(page, '--ok'));

  // The plate grows to 260 mm, past the P1S's 250 mm of height.
  const project = page.getByRole('complementary', { name: 'Project', exact: true });
  const expression = project.getByRole('group', { name: 'base_t' }).getByRole('textbox', { name: 'Expression of base_t' });
  await expression.fill('260 mm');
  await expression.press('Enter');
  await expect(row).toHaveAttribute('data-status', 'fail');
  await expect(row).toContainText('Too big for the printer');
  await expect(row).toContainText('Too big by 10.00 mm along Z. The part measures 60 × 40 × 260 mm; the printer takes 256 × 256 × 250 mm.');
  await expect(row).toContainText('Fail');
  expect(await badge(page, 'motor_mount', 'build_volume')).toBe(await token(page, '--bad'));
  // The change stands: a finding never blocks it (AD-17).
  await expect(expression).toHaveValue('260 mm');
  // The other part still fits.
  await expect(part(page, 'spur_gear').locator('li[data-check="build_volume"]')).toHaveAttribute('data-status', 'pass');

  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(row).toHaveAttribute('data-status', 'pass');
  expect(errors).toEqual([]);
});

/** The card with the fixes of a finding, over the model. */
const card = (page: Page) => page.getByRole('region', { name: 'Fixes for a print check' });
const fixes = (page: Page) => card(page).getByRole('list', { name: 'Fixes' }).getByRole('listitem');

/** The bolt holes of the motor mount, as if they lay on their side. */
async function withWideHoles(page: Page) {
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] },
      { check: 'horizontal_hole', status: 'warn', value_mm: 13, limit_mm: 6.35, faces: ['bolt_holes[h1].wall', 'bolt_holes[h2].wall'] },
    ]),
  );
}

test('two clicks fix a finding: Fix… previews the first fix, and Apply takes it (F-505)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  await withWideHoles(page);
  const row = part(page, 'motor_mount').locator('li[data-check="horizontal_hole"]');
  await expect(row.getByRole('button')).toHaveText(['Why?', 'Show', 'Fix…', 'Accept…']);
  // What passes has nothing to fix.
  await expect(part(page, 'spur_gear').getByRole('button', { name: 'Fix…' })).toHaveCount(0);
  await row.getByRole('button', { name: 'Fix…' }).click();

  // What was found, the fixes, and what the check says after each.
  await expect(card(page)).toBeFocused();
  await expect(card(page).getByRole('heading', { level: 3 })).toHaveText('Motor mount: Horizontal hole 13.00 mm');
  await expect(card(page)).toContainText('Above 6.35 mm the top sags without support.');
  await expect(fixes(page)).toHaveCount(2);
  await expect(fixes(page).nth(0)).toContainText('Give Bolt holes a teardrop top');
  await expect(fixes(page).nth(0)).toContainText('The check passes then');
  await expect(fixes(page).nth(1)).toContainText('Give Bolt holes a flat top');
  await expect(card(page).getByRole('status')).toContainText('no check finds anything new');
  // The first one is in the preview already, and nothing is kept yet.
  await expect(fixes(page).nth(0)).toHaveAttribute('aria-current', 'true');
  await expect(card(page).getByRole('region', { name: 'Preview' })).toContainText('Bolt holes');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(row).toHaveAttribute('data-status', 'warn');
  await expect(row.getByRole('button', { name: 'Fix…' })).toBeDisabled();

  await card(page).getByRole('button', { name: 'Apply fix' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect(row).toHaveCount(0);
  await expect(part(page, 'motor_mount').locator('li[data-check="nothing"]')).toContainText('Horizontal holes');
  // The card had the focus; the part's checks have it now.
  await expect(part(page, 'motor_mount')).toBeFocused();
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page)).toHaveText(['Give Bolt holes a teardrop top', 'Set plate_h', 'Set base_t']);
  // One undo takes all of it back.
  await page.getByRole('button', { name: 'Undo' }).click();
  await page.getByRole('tab', { name: 'Checks' }).click();
  await expect(row).toHaveAttribute('data-status', 'warn');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a finding can be left as it is, or fixed by turning the part (F-505, F-506)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await withWideHoles(page);
  const hole = part(page, 'motor_mount').locator('li[data-check="horizontal_hole"]');
  await hole.getByRole('button', { name: 'Fix…' }).click();
  await expect(fixes(page).nth(0)).toHaveAttribute('aria-current', 'true');
  await card(page).getByRole('button', { name: 'Back to the part' }).click();
  // Looking at the part again opens no fix by itself.
  await expect(card(page).getByRole('region', { name: 'Preview' })).toHaveCount(0);
  await expect(fixes(page)).toHaveCount(2);
  await expect(page.getByRole('button', { name: 'Save a problem report…' })).toHaveCount(0);
  await card(page).locator('.foot').getByRole('button', { name: 'Leave it as it is' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect(hole).toBeFocused();
  await expect(hole).toHaveAttribute('data-status', 'warn');

  // As modeled a ledge hangs over: upside down it does not.
  await page.evaluate(() => {
    window.__acwMockCore?.checkAs('motor_mount', null);
    window.__acwMockCore?.waysAs('motor_mount', { 'base.start': { overhang_deg: 90, hangs: ['base.side[front]'] } });
  });
  const overhang = part(page, 'motor_mount').locator('li[data-check="overhang"]');
  await expect(overhang).toHaveAttribute('data-status', 'warn');
  await overhang.getByRole('button', { name: 'Fix…' }).click();
  await expect(fixes(page)).toHaveCount(1);
  // The face found, whose middle is there, stands in the middle of what the card leaves free.
  const [view, over] = [(await canvas(page).boundingBox())!, (await card(page).boundingBox())!];
  const at = (await page.evaluate(() => window.__acwScene?.screenPoint([30, -20, 2])))!;
  expect(Math.abs(at[0] - (over.x - view.x) / 2)).toBeLessThan(3);
  expect(Math.abs(at[1] - view.height / 2)).toBeLessThan(3);
  await expect(fixes(page)).toContainText('Turn the part: lay it on base.end');
  await expect(card(page).getByRole('region', { name: 'Preview' })).toContainText('base.end');
  await card(page).getByRole('button', { name: 'Apply fix' }).click();
  await expect(overhang).toHaveAttribute('data-status', 'pass');
  await expect(overhang).toBeFocused();
  await expect(part(page, 'motor_mount').locator('li[data-check="orientation"]')).toContainText('It lies on base.end');

  // The palette lists the button too (NF-20), and says when nothing helps.
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [{ check: 'island', status: 'fail', count: 1, faces: ['base.start'] }]),
  );
  await page.keyboard.press('Control+K');
  await page
    .getByRole('dialog', { name: 'Command palette' })
    .getByRole('combobox')
    .fill('Look for fixes of what the Floating islands check finds at motor_mount');
  await page.keyboard.press('Enter');
  await expect(card(page).getByRole('status')).toHaveText('No fix was found that helps and brings nothing new.');
  expect(errors).toEqual([]);
});

test('a search for fixes that breaks off says so (F-505, F-121)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await withWideHoles(page);
  const reason = 'WORKER_CRASHED: the geometry worker <b>stopped</b>';
  await page.evaluate((why) => window.__acwMockCore?.breakSearch(why), reason);
  const fix = part(page, 'motor_mount').getByRole('button', { name: 'Fix…' });
  await fix.click();
  // What it found so far is on offer.
  await expect(fixes(page)).toHaveCount(2);
  await expect(card(page).getByRole('status')).toContainText('there may be more than the ones here');
  await expect(card(page).getByRole('status')).toContainText('The geometry worker <b>stopped</b>.');
  await expect(card(page).getByTitle(reason)).toBeVisible();
  await card(page).getByRole('button', { name: 'Back to the part' }).click();
  await expect(card(page).getByRole('button', { name: 'Save a problem report…' })).toBeVisible();
  await card(page).locator('.foot').getByRole('button', { name: 'Leave it as it is' }).click();

  // Without any, it is not said that nothing helps.
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [{ check: 'island', status: 'fail', count: 1, faces: ['base.start'] }]),
  );
  await fix.click();
  await expect(card(page).getByRole('status')).toContainText('Close this and try again.');
  expect(errors).toEqual([]);
});
