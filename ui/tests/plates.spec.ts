import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Several parts on one plate (F-511): the button that arranges what is
// ready, the plates in Print prep's list, a plate with all its pieces in the
// view, moving a piece by hand, and recording the print of a whole plate.
// The core lays the pieces out and says what is in the way; the window shows
// it and asks.

const left = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const tool = (page: Page, name: string) => page.getByRole('toolbar', { name: 'Print prep tools' }).getByRole('button', { name, exact: true });
const plate = (page: Page, number: number) => left(page).getByRole('region', { name: `Plate ${number}`, exact: true });
const show = (page: Page, number: number) => plate(page, number).locator(`[data-action="plate.show.${number}"]`).click();
const row = (page: Page, number: number, part: string) => plate(page, number).locator(`[data-plate-part="${part}"]`);
const bar = (page: Page, number: number) => page.getByRole('main').getByRole('region', { name: `Plate ${number}`, exact: true });
const piece = (page: Page) => page.locator('[data-piece]');
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });

async function openPrep(page: Page, name = 'racer') {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await left(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  await mode(page, 'Print prep').click();
  await expect(tool(page, 'Plate')).toBeVisible();
  return opened;
}

/** Something of `part` hangs over at 60 degrees from now on, and the user prints it with supports. */
async function hangsOver(page: Page, part: string) {
  await page.evaluate(async (of) => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    const others = slices.checks!.find((row) => row.part === of)!.results.filter(({ check }) => check !== 'overhang');
    core.checkAs(of, [{ check: 'overhang', status: 'warn', angle_deg: 60, limit_deg: 45, faces: ['base.side[front]'] }, ...others]);
    await core.invoke('edit_call', { tool: 'accept_warning', input: { part: of, check: 'overhang' }, label: 'Accept', based_on: slices.project!.revision });
  }, part);
}

/** The calls of the plates' tools so far, with their input. */
const calls = (page: Page) =>
  page.evaluate(() =>
    (window.__acwMockCore?.calls ?? []).flatMap(({ command, args }) => {
      const { tool, input, calls: several } = args as { tool: string; input: unknown; calls?: { tool: string; input: unknown }[] };
      if (command === 'edit_calls') return several!.map((call) => [call.tool, call.input] as const);
      return command === 'edit_call' || command === 'export_call' ? [[tool, input] as const] : [];
    }),
  );

/** The middle of each piece's box in the view, by its part and number. */
const middles = (page: Page) =>
  page.evaluate(() =>
    Object.fromEntries(
      window.__acwScene!.boxes().map(({ key, min, max }) => [key.split('|').slice(1, 3).join(' '), [0, 1].map((i) => Math.round((min[i]! + max[i]!) * 5) / 10)]),
    ),
  );

const onScreen = (page: Page, at: [number, number, number]) => page.evaluate((p) => window.__acwScene!.screenPoint(p), at);

/** Drags the view from one point of the plate to another, both in mm at the height `z`. */
async function drag(page: Page, from: [number, number], to: [number, number], z: number) {
  const box = (await canvas(page).boundingBox())!;
  const [x, y] = await onScreen(page, [...from, z]);
  const [x2, y2] = await onScreen(page, [...to, z]);
  await page.mouse.move(box.x + x!, box.y + y!);
  await page.mouse.down();
  await page.mouse.move(box.x + (x! + x2!) / 2, box.y + (y! + y2!) / 2, { steps: 3 });
  await page.mouse.move(box.x + x2!, box.y + y2!, { steps: 3 });
  await page.mouse.up();
}

test('lays the parts that are ready on plates, each as often as it is needed (F-511)', async ({ page }, info) => {
  const { errors, outside } = await openPrep(page);
  // A part alone says how often the car needs it.
  await expect(page.getByRole('region', { name: 'Wheel and its plate' })).toContainText('Needed 4×');
  await tool(page, 'Plate').click();

  await expect(plate(page, 1)).toBeVisible();
  await expect(row(page, 1, 'wheel')).toContainText('×3');
  await expect(row(page, 2, 'wheel')).toContainText('Wheel');
  // The chassis has a failure, so it is not ready and stays in its own list.
  await expect(left(page).getByRole('region', { name: 'To check' })).toContainText('Chassis');
  await expect(left(page).getByRole('region', { name: 'Ready to export' })).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '5');
  await expect(bar(page, 1)).toContainText('5 pieces');
  await expect(bar(page, 1)).toContainText(/\d+ h \d+ min · [\d.]+ g PLA/);
  await page.screenshot({ path: info.outputPath('plate.png') });

  await show(page, 2);
  await expect(canvas(page)).toHaveAttribute('data-pieces', '1');
  await expect(bar(page, 2)).toContainText('1 piece');
  // Nothing was picked for the user: the selection goes to the assistant.
  await expect(page.getByRole('region', { name: 'Selected' })).toHaveCount(0);

  // It is one step, and the parts go back to their list with it.
  await undo(page).click();
  await expect(plate(page, 1)).toHaveCount(0);
  await expect(left(page).getByRole('region', { name: 'Ready to export' })).toContainText('Nose');
  expect(await calls(page)).toEqual([['arrange_plates', { pieces: [{ part: 'wheel', count: 4 }, { part: 'nose', count: 1 }, { part: 'rear_wing', count: 1 }] }]]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('moves a piece by hand, by numbers, by a quarter turn and to another plate (F-511)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  await show(page, 2);
  await expect(canvas(page)).toHaveAttribute('data-pieces', '1');
  expect(await middles(page)).toEqual({ 'wheel 4': [128, 128] });

  const before = await page.evaluate(() => window.__acwScene!.viewpoint.direction.toArray());
  await drag(page, [128, 128], [70, 190], 40);
  await expect.poll(async () => (await middles(page))['wheel 4']![0]).toBeCloseTo(70, 0);
  expect((await middles(page))['wheel 4']![1]).toBeCloseTo(190, 0);
  // The piece moved, not the camera, and it is the picked one now.
  expect(await page.evaluate(() => window.__acwScene!.viewpoint.direction.toArray())).toEqual(before);
  await expect(piece(page)).toHaveAttribute('data-piece', 'wheel 4');
  await expect(row(page, 2, 'wheel').getByRole('button')).toHaveAttribute('aria-pressed', 'true');

  // A drag beside a piece turns the view, as ever.
  await drag(page, [200, 60], [230, 30], 0);
  await expect.poll(() => page.evaluate(() => window.__acwScene!.viewpoint.direction.toArray())).not.toEqual(before);
  expect((await middles(page))['wheel 4']![0]).toBeCloseTo(70, 0);

  const x = piece(page).getByRole('textbox', { name: 'Middle of Wheel #4 along X, in mm' });
  await x.fill('100,5');
  await x.press('Enter');
  await expect.poll(async () => (await middles(page))['wheel 4']![0]).toBe(100.5);
  await expect(x).toHaveValue('100.5');
  // Past the edge the core puts it at the nearest free place.
  await x.fill('400');
  await x.press('Enter');
  await expect(x).toHaveValue('211');
  await x.fill('twelve');
  await x.press('Enter');
  await expect(x).toHaveAttribute('aria-invalid', 'true');
  await x.press('Escape');
  await expect(x).toHaveValue('211');

  await piece(page).getByRole('button', { name: 'One more' }).click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '2');
  // There is no room for a fourth wheel on the full plate, and the bar says so.
  await piece(page).getByRole('button', { name: 'Plate 1' }).click();
  await expect(bar(page, 2).getByRole('alert')).toHaveText('Plate 1 has no room for it.');
  await piece(page).getByRole('button', { name: 'New plate' }).click();
  await expect(bar(page, 3)).toBeVisible();
  await expect(piece(page)).toHaveAttribute('data-piece', 'wheel 4');
  await piece(page).getByRole('button', { name: 'Take off' }).click();
  await expect(plate(page, 3)).toHaveCount(0);

  await left(page).locator('[data-plate-part="nose"]').getByRole('button').click();
  await expect(piece(page)).toHaveAttribute('data-piece', 'nose 1');
  // Four walls of other pieces stand round it, so turning it finds no room.
  await piece(page).getByRole('button', { name: 'Turn 90°' }).click();
  await expect(bar(page, 1).getByRole('alert')).toHaveText('Plate 1 has no room for it.');
  expect(errors).toEqual([]);
});

test('keeps a locked plate as it is (F-511)', async ({ page }) => {
  await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  await show(page, 2);
  await expect(canvas(page)).toHaveAttribute('data-pieces', '1');
  await bar(page, 2).getByRole('button', { name: 'Lock' }).click();
  await expect(bar(page, 2).getByRole('button', { name: 'Unlock' })).toHaveAttribute('aria-pressed', 'true');
  await expect(plate(page, 2).getByTitle('Locked')).toBeVisible();

  // Its pieces cannot be dragged: the view turns instead.
  await drag(page, [128, 128], [70, 190], 40);
  expect(await middles(page)).toEqual({ 'wheel 4': [128, 128] });
  await row(page, 2, 'wheel').getByRole('button').click();
  await expect(piece(page)).toContainText('The plate is locked.');
  await expect(piece(page).getByRole('button')).toHaveCount(0);

  // Arranging again leaves it alone, and does not lay its wheel out twice.
  await tool(page, 'Plate').click();
  await expect(plate(page, 2)).toBeVisible();
  const last = (await calls(page)).at(-1)!;
  expect(last).toEqual(['arrange_plates', { pieces: [{ part: 'wheel', count: 3 }, { part: 'nose', count: 1 }, { part: 'rear_wing', count: 1 }] }]);
});

test('writes one file for the slicer per plate and opens it there (F-511, F-509)', async ({ page }) => {
  await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  await expect(row(page, 1, 'nose')).toContainText('Checked');
  await bar(page, 1).getByRole('button', { name: 'Export 3MF' }).click();
  await expect(plate(page, 1)).toContainText(/Saved exports\/plate-1-[0-9a-f]{8}-print\.3mf/);
  await expect(plate(page, 1)).toContainText('In the slicer, pick the printer, filament and plate it is made for: Bambu Lab P1S');
  await expect(bar(page, 1)).toContainText('Exported');
  // The file makes the parts on it print-ready (F-900).
  await expect(row(page, 1, 'nose')).toContainText('Print-ready');

  await bar(page, 1).getByRole('button', { name: 'Open in Bambu Studio' }).click();
  await expect(plate(page, 1)).toContainText(/Opened exports\/plate-1-[0-9a-f]{8}-print\.3mf in Bambu Studio/);
  // Moving a piece makes the plate another one than its file.
  await row(page, 1, 'wheel').getByRole('button').click();
  await piece(page).getByRole('button', { name: 'Take off' }).click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '4');
  await expect(bar(page, 1)).not.toContainText('Exported');
});

test('says where the slicer moves a plate laid out by hand (F-511, F-509)', async ({ page }, info) => {
  const { errors } = await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  // What the app arranges lies in the middle already.
  const moves = bar(page, 1).locator('[data-slicer-moves]').or(bar(page, 2).locator('[data-slicer-moves]'));
  await expect(moves).toHaveCount(0);
  await show(page, 2);
  await expect(canvas(page)).toHaveAttribute('data-pieces', '1');
  await expect(moves).toHaveCount(0);

  /** Puts a wheel where the user types it, along Y first. */
  const put = async (copy: number, at: [number, number]) => {
    for (const i of [1, 0]) {
      const box = piece(page).getByRole('textbox', { name: `Middle of Wheel #${copy} along ${'XY'[i]}, in mm` });
      await box.fill(String(at[i]));
      await box.press('Enter');
      await expect.poll(async () => (await middles(page))[`wheel ${copy}`]![i]).toBe(at[i]);
    }
  };
  await row(page, 2, 'wheel').getByRole('button').click();
  await put(4, [45, 74.5]);
  await expect(moves).toHaveText('When the slicer opens this plate, it moves everything on it to the middle, as one: 83 mm to the right and 53.5 mm to the back.');
  await expect(moves).toHaveAttribute('data-slicer-moves', 'clear');

  // As wide as the plate and at its back: moved to the middle, the left one
  // lies on the corner the printer cannot reach.
  await piece(page).getByRole('button', { name: 'One more' }).click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '2');
  const [x, y] = (await middles(page))['wheel 5']!;
  const box = (await canvas(page).boundingBox())!;
  const at = await onScreen(page, [x!, y!, 40]);
  await page.mouse.click(box.x + at[0]!, box.y + at[1]!);
  await put(5, [211, 211]);
  await expect(moves).toHaveAttribute('data-slicer-moves', 'blocks');
  await expect(moves).toContainText('There this would lie where the printer cannot print: Wheel #4. Move a piece, or arrange the plates again.');
  await page.screenshot({ path: info.outputPath('plate-moved.png') });
  // It prints as it lies here, so it has a file, whose row says the same.
  await bar(page, 2).getByRole('button', { name: 'Export 3MF' }).click();
  await expect(plate(page, 2).locator('[data-slicer-moves]')).toContainText('where the printer cannot print: Wheel #4');
  expect(errors).toEqual([]);
});

test('names what to set for the supports, and the parts the slicer gave none (F-511, F-510)', async ({ page }, info) => {
  await openPrep(page);
  await hangsOver(page, 'nose');
  await tool(page, 'Plate').click();
  await expect(bar(page, 1)).toContainText('Turn supports on in the slicer, but only for Nose. Set “Threshold angle” to 44 there and switch “Remove small overhangs” off');
  const bare = bar(page, 1).locator('[data-bare]');
  await expect(bare).toHaveCount(0);
  await page.evaluate(() => window.__acwMockCore?.sliceAs('bare'));
  await expect(bare).toHaveText('The slicer put no supports under Nose. What hangs over there prints in the air and can sag.');
  await page.screenshot({ path: info.outputPath('plate-bare.png') });
  // The file for the slicer holds no settings, so its row says what to set too.
  await bar(page, 1).getByRole('button', { name: 'Export 3MF' }).click();
  await expect(plate(page, 1)).toContainText('Set “Threshold angle” to 44 there');
});

test('records a whole plate with one piece that failed (F-511, F-903)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  await bar(page, 1).getByRole('button', { name: 'Mark plate as printed…' }).click();
  const form = plate(page, 1).getByRole('group', { name: 'Record the print of plate 1' });
  // Everything came out until the user says otherwise.
  await expect(form.getByRole('checkbox')).toHaveCount(5);
  for (const box of await form.getByRole('checkbox').all()) await expect(box).toBeChecked();
  await form.getByRole('checkbox', { name: 'Wheel #2' }).focus();
  // The view marks the wheel that is meant.
  await expect(canvas(page)).not.toHaveAttribute('data-marked', '0');
  await form.getByRole('checkbox', { name: 'Wheel #2' }).uncheck();
  await form.getByRole('textbox').fill('It came loose');
  await form.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(form).toHaveCount(0);

  // What failed waits on its plate, the rest is printed and to be reported on.
  await expect(plate(page, 1).locator('[data-plate-part]')).toHaveCount(1);
  await expect(row(page, 1, 'wheel')).toContainText('2 of 4 printed');
  const report = left(page).getByRole('region', { name: 'Report the fit' });
  await expect(report).toContainText('Nose');
  await expect(report).toContainText('2 of 4 printed');
  expect((await calls(page)).at(-1)).toEqual(['record_plate', { plate: 1, failed: [{ part: 'wheel', copy: 2 }], note: 'It came loose' }]);

  await page.getByRole('tab', { name: 'History' }).click();
  const history = page.getByRole('list', { name: 'Steps, newest first' });
  await expect(history.locator('li').first()).toContainText('Plate 1 printed, 1 of 5 pieces failed');
  await expect(history.locator('li').first()).toContainText('It came loose');
  // One step takes all of it back (F-107).
  await undo(page).click();
  await expect(plate(page, 1).locator('[data-plate-part]')).toHaveCount(3);
  await expect(report).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('closes the record form once other pieces lie on its plate (F-511)', async ({ page }) => {
  await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  await bar(page, 1).getByRole('button', { name: 'Mark plate as printed…' }).click();
  const form = plate(page, 1).getByRole('group', { name: 'Record the print of plate 1' });
  await form.getByRole('checkbox', { name: 'Wheel #2' }).uncheck();
  await form.getByRole('textbox').fill('It came loose');
  // Arranging the same parts again leaves the same pieces there.
  await tool(page, 'Plate').click();
  await expect.poll(async () => (await calls(page)).filter(([name]) => name === 'arrange_plates')).toHaveLength(2);
  await expect(form.getByRole('textbox')).toHaveValue('It came loose');
  await row(page, 1, 'wheel').getByRole('button').click();
  await piece(page).getByRole('button', { name: 'Take off' }).click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '4');
  await expect(plate(page, 1)).toBeVisible();
  await expect(form).toHaveCount(0);
  await bar(page, 1).getByRole('button', { name: 'Mark plate as printed…' }).click();
  await expect(form.getByRole('textbox')).toHaveValue('');
  for (const box of await form.getByRole('checkbox').all()) await expect(box).toBeChecked();
});

test('opens the record form above the printer card in a low window (F-511)', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await openPrep(page);
  await tool(page, 'Plate').click();
  await bar(page, 1).getByRole('button', { name: 'Mark plate as printed…' }).click();
  const form = plate(page, 1).getByRole('group', { name: 'Record the print of plate 1' });
  await expect(form.getByRole('checkbox').first()).toBeFocused();
  const card = (await left(page).getByRole('region', { name: 'Printer', exact: true }).boundingBox())!;
  const box = (await form.boundingBox())!;
  expect(box.y + box.height).toBeLessThanOrEqual(card.y);
  // The list ends above the card and shows nowhere beside or below it.
  const list = (await left(page).locator('.content').boundingBox())!;
  expect(list.y + list.height).toBeLessThanOrEqual(card.y);
});

test('puts one part on a plate, and says how many pieces a print was (F-511, F-903)', async ({ page }) => {
  await openPrep(page);
  await page.getByRole('main').getByRole('button', { name: 'Put on a plate' }).click();
  // As often as the car needs it, in one step.
  await expect(row(page, 1, 'wheel')).toContainText('×4');
  await undo(page).click();
  await expect(plate(page, 1)).toHaveCount(0);

  await tool(page, 'Mark as printed…').click();
  const right = page.getByRole('complementary', { name: 'Assistant', exact: true });
  const pieces = right.getByRole('textbox', { name: 'Pieces' });
  await expect(pieces).toHaveValue('4');
  await pieces.fill('0');
  await expect(right.getByRole('button', { name: 'Record', exact: true })).toBeDisabled();
  await pieces.fill('3');
  await right.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(left(page).getByRole('region', { name: 'Report the fit' })).toContainText('3 of 4 printed');
  await expect(right).toContainText('Printed ×3');
  // One wheel is still to come.
  await page.getByRole('tab', { name: 'Assistant' }).click();
  await tool(page, 'Plate').click();
  await expect(plate(page, 1)).toBeVisible();
  expect((await calls(page)).at(-1)).toEqual(['arrange_plates', { pieces: [{ part: 'wheel', count: 1 }, { part: 'nose', count: 1 }, { part: 'rear_wing', count: 1 }] }]);
});

test('says what is in the way after a part grew, and arranges again (F-511)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  // The user, or the assistant, makes the wheel wider. No piece moves by itself.
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    const set = { entities: [{ id: 'c', circle: { centre_mm: [0, 0], d_mm: 110 } }] };
    await core.invoke('edit_call', { tool: 'set_feature', input: { part: 'wheel', id: 'outline', set }, label: 'Wider wheel', based_on: slices.project!.revision });
  });
  const stops = bar(page, 1).locator('[data-plate-note="stops"]');
  await expect(stops.first()).toHaveText(/^.+ and Wheel #\d overlap\.$/);
  const send = bar(page, 1).getByRole('button', { name: 'Export 3MF' });
  await expect(send).toBeDisabled();
  await expect(send).toHaveAttribute('title', 'Something on this plate is in the way. Move it, or arrange the plates again.');
  await expect(plate(page, 1).locator('[data-action="plate.show.1"]')).toContainText('!');

  await bar(page, 1).getByRole('button', { name: 'Arrange again' }).click();
  await expect(stops).toHaveCount(0);
  await expect(send).toBeEnabled();
  expect(errors).toEqual([]);
});

test('a part shows alone while a change waits, and the plate comes back after it (F-511, F-206)', async ({ page }) => {
  const { errors } = await openPrep(page);
  await tool(page, 'Plate').click();
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  await row(page, 1, 'nose').getByRole('button').click();
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    const plan = { steps: ['Make it lower'], assertions: [{ id: 'low', kind: 'size', part: 'nose', axis: 'Z', min_mm: 29, max_mm: 31 }] };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
    core?.scriptReply({ pieces: ['Building.'], calls: [{ id: 'b', tool: 'set_feature', input: { part: 'nose', id: 'body', set: { distance_mm: 30 } }, ...call }] });
    core?.scriptReply({ pieces: ['Built.'] });
  });
  const right = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await right.getByRole('textbox').fill('Lower');
  await page.keyboard.press('Enter');
  await right.getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();
  const change = right.getByRole('group', { name: "The assistant's change" });
  await expect(change).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(canvas(page)).not.toHaveAttribute('data-pieces');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  await expect(tool(page, 'Plate')).toBeDisabled();
  await change.getByRole('button', { name: 'Accept' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(canvas(page)).toHaveAttribute('data-pieces', '5');
  expect(errors).toEqual([]);
});

test('speaks German and fits a small window (F-511, NF-19)', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  await openPrep(page);
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  await page.getByRole('toolbar').getByRole('button', { name: 'Platte', exact: true }).click();
  const german = page.getByRole('main').getByRole('region', { name: 'Platte 1', exact: true });
  await expect(german).toContainText('5 Stück');
  await expect(german.getByRole('button', { name: 'Platte als gedruckt markieren…' })).toBeVisible();
  await page.locator('[data-plate-part="wheel"]').first().getByRole('button').click();
  const x = german.getByRole('textbox').first();
  await x.fill('100,5');
  await x.press('Enter');
  // It takes the German comma, and shows it.
  await expect(x).toHaveValue(/^\d+(,\d)?$/);
  // Nothing of the bar runs out of the view.
  const [main, own] = await Promise.all([page.getByRole('main').boundingBox(), german.boundingBox()]);
  expect(own!.x).toBeGreaterThanOrEqual(main!.x);
  expect(own!.x + own!.width).toBeLessThanOrEqual(main!.x + main!.width);
});
