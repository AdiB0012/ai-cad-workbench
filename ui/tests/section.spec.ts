import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { frames, open } from './app';

// The cut of the section view (F-109): filled, set to a face or an axis,
// dragged, picked and measured. The project is a lid screwed on a block, with
// meshes the real worker made, since the mocked core draws only boxes. All
// stands around the Z axis: the block of 30 x 20 x 10 mm has a hole 8 mm deep,
// its heat insert starts at 4.3 mm, the lid is 3 mm thick and the screw ends
// at 5 mm.

type Vec3 = [number, number, number];

const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const panel = (page: Page) => page.getByRole('group', { name: 'Section' });
const things = (page: Page) => panel(page).getByRole('list', { name: 'The cut goes through' }).getByRole('listitem');
const handle = (page: Page) => page.getByRole('slider', { name: 'Cutting plane' });
const measured = (page: Page) => page.getByRole('region', { name: 'Measurements' });
const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });

const lid = JSON.parse(readFileSync(new URL('../src/lib/viewport/fixtures/screwed-lid.json', import.meta.url), 'utf8')) as {
  parts: { part: string; bodies: { body: string; faces: string[][]; bytes: string }[] }[];
};

async function openLid(page: Page) {
  const seen = await open(page);
  await page.evaluate(({ parts }) => {
    const mock = window.__acwMockCore!;
    const bytes = (text: string) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0)).buffer;
    for (const { part, bodies } of parts) {
      const [main, ...bought] = bodies.map(({ body, faces, bytes: text }) => ({ body, bytes: bytes(text), faces: faces.map((names) => names[0]!) }));
      mock.drawAs(part, main!.bytes, main!.faces, bought);
    }
    mock.pickFolder('/projects/box');
  }, lid);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  return seen;
}

/** Cuts through the middle of the screw, seen from the front right. */
async function cutScrew(page: Page) {
  await page.getByRole('button', { name: 'Section view' }).click();
  await panel(page).getByRole('radio', { name: 'Y' }).check();
  await expect(canvas(page)).toHaveAttribute('data-section', 'y:0.00');
}

/** Where the model's point `at`, in mm, shows on the canvas. */
const shows = (page: Page, at: Vec3) => page.evaluate((p) => window.__acwScene!.screenPoint(p), at);

async function clickAt(page: Page, at: Vec3) {
  const [x, y] = await shows(page, at);
  await canvas(page).click({ position: { x, y } });
}

/** What the core holds as selected. */
const selection = (page: Page) =>
  page.evaluate(() => window.__acwMockCore!.invoke('project_snapshot').then((s) => (s as { slices: { selection: { part: string; kind: string; reference: unknown }[] } }).slices.selection));

/** What the window had measured, the newest last. */
const readCalls = (page: Page) =>
  page.evaluate(() =>
    window
      .__acwMockCore!.calls.filter((call) => call.command === 'read_call')
      .map((call) => call.args as { tool: string; input: { what: string; refs: { face: string; cut?: { at_mm: number[]; normal_unit: number[] } }[] } }),
  );

/** Opens one of the mocked projects, whose parts are boxes. */
async function openBoxes(page: Page, name: string, bodies: number) {
  const seen = await open(page);
  await page.evaluate((folder) => window.__acwMockCore!.pickFolder(folder), `/projects/${name}`);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(bodies));
  return seen;
}

/** Zooms in on the insert, whose wall is less than a millimetre thick. */
async function comeClose(page: Page) {
  const [x, y] = await shows(page, [0, 0, 5]);
  const box = (await canvas(page).boundingBox())!;
  await page.mouse.move(box.x + x, box.y + y);
  for (let i = 0; i < 8; i += 1) await page.mouse.wheel(0, -240);
  await frames(page);
}

/** The colour that most pixels around the model's point `at` have, as `#rrggbb`: the lines across the cut are thinner. */
async function colorAt(page: Page, at: Vec3): Promise<string> {
  const [x, y] = await shows(page, at);
  const box = (await canvas(page).boundingBox())!;
  const shot = await page.screenshot({ clip: { x: Math.round(box.x + x) - 5, y: Math.round(box.y + y) - 5, width: 11, height: 11 } });
  return page.evaluate(async (png) => {
    const image = await createImageBitmap(new Blob([Uint8Array.from(atob(png), (c) => c.charCodeAt(0))]));
    const context = new OffscreenCanvas(image.width, image.height).getContext('2d')!;
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, image.width, image.height);
    const count = new Map<string, number>();
    for (let i = 0; i < data.length; i += 4) {
      const color = `#${[...data.subarray(i, i + 3)].map((c) => c.toString(16).padStart(2, '0')).join('')}`;
      count.set(color, (count.get(color) ?? 0) + 1);
    }
    return [...count].reduce((a, b) => (b[1] > a[1] ? b : a))[0];
  }, shot.toString('base64'));
}

/** The colour of the theme called `name`. */
const themed = (page: Page, name: string) => page.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim().toLowerCase(), name);

for (const colorScheme of ['light', 'dark'] as const) {
  test(`a cut through a heat insert shows the wall, the insert and the air below it, in the ${colorScheme} theme`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    const { errors, outside } = await openLid(page);
    await cutScrew(page);
    await expect(things(page)).toHaveText(['Base', 'M3 × 5.7 heat insert', 'Lid', 'M3 × 8 screw']);
    await comeClose(page);
    const [wall, insert, screw, cover] = await Promise.all(['--cut-0', '--cut-heat_insert', '--cut-screw', '--cut-1'].map((name) => themed(page, name)));
    expect(new Set([wall, insert, screw, cover]).size).toBe(4);
    await expect.poll(() => colorAt(page, [6, 0, 5])).toBe(wall);
    expect(await colorAt(page, [-1.87, 0, 7])).toBe(insert);
    expect(await colorAt(page, [0, 0, 8])).toBe(screw);
    expect(await colorAt(page, [4, 0, 11.5])).toBe(cover);
    // Below the insert the hole shows its far wall, in the grey of an uncut part.
    expect([wall, insert, screw, cover]).not.toContain(await colorAt(page, [0, 0, 3.4]));
    // And the floor under the hole is solid again.
    expect(await colorAt(page, [0, 0, 1])).toBe(wall);

    // A colour means the same thing wherever the plane stands.
    await panel(page).getByRole('radio', { name: 'Z' }).check();
    await panel(page).getByRole('slider', { name: 'Cut at' }).fill('3');
    await expect(things(page)).toHaveText(['Base']);
    await expect(things(page).first()).toHaveAttribute('data-cut-color', '0');
    expect(errors).toEqual([]);
    expect(outside).toEqual([]);
  });
}

test('the plane is set to a face, or to the middle of a hole, and shows its other side', async ({ page }) => {
  const { errors } = await openLid(page);
  await cutScrew(page);
  const place = panel(page).getByRole('button', { name: 'Set to a face…' });
  await place.click();
  await expect(place).toHaveAttribute('aria-pressed', 'true');
  await expect(panel(page)).toContainText('Click a flat face to cut along it');
  // Beside the model a click sets nothing, and Escape ends the waiting.
  await canvas(page).click({ position: { x: 300, y: 500 } });
  await expect(place).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Escape');
  await expect(place).toHaveAttribute('aria-pressed', 'false');
  await expect(canvas(page)).toHaveAttribute('data-section', 'y:0.00');

  // The block's right side, which looks along X.
  await place.click();
  await clickAt(page, [15, 5, 5]);
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:15.00');
  await expect(canvas(page)).toHaveAttribute('data-section-hides', 'past');
  await expect(place).toHaveAttribute('aria-pressed', 'false');
  // Nothing is selected by that click.
  await expect(page.getByRole('banner')).not.toContainText('block.side');
  await expect(panel(page)).toContainText('The plane touches no part here.');

  // A round face: the plane goes through its axis, across an axis of the model.
  await panel(page).getByRole('radio', { name: 'X' }).check();
  await panel(page).getByRole('slider', { name: 'Cut at' }).fill('1.2');
  await place.click();
  // The far wall of the hole, below the insert.
  await clickAt(page, [-1.7, 1.37, 3.4]);
  await expect(canvas(page)).toHaveAttribute('data-section', /^[xy]:-?0\.00$/);
  await expect(things(page)).toHaveCount(4);

  const hides = await canvas(page).getAttribute('data-section-hides');
  await panel(page).getByRole('button', { name: 'Other side' }).click();
  await expect(canvas(page)).toHaveAttribute('data-section-hides', hides === 'past' ? 'before' : 'past');
  await expect(things(page)).toHaveCount(4);
  expect(errors).toEqual([]);
});

test('the handle drags the plane and takes the keys of a slider', async ({ page }) => {
  const { errors } = await openLid(page);
  await page.getByRole('button', { name: 'Section view' }).click();
  await panel(page).getByRole('radio', { name: 'X' }).check();
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:0.00');
  await expect(handle(page)).toBeVisible();
  await expect(handle(page)).toHaveAttribute('aria-valuetext', '0.00 mm');

  // 6 mm along X on the screen moves the plane by 6 mm.
  const [from, to] = [await shows(page, [0, 0, 6]), await shows(page, [6, 0, 6])];
  const box = (await handle(page).boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + (to[0] - from[0]), y + (to[1] - from[1]), { steps: 8 });
  const stood = async () => Number(await handle(page).getAttribute('aria-valuenow'));
  await expect.poll(stood).toBeGreaterThan(5);
  expect(await stood()).toBeLessThan(7);
  // The handle goes along, and the view does not turn.
  const moved = (await handle(page).boundingBox())!;
  expect(Math.hypot(moved.x - box.x, moved.y - box.y)).toBeGreaterThan(20);
  expect(await shows(page, [0, 0, 6])).toEqual(from);
  // Far past the end it stops at the model's side.
  await page.mouse.move(x + 20 * (to[0] - from[0]), y + 20 * (to[1] - from[1]), { steps: 3 });
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:15.00');
  await page.mouse.up();
  await page.mouse.move(x, y);
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:15.00');

  await handle(page).focus();
  await page.keyboard.press('Home');
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:-15.00');
  await page.keyboard.press('PageUp');
  await page.keyboard.press('ArrowRight');
  // Eleven steps of 0.1 mm.
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:-13.90');
  await page.keyboard.press('ArrowDown');
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:-14.00');

  // Seen straight along its way it cannot be dragged; the slider still moves it.
  await page.getByRole('button', { name: /^View: / }).click();
  await page.getByRole('menuitem', { name: /^Right/ }).or(page.getByRole('menuitemradio', { name: /^Right/ })).click();
  await expect(handle(page)).toBeHidden();
  await panel(page).getByRole('slider', { name: 'Cut at' }).fill('3');
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:3.00');
  expect(errors).toEqual([]);
});

test('a drag ends with the cut', async ({ page }) => {
  const { errors } = await openLid(page);
  await cutScrew(page);
  const box = (await handle(page).boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  // The key closes the cut and opens another one, while the button is still held.
  await page.keyboard.press('s');
  await expect(handle(page)).toHaveCount(0);
  await page.mouse.up();
  await page.keyboard.press('s');
  await expect(canvas(page)).toHaveAttribute('data-section', /^z:/);
  const stands = (await canvas(page).getAttribute('data-section'))!;
  await handle(page).hover();
  const now = (await handle(page).boundingBox())!;
  await page.mouse.move(now.x + now.width / 2, now.y + now.height / 2 - 8, { steps: 4 });
  await frames(page);
  await expect(canvas(page)).toHaveAttribute('data-section', stands);
  expect(errors).toEqual([]);
});

test('a click on the cut selects what it goes through', async ({ page }) => {
  const { errors } = await openLid(page);
  await cutScrew(page);
  const selected = () => selection(page);
  // Inside the wall: the part.
  await clickAt(page, [9, 0, 5]);
  await expect.poll(selected).toEqual([{ part: 'base', kind: 'part', reference: null }]);
  // Inside the screw: the feature that places it.
  await clickAt(page, [0, 0, 8]);
  await expect.poll(selected).toEqual([{ part: 'lid', kind: 'feature', reference: { feature: 'screw' } }]);
  // On a line around the cut: the face it lies on.
  await clickAt(page, [9, 0, 0]);
  await expect.poll(selected).toEqual([{ part: 'base', kind: 'face', reference: { face: 'block.start' } }]);
  // In the air below the insert: the far wall of the hole, behind the cut.
  await comeClose(page);
  await clickAt(page, [0, 0, 3.8]);
  await expect.poll(selected).toEqual([{ part: 'base', kind: 'face', reference: { face: 'seat[a].wall' } }]);
  expect(errors).toEqual([]);
});

test('lines of the cut are measured, and follow the plane', async ({ page }) => {
  const { errors } = await openLid(page);
  await cutScrew(page);
  // The lid's underside lies on the block's top.
  await page.getByRole('button', { name: 'Hide Lid' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await expect(canvas(page)).toHaveAttribute('data-section', 'y:0.00');
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  await expect(measured(page)).toContainText('The lines around the cut can be measured too.');
  // Inside the cut, away from its lines, there is nothing to measure.
  await clickAt(page, [9, 0, 5]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '0');

  // The block's underside and its top: 10 mm between them, where the plane cuts them.
  await clickAt(page, [9, 0, 0]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(measured(page)).toContainText(', on the cut');
  await expect(measured(page)).toContainText('30.00 mm');
  await clickAt(page, [9, 0, 10]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '2');
  await expect(measured(page)).toContainText('10.00 mm');
  const asked = () => readCalls(page);
  const last = (await asked()).at(-1)!;
  expect(last.tool).toBe('measure_cut');
  expect(last.input.refs.map(({ face }) => face)).toEqual(['block.start', 'block.end']);
  for (const { cut } of last.input.refs) {
    expect(cut!.normal_unit.map(Math.abs)).toEqual([0, 1, 0]);
    expect(cut!.at_mm[1]).toBeCloseTo(0, 2);
  }

  // The plane moves on: the same two lines are measured where it stands, once it rests.
  const before = (await asked()).length;
  await panel(page).getByRole('slider', { name: 'Cut at' }).fill('4');
  await expect(canvas(page)).toHaveAttribute('data-section', 'y:4.00');
  await expect(canvas(page)).toHaveAttribute('data-picked', '2');
  await expect.poll(async () => (await asked()).length).toBeGreaterThan(before);
  await expect(measured(page)).toContainText('10.00 mm');
  expect((await asked()).at(-1)!.input.refs[0]!.cut!.at_mm[1]).toBeCloseTo(4, 2);

  // Without a cut there is no line.
  await page.getByRole('button', { name: 'Section view' }).click();
  await expect(canvas(page)).toHaveAttribute('data-picked', '0');
  expect(errors).toEqual([]);
});

test('a click on the cut selects the part while a change of it waits', async ({ page }) => {
  const { errors } = await openBoxes(page, 'gearbox', 2);
  await page.getByRole('button', { name: 'Section view' }).click();
  await panel(page).getByRole('radio', { name: 'Y' }).check();
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    const call = { state: 'ok' as const, code: null, detail: null };
    const plan = { steps: ['Change it'], assertions: [{ id: 'a', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 0.1, max_mm: 500 }] };
    core.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
    core.scriptReply({ pieces: ['Building.'], calls: [{ id: 'c', tool: 'set_parameter', input: { name: 'base_t', value: '6 mm' }, ...call }] });
    core.scriptReply({ pieces: ['Built.'] });
  });
  const assistant = page.getByRole('complementary', { name: 'Assistant' });
  await assistant.getByRole('textbox', { name: 'Message to the assistant' }).fill('Change it');
  await page.keyboard.press('Enter');
  await assistant.getByRole('button', { name: 'Approve' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(canvas(page)).toHaveAttribute('data-section', 'y:0.00');
  // The ghost of the thicker plate lies over the cut of the old one.
  await clickAt(page, [40, 0, 2]);
  await expect.poll(() => selection(page)).toEqual([{ part: 'motor_mount', kind: 'part', reference: null }]);
  expect(errors).toEqual([]);
});

test('a picked line follows its part while the exploded view moves it through the plane', async ({ page }) => {
  const { errors } = await openBoxes(page, 'buggy', 12);
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '15');
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Explode' }).click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await page.getByRole('button', { name: 'Section view' }).click();
  await panel(page).getByRole('slider', { name: 'Cut at' }).fill('60');
  await expect(canvas(page)).toHaveAttribute('data-section', 'z:60.00');
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  // The motor mount is 40 x 60 mm wide, and stands higher here than on its place.
  await clickAt(page, [-100, -30, 60]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(measured(page)).toContainText('40.00 mm');
  const cutAt = async () => (await readCalls(page)).at(-1)!.input.refs[0]!.cut!.at_mm[2]!;
  const high = await cutAt();
  expect(high).toBeLessThan(55);
  // Nearer to its place, the plane cuts the mount higher up.
  await page.getByRole('slider', { name: 'Exploded view' }).fill('80');
  await expect.poll(cutAt).toBeGreaterThan(high + 1);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  // On its place, it lies below the plane.
  await page.getByRole('slider', { name: 'Exploded view' }).fill('0');
  await expect(canvas(page)).toHaveAttribute('data-picked', '0');
  expect(errors).toEqual([]);
});

test('the next click belongs to what was started last', async ({ page }) => {
  const { errors } = await openLid(page);
  await cutScrew(page);
  const face = panel(page).getByRole('button', { name: 'Set to a face…' });
  await face.click();
  await expect(face).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('m');
  await expect(face).toHaveAttribute('aria-pressed', 'false');
  await clickAt(page, [9, 0, 0]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(canvas(page)).toHaveAttribute('data-section', 'y:0.00');
  // Asked for while measuring, the plane takes the click, here at the block's right side, and measuring goes on.
  await face.click();
  await clickAt(page, [15, 5, 5]);
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:15.00');
  await expect(page.getByRole('button', { name: 'Measure', exact: true })).toHaveAttribute('aria-pressed', 'true');
  expect(errors).toEqual([]);
});
