import { expect, test, type Page } from '@playwright/test';
import { called, frames, lineAt, makeEmpty, open, viewPicture } from './app';

// What the view frames by itself (F-109; docs/architecture.md, "Viewport",
// "Framing"): a project as its parts come, the first shape of a new part,
// from the assistant or from the shape form, and a part that a change makes
// too large for the picture. What the user does with the view ends it. And
// what stands in the way of a preview (F-205, "What is new shows").

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main', { includeHidden: true }).locator('canvas');
const change = (page: Page) => assistant(page).getByRole('group', { name: "The assistant's change" });
const shape = (page: Page) => page.getByRole('dialog', { name: 'Add a shape', exact: true });

type Point = [number, number, number];

/** Where the points of the model show on the canvas, in CSS pixels, to a tenth. */
const shownAt = (page: Page, points: Point[]) =>
  page.evaluate((all) => all.map((at) => (window.__acwScene?.screenPoint(at) ?? []).map((c) => Math.round(c * 10) / 10)), points);

/** Where the camera stands, as far as a picture tells: the same only for the same view. */
const camera = (page: Page) => shownAt(page, [[0, 0, 0], [50, 0, 0], [0, 50, 0], [0, 0, 50]]);

/** The corners of a box of `length` x `width` x `height` mm on the build plane, with its middle at X `middle`. */
function corners(length: number, width: number, height: number, middle = 0): Point[] {
  const [low, high, y] = [middle - length / 2, middle + length / 2, width / 2];
  return [0, height].flatMap((z): Point[] => [[low, -y, z], [high, -y, z], [high, y, z], [low, y, z]]);
}

/** The same for the first part of a new project, which the mocked core puts at X 0 and beyond. */
const firstPart = (length: number, width: number, height: number) => corners(length, width, height, length / 2);

/** How much of the picture's width or height the points take, whichever is more: above 1, some are cut off. */
async function takes(page: Page, points: Point[]): Promise<number> {
  const { width, height } = (await canvas(page).boundingBox())!;
  const shown = await shownAt(page, points);
  return Math.max(...shown.map(([x, y]) => Math.max(Math.abs(x! / width - 0.5), Math.abs(y! / height - 0.5)) * 2));
}

async function newProject(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/new'));
  await project(page).getByRole('button', { name: 'New project…' }).click();
  await makeEmpty(page);
  await expect(project(page)).toContainText('No parts yet.');
  return opened;
}

/** Turns the view with the mouse. */
async function orbit(page: Page, dx: number, dy: number) {
  const box = (await canvas(page).boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height - 40];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 6 });
  await page.mouse.up();
}

/** One call of a scripted build. */
interface Call {
  tool: string;
  input: Record<string, unknown>;
}

/** The calls that make the part `part` of one box on the project's origin. */
const boxOf = (part: string, [length_mm, width_mm, distance_mm]: Point): Call[] => [
  { tool: 'create_part', input: { part } },
  { tool: 'add_sketch', input: { part, id: 'body_sketch', on: { plane: 'XY' }, entities: [{ id: 'outline', rect: { centre_mm: [0, 0], length_mm, width_mm } }] } },
  { tool: 'add_extrude', input: { part, id: 'body', profile: 'body_sketch', distance_mm, operation: 'new' } },
];

/** Asks the assistant to build `part` with `calls`, and waits for its plan. With `waits` the build then waits for a click. */
async function ask(page: Page, part: string, calls: Call[], waits: boolean) {
  await page.evaluate(
    ({ part, calls, waits }) => {
      const core = window.__acwMockCore;
      const call = { state: 'ok' as const, code: null, detail: null };
      const proposed = {
        steps: [`Make ${part}`],
        assertions: [{ id: 'there', kind: 'size', part, axis: 'Z', min_mm: 0, max_mm: 1000 }],
      };
      const steps = calls.map((step, i) => ({ id: `c${i}`, ...step, ...call }));
      const exported = { id: 'x', tool: 'export', input: { part, format: 'step' }, ...call };
      core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: proposed, ...call }] });
      core?.scriptReply({
        pieces: ['Building.'],
        calls: waits ? [...steps, exported] : steps,
        ...(waits ? { confirm: { call: 'x', why: 'after_outside_text' as const } } : {}),
      });
      core?.scriptReply({ pieces: ['Built.'] });
    },
    { part, calls, waits },
  );
  await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill(`Make ${part}`);
  await page.keyboard.press('Enter');
  await expect(assistant(page).getByRole('button', { name: 'Approve' })).toBeVisible();
}

/** Asks the assistant for the new part `part`, a plate of these sizes, and waits for its plan. The build then waits for a click. */
const plan = (page: Page, part: string, size: Point) => ask(page, part, boxOf(part, size), true);

/** Approves the plan; the build runs until its last call waits for the user's click. */
async function build(page: Page) {
  await assistant(page).getByRole('button', { name: 'Approve' }).click();
  await expect(assistant(page).getByRole('button', { name: 'Allow', exact: true })).toBeVisible();
}

/** Lets the build end, so its preview shows. */
async function finish(page: Page) {
  await assistant(page).getByRole('button', { name: 'Allow', exact: true }).click();
  await expect(change(page)).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
}

test('the first build of a large part shows whole without a click, and Accept leaves the view alone', async ({ page }) => {
  const { errors } = await newProject(page);
  const plate = firstPart(400, 300, 20);
  // The view an empty project starts with cuts such a plate off.
  expect(await takes(page, plate)).toBeGreaterThan(1);
  // What the user looked at before the build does not matter.
  await orbit(page, 60, 20);
  await plan(page, 'floor', [400, 300, 20]);
  await build(page);
  await finish(page);
  await expect.poll(() => takes(page, plate)).toBeLessThan(1);
  expect(await takes(page, plate)).toBeGreaterThan(0.5);

  await orbit(page, -90, 30);
  const turned = await camera(page);
  await change(page).getByRole('button', { name: 'Accept' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  expect(await camera(page)).toEqual(turned);
  expect(errors).toEqual([]);
});

test('a view turned or zoomed during the build stays, with the preview and after Accept', async ({ page }) => {
  await newProject(page);
  await plan(page, 'floor', [400, 300, 20]);
  await build(page);
  await orbit(page, 120, 40);
  await canvas(page).hover();
  await page.mouse.wheel(0, -240);
  const turned = await camera(page);
  await finish(page);
  await page.waitForTimeout(100);
  expect(await camera(page)).toEqual(turned);
  await change(page).getByRole('button', { name: 'Accept' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  expect(await camera(page)).toEqual(turned);
});

test('the preview shows whole beside the assistant, whose panel opens with it', async ({ page }) => {
  await newProject(page);
  await plan(page, 'floor', [900, 60, 20]);
  await build(page);
  await page.evaluate(() => {
    // The panel opens for the preview: Allow is clicked first, so the build ends while it is minimized.
    document.querySelector<HTMLButtonElement>('[data-action="panel.assistant.minimize"]')?.click();
  });
  await expect(assistant(page).getByRole('button', { name: 'Allow', exact: true })).toHaveCount(0);
  const wide = (await canvas(page).boundingBox())!.width;
  await page.evaluate(() => window.__acwMockCore?.invoke('chat_confirm', { allow: true }));
  await expect(change(page)).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  expect((await canvas(page).boundingBox())!.width).toBeLessThan(wide - 100);
  await expect.poll(() => takes(page, firstPart(900, 60, 20))).toBeLessThan(1);
});

test('a new part beside others is framed once, and a later preview only when it does not fit', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  await orbit(page, 60, 20);
  // The washer is small beside the car, and fills the view.
  await plan(page, 'washer', [12, 12, 2]);
  await build(page);
  await finish(page);
  await expect.poll(() => takes(page, corners(12, 12, 2))).toBeGreaterThan(0.4);
  expect(await takes(page, corners(12, 12, 2))).toBeLessThan(1);
  // The user moves the view while the preview shows, so Reject leaves it there.
  await canvas(page).hover();
  await page.mouse.wheel(0, 200);
  const placed = await camera(page);
  await change(page).getByRole('button', { name: 'Reject' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  expect(await camera(page)).toEqual(placed);
  await plan(page, 'washer', [10, 10, 2]);
  await build(page);
  await finish(page);
  await frames(page);
  expect(await camera(page)).toEqual(placed);
  await decide(page, 'Reject');
  await plan(page, 'washer', [80, 80, 2]);
  await build(page);
  await finish(page);
  await expect.poll(() => takes(page, corners(80, 80, 2))).toBeLessThan(1);
});

test('the shape form frames the first shape and follows it while its sizes grow', async ({ page }) => {
  await newProject(page);
  await project(page).getByRole('button', { name: 'New part' }).click();
  await page.keyboard.type('tower');
  await page.keyboard.press('Enter');
  await project(page).getByRole('button', { name: 'Add a shape…' }).click();
  const field = (name: string) => shape(page).getByLabel(name, { exact: true });
  await field('Length').fill('30');
  await field('Width').fill('30');
  await field('Height').fill('4');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect.poll(() => takes(page, firstPart(30, 30, 4))).toBeGreaterThan(0.4);
  const near = await camera(page);
  // Smaller, or larger and still in view: the view stays calm.
  await field('Height').fill('3');
  await expect.poll(() => page.evaluate(() => window.__acwScene?.extent('z'))).toEqual([0, 3]);
  expect(await camera(page)).toEqual(near);
  await field('Height').fill('400');
  await expect.poll(() => page.evaluate(() => window.__acwScene?.extent('z'))).toEqual([0, 400]);
  await expect.poll(() => takes(page, firstPart(30, 30, 400))).toBeLessThan(1);

  // Once the user turns the view, it is theirs.
  await orbit(page, 80, 10);
  const turned = await camera(page);
  await field('Height').fill('4000');
  await expect.poll(() => page.evaluate(() => window.__acwScene?.extent('z'))).toEqual([0, 4000]);
  expect(await camera(page)).toEqual(turned);
  await field('Height').fill('400');
  await shape(page).getByRole('button', { name: 'Add' }).click();
  await expect(shape(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  expect(await camera(page)).toEqual(turned);
});

/** Opens the shape form for the new part `name`, with a base of `length` x `width` mm. */
async function shapeOf(page: Page, name: string, length: number, width: number) {
  await project(page).getByRole('button', { name: 'New part' }).click();
  await page.keyboard.type(name);
  await page.keyboard.press('Enter');
  await project(page).getByRole('button', { name: 'Add a shape…' }).click();
  await shape(page).getByLabel('Length', { exact: true }).fill(String(length));
  await shape(page).getByLabel('Width', { exact: true }).fill(String(width));
}

const heightOf = (page: Page) => page.evaluate(() => window.__acwScene?.extent('z'));

test('a size that is half typed takes the view away and brings it back, before Add and with it (F-107)', async ({ page }) => {
  const { errors } = await openRacer(page);
  const start = await camera(page);
  await shapeOf(page, 'mast', 20, 20);
  const height = shape(page).getByLabel('Height', { exact: true });
  const mast = corners(20, 20, 55);
  // On the way to "5 mm" stands "5 m". The mocked core knows mm alone.
  await height.fill('5000');
  await expect.poll(() => heightOf(page)).toEqual([0, 5000]);
  await expect.poll(() => takes(page, corners(20, 20, 5000))).toBeLessThan(1);
  await height.fill('5');
  await expect.poll(() => heightOf(page)).toEqual([0, 40]);
  await expect.poll(() => takes(page, corners(20, 20, 5))).toBeGreaterThan(0.4);

  // Add comes before the preview of what was typed last.
  await height.fill('5000');
  await expect.poll(() => takes(page, corners(20, 20, 5000))).toBeLessThan(1);
  await height.fill('55');
  await shape(page).getByRole('button', { name: 'Add' }).click();
  await expect(shape(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '5');
  await expect.poll(() => takes(page, mast)).toBeGreaterThan(0.4);
  expect(await takes(page, mast)).toBeLessThan(1);

  // Cancel leaves nothing of it, so the view goes back to where it was.
  const added = await camera(page);
  expect(added).not.toEqual(start);
  await shapeOf(page, 'pole', 10, 10);
  await height.fill('5000');
  await expect.poll(() => takes(page, corners(10, 10, 5000))).toBeLessThan(1);
  await shape(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect.poll(() => camera(page)).toEqual(added);
  expect(errors).toEqual([]);
});

test('the shape form asked for again for another part frames that one', async ({ page }) => {
  await newProject(page);
  for (const name of ['tower', 'mast']) {
    await project(page).getByRole('button', { name: 'New part' }).click();
    await page.keyboard.type(name);
    await page.keyboard.press('Enter');
    await expect(project(page).getByRole('button', { name: called(name), exact: true })).toHaveAttribute('aria-pressed', 'true');
  }
  await project(page).getByRole('button', { name: 'Tower', exact: true }).click();
  await project(page).getByRole('button', { name: 'Add a shape…' }).click();
  // The user looks elsewhere, then turns to the other part without closing the form.
  await orbit(page, 80, 10);
  await project(page).getByRole('button', { name: 'Mast', exact: true }).click();
  await project(page).getByRole('button', { name: 'Add a shape…' }).click();
  const field = (name: string) => shape(page).getByLabel(name, { exact: true });
  await field('Length').fill('30');
  await field('Width').fill('30');
  await field('Height').fill('900');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect.poll(() => page.evaluate(() => window.__acwScene?.extent('z'))).toEqual([0, 900]);
  await expect.poll(() => takes(page, firstPart(30, 30, 900))).toBeLessThan(1);
});

test('a part that an undo brings back moves nothing, though the user has not moved the view', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await project(page).getByRole('button', { name: 'Spur gear', exact: true }).click({ button: 'right' });
  await page.getByRole('menu').getByRole('menuitem', { name: 'Delete part…' }).click();
  await page.getByRole('dialog', { name: 'Delete part Spur gear?' }).getByRole('button', { name: 'Delete' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  // Fit view, so the view is as the app left it, with no room for the gear beside the motor mount.
  await page.keyboard.press('f');
  const near = await camera(page);
  expect(await takes(page, [[90, 0, 8]])).toBeGreaterThan(1);
  await page.keyboard.press('Control+z');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await page.waitForTimeout(100);
  expect(await camera(page)).toEqual(near);
});

/** Opens the racer, whose parts then build one at a time: a wheel first, then the long chassis, the nose and the wing. */
async function openSlowly(page: Page) {
  await open(page);
  const built = await page.evaluateHandle(() => {
    window.__acwMockCore!.pickFolder('/projects/racer');
    return window.__acwMockCore!.buildOneByOne();
  });
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('status', { name: 'View status' })).toContainText('4');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  return async (bodies: number) => {
    await built.evaluate((next) => next());
    await expect(canvas(page)).toHaveAttribute('data-bodies', String(bodies));
  };
}

test('a project whose parts come one after the other ends with all of them in view', async ({ page }) => {
  const next = await openSlowly(page);
  await next(1);
  const wheel = await camera(page);
  await next(2);
  expect(await camera(page)).not.toEqual(wheel);
  await next(3);
  await next(4);
  const all = await camera(page);
  // The chassis is 360 mm long, and the wing 220 mm wide.
  expect(await takes(page, corners(360, 220, 40))).toBeLessThan(1);
  // As it opens every time, whichever part came first.
  await page.keyboard.press('0');
  expect(await camera(page)).toEqual(all);
});

test('a user who turns the view while a project opens keeps it', async ({ page }) => {
  const next = await openSlowly(page);
  await next(1);
  await orbit(page, 90, 30);
  const turned = await camera(page);
  for (const bodies of [2, 3, 4]) await next(bodies);
  expect(await camera(page)).toEqual(turned);
});

test('another project starts from the standard corner with all its parts in view', async ({ page }) => {
  await open(page);
  const openFolder = async (name: string) => {
    await page.evaluate((folder) => window.__acwMockCore?.pickFolder(folder), `/projects/${name}`);
    await page.keyboard.press('Control+K');
    await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Open project');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('banner')).toContainText(name);
  };
  await openFolder('gearbox');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await orbit(page, 120, 40);
  await page.mouse.wheel(0, -600);
  await expect(page.getByRole('button', { name: /^View: / })).toHaveText('View: Free');
  await openFolder('racer');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  await expect(page.getByRole('button', { name: /^View: / })).toHaveText('View: Iso');
  expect(await takes(page, corners(360, 220, 40))).toBeLessThan(1);
});

const MOTOR = 'Hobbywing QuicRun 3652SL G2 4000KV';

/** Has the assistant change `part` with `calls`, and waits for the preview. */
async function preview(page: Page, part: string, calls: Call[]) {
  await ask(page, part, calls, false);
  await assistant(page).getByRole('button', { name: 'Approve' }).click();
  await expect(change(page)).toBeVisible();
}

/** A motor of the component library on the top of `part`. */
const motorOn = (part: string): Call => ({
  tool: 'add_component',
  input: { part, id: 'motor', component: 'hobbywing-quicrun-3652sl-g2', on: { face: 'body.end' }, at_mm: [0, 0] },
});

async function openRacer(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  return opened;
}

/** Decides on the change that waits, and waits until its ghost is gone. */
async function decide(page: Page, how: 'Accept' | 'Reject') {
  await change(page).getByRole('button', { name: how }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
}

/** A new project with a mount of 50 x 40 x 4 mm, which the view frames. */
async function newMount(page: Page) {
  const opened = await newProject(page);
  await preview(page, 'mount', boxOf('mount', [50, 40, 4]));
  await decide(page, 'Accept');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  return opened;
}

/** The corners of the mount with the motor on it: the mocked core draws the motor's body as a box. */
const withMotor = (page: Page) =>
  page.evaluate(() => {
    const [x, y, z] = (['x', 'y', 'z'] as const).map((axis) => window.__acwScene!.extent(axis)!) as [[number, number], [number, number], [number, number]];
    return x.flatMap((a) => y.flatMap((b) => z.map((c) => [a, b, c] as [number, number, number])));
  });

test('a new part inside older ones shows through them, and stays in sight once it is accepted (F-205)', async ({ page }) => {
  const { errors } = await openRacer(page);
  await orbit(page, 60, 20);
  const before = await viewPicture(canvas(page));
  // The link lies wholly inside the chassis, under the wheel, the nose and the wing.
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  expect(await takes(page, corners(79, 9, 4))).toBeGreaterThan(0.4);
  // Four in front of each other hide about as much as one does alone.
  const solid = await page.evaluate(() => {
    const { bodies } = window.__acwScene! as unknown as { bodies: Map<string, { mesh: { material: { opacity: number } } }> };
    return [...bodies.values()].map(({ mesh }) => mesh.material.opacity);
  });
  expect(1 - solid.reduce((shows, opacity) => shows * (1 - opacity), 1)).toBeCloseTo(0.4);
  // They stay see-through, wherever the user looks from.
  await page.keyboard.press('5');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');

  await decide(page, 'Reject');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  // The user chose another view meanwhile, so that one stays.
  await expect(page.getByRole('button', { name: /^View: / })).toHaveText('View: Bottom');

  await page.keyboard.press('0');
  const iso = await viewPicture(canvas(page));
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await decide(page, 'Reject');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  expect((await viewPicture(canvas(page))).equals(iso)).toBe(true);
  expect(before.equals(iso)).toBe(false);

  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await decide(page, 'Accept');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '5');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  // A later change of the link lies inside the others just the same, and so does what a Reject leaves.
  const higher: Call[] = [{ tool: 'set_feature', input: { part: 'link', id: 'body', set: { distance_mm: 5 } } }];
  for (const how of ['Reject', 'Accept'] as const) {
    await preview(page, 'link', higher);
    await expect(canvas(page)).toHaveAttribute('data-aside', '4');
    await decide(page, how);
    await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  }
  // A change of another part is about that one.
  await preview(page, 'mast', boxOf('mast', [20, 20, 300]));
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await decide(page, 'Accept');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  // The link hides again once it is not what the user looks at, and a later change of it shows.
  await preview(page, 'link', [{ tool: 'set_feature', input: { part: 'link', id: 'body', set: { distance_mm: 6 } } }]);
  await expect(canvas(page)).toHaveAttribute('data-aside', '5');
  expect(errors).toEqual([]);
});

const selection = (page: Page) => page.getByRole('region', { name: 'Selection' });

/** Clicks where the point `at` of the model shows. */
async function clickAt(page: Page, at: Point) {
  const [[x, y]] = (await shownAt(page, [at])) as [[number, number]];
  await canvas(page).click({ position: { x, y } });
}

test('a part added inside an older one stays in sight until the user picks another (F-109)', async ({ page }) => {
  const { errors } = await openRacer(page);
  await project(page).getByRole('button', { name: 'New part' }).click();
  await page.keyboard.type('link');
  await page.keyboard.press('Enter');
  await project(page).getByRole('button', { name: 'Add a shape…' }).click();
  for (const [name, value] of [['Length', '79'], ['Width', '9'], ['Height', '4']]) await shape(page).getByLabel(name!, { exact: true }).fill(value!);
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await shape(page).getByRole('button', { name: 'Add' }).click();
  await expect(shape(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '5');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  expect(await takes(page, corners(79, 9, 4))).toBeGreaterThan(0.4);

  // The view stands among the parts that hide it, so a click beside it is for none of them.
  await clickAt(page, [30, 30, 0]);
  await expect(selection(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  // A turn of the view and a click beside the model are no sign that the user is done with it.
  await orbit(page, 60, 20);
  await page.keyboard.press('f');
  await canvas(page).click({ position: { x: 60, y: (await canvas(page).boundingBox())!.height - 60 } });
  await expect(selection(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  // A click on it is for it, through the parts that stand aside. Beside it, one is for them.
  await clickAt(page, [30, 0, 4]);
  await expect(selection(page)).toContainText('Link');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await clickAt(page, [0, 100, 20]);
  await expect(selection(page)).toContainText('Rear wing');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  // Now the parts around the link are solid, for a click too.
  await clickAt(page, [30, 0, 4]);
  await expect(selection(page)).toBeVisible();
  await expect(selection(page)).not.toContainText('Link');
  expect(errors).toEqual([]);
});

test('a part added before the preview of its last size stays in sight too (F-107, F-109)', async ({ page }) => {
  await openRacer(page);
  await shapeOf(page, 'link', 20000, 20000);
  const field = (name: string) => shape(page).getByLabel(name, { exact: true });
  await field('Height').fill('20000');
  // Nothing hides a box this large.
  await expect.poll(() => heightOf(page)).toEqual([0, 20000]);
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  // The preview of what is typed last is slower than Add.
  const release = await page.evaluateHandle(() => window.__acwMockCore!.hold('edit_calls_preview'));
  for (const [name, value] of [['Length', '79'], ['Width', '9'], ['Height', '4']]) await field(name!).fill(value!);
  await shape(page).getByRole('button', { name: 'Add' }).click();
  await release.evaluate((go) => go());
  await expect(shape(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '5');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await expect.poll(() => takes(page, corners(79, 9, 4))).toBeGreaterThan(0.4);
});

test('a part that the search finds inside older ones shows through them (F-109)', async ({ page }) => {
  const { errors } = await openRacer(page);
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await decide(page, 'Accept');
  const find = async (name: string) => {
    await page.keyboard.press('Control+k');
    await page.getByRole('dialog').getByRole('combobox').fill(name);
    await page.keyboard.press('Enter');
    await expect(selection(page)).toContainText(name);
  };
  // Another mode ends what the new part brought. From here on it is one among the others.
  await page.keyboard.press('Control+2');
  await page.keyboard.press('Control+1');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await find('Link');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  expect(await takes(page, corners(79, 9, 4))).toBeGreaterThan(0.4);
  // As with a new part, they turn solid once the user picks another and the picture holds them.
  await page.keyboard.press('f');
  await clickAt(page, [0, 100, 20]);
  await expect(selection(page)).toContainText('Rear wing');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  expect(errors).toEqual([]);
});

test('a form that takes a face gets that of the new part, and of the ones that stand aside elsewhere (F-205)', async ({ page }) => {
  await openRacer(page);
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await decide(page, 'Accept');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Hole', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Hole', exact: true })).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await clickAt(page, [30, 0, 4]);
  await expect(selection(page)).toContainText('Link');
  await clickAt(page, [30, 30, 0]);
  await expect(selection(page)).toBeVisible();
  await expect(selection(page)).not.toContainText('Link');
});

test('a part that was selected before the change ends it too when the user picks it again (F-109)', async ({ page }) => {
  await openRacer(page);
  const wing = project(page).getByRole('button', { name: 'Rear wing', exact: true });
  await wing.click();
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await decide(page, 'Accept');
  await page.keyboard.press('f');
  await frames(page);
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await wing.click();
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
});

test('no part turns solid around the view when the user picks another in the project tree (F-109)', async ({ page }) => {
  await openRacer(page);
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await decide(page, 'Accept');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  // The picture is about the link, and the chassis reaches out of it on both sides.
  expect(await takes(page, corners(360, 110, 6))).toBeGreaterThan(1);
  await project(page).getByRole('button', { name: 'Rear wing', exact: true }).click();
  await frames(page);
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await page.keyboard.press('f');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
});

test('a part made without a preview shows inside older ones too, in Design mode alone (F-109)', async ({ page }) => {
  await openRacer(page);
  const make = (part: string, size: Point) =>
    page.evaluate((calls) => window.__acwMockCore!.invoke('edit_calls', { calls, label: 'Make a part', based_on: 0 }), boxOf(part, size));
  await make('link', [79, 9, 4]);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '5');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  // Another mode shows the parts where they belong, and after it all is solid.
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await page.keyboard.press('Control+1');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '5');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
});

test('a preview shows inside a part that is selected too (F-205, F-110)', async ({ page }) => {
  await openRacer(page);
  await project(page).getByRole('button', { name: 'Chassis', exact: true }).click();
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  // The mark of the selection lies over the chassis, and the ghost's edges over the mark. A corner may fall between two dashes.
  await frames(page);
  const lines: number[] = [];
  for (const corner of corners(79, 9, 4)) lines.push(await lineAt(canvas(page), corner));
  expect(lines.filter((line) => line > 15).length).toBeGreaterThanOrEqual(4);
});

test('parts that hide little of a preview stay solid, and a hidden one that shows again does not cover it', async ({ page }) => {
  await openRacer(page);
  await preview(page, 'mast', boxOf('mast', [20, 20, 300]));
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await decide(page, 'Reject');

  for (const name of ['Wheel', 'Chassis', 'Nose', 'Rear wing']) {
    await project(page).getByRole('button', { name, exact: true }).click();
    await page.keyboard.press('h');
  }
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await page.getByRole('status', { name: 'View status' }).getByRole('button', { name: 'Show all' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
});

test('another mode asks anew which parts hide a change that waits, once its own parts stand there', async ({ page }) => {
  await openRacer(page);
  const lower: Call[] = [{ tool: 'set_feature', input: { part: 'nose', id: 'body', set: { distance_mm: 30 } } }];
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await assistant(page).getByRole('tab', { name: 'Assistant' }).click();
  await preview(page, 'nose', lower);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  // At its place the nose is in plain sight, and in Design mode it lies in the others.
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await page.keyboard.press('Control+1');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  await expect(canvas(page)).not.toHaveAttribute('data-aside', '0');
  const design = await canvas(page).getAttribute('data-aside');
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await frames(page);
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
  await page.keyboard.press('Control+3');
  await page.keyboard.press('Control+1');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  await expect(canvas(page)).toHaveAttribute('data-aside', design!);
});

test('Print prep and Analyze show their parts solid while a change waits inside them', async ({ page }) => {
  await openRacer(page);
  const pictures = async () => {
    const all: Buffer[] = [];
    for (const key of ['Control+3', 'Control+4']) {
      await page.keyboard.press(key);
      await page.keyboard.press('0');
      all.push(await viewPicture(canvas(page)));
    }
    return all;
  };
  const before = await pictures();
  await page.keyboard.press('Control+1');
  await preview(page, 'link', boxOf('link', [79, 9, 4]));
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  const during = await pictures();
  expect(during.map((picture, i) => picture.equals(before[i]!))).toEqual([true, true]);
});

test('the shape form shows its shape inside an older part too (F-107)', async ({ page }) => {
  await openRacer(page);
  await project(page).getByRole('button', { name: 'New part' }).click();
  await page.keyboard.type('link');
  await page.keyboard.press('Enter');
  await project(page).getByRole('button', { name: 'Add a shape…' }).click();
  const field = (name: string) => shape(page).getByLabel(name, { exact: true });
  await field('Length').fill('79');
  await field('Width').fill('9');
  await field('Height').fill('4');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(canvas(page)).toHaveAttribute('data-aside', '4');
  await shape(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(canvas(page)).toHaveAttribute('data-aside', '0');
});

test('a motor put on a plate shows whole in the preview; Reject brings the view back, Accept leaves it (F-205)', async ({ page }) => {
  const { errors } = await newMount(page);
  // What the user looked at before the build does not matter, and the view keeps its direction.
  await orbit(page, 60, 20);
  const near = await viewPicture(canvas(page));
  const placed = await camera(page);
  await preview(page, 'mount', [motorOn('mount')]);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '2');
  await expect.poll(async () => takes(page, await withMotor(page))).toBeLessThan(1);
  await expect(page.getByRole('button', { name: /^View: / })).toHaveText('View: Free');
  expect(await camera(page)).not.toEqual(placed);

  await decide(page, 'Reject');
  expect(await camera(page)).toEqual(placed);
  expect((await viewPicture(canvas(page))).equals(near)).toBe(true);

  await preview(page, 'mount', [motorOn('mount')]);
  await expect.poll(async () => takes(page, await withMotor(page))).toBeLessThan(1);
  const whole = await camera(page);
  await decide(page, 'Accept');
  await expect(canvas(page)).toHaveAttribute('data-standard-parts', '1');
  expect(await camera(page)).toEqual(whole);
  // An undo brings the view no nearer.
  await page.keyboard.press('Control+z');
  await expect(canvas(page)).toHaveAttribute('data-standard-parts', '0');
  expect(await camera(page)).toEqual(whole);
  expect(errors).toEqual([]);
});

for (const way of ['the tool bar', 'the right-click menu']) {
  test(`a motor put on a plate by hand from ${way} shows whole at once`, async ({ page }) => {
    await newMount(page);
    await orbit(page, 60, 20);
    const [[x, y]] = (await shownAt(page, [[25, 0, 4]])) as [[number, number]];
    if (way === 'the tool bar') {
      await canvas(page).click({ position: { x, y } });
      await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Component', exact: true }).click();
    } else {
      await canvas(page).click({ position: { x, y }, button: 'right' });
      await page.getByRole('menu').getByRole('menuitem', { name: 'Component…' }).click();
    }
    const form = page.getByRole('dialog', { name: 'Component', exact: true });
    await form.getByLabel('Component').selectOption(MOTOR);
    await form.getByRole('button', { name: 'Add' }).click();
    await expect(canvas(page)).toHaveAttribute('data-standard-parts', '1');
    await expect.poll(async () => takes(page, await withMotor(page))).toBeLessThan(1);
    await expect(page.getByRole('button', { name: /^View: / })).toHaveText('View: Free');
  });
}

test('a view the user moves during the preview, or put close to a detail before, stays where it is', async ({ page }) => {
  await newMount(page);
  await canvas(page).hover();
  await page.mouse.wheel(0, -900);
  const close = await camera(page);
  expect(await takes(page, corners(50, 40, 4))).toBeGreaterThan(1);
  await preview(page, 'mount', [motorOn('mount')]);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '2');
  await frames(page);
  expect(await camera(page)).toEqual(close);
  await decide(page, 'Reject');
  expect(await camera(page)).toEqual(close);

  await page.keyboard.press('f');
  await preview(page, 'mount', [motorOn('mount')]);
  await expect.poll(async () => takes(page, await withMotor(page))).toBeLessThan(1);
  await orbit(page, 80, 10);
  const turned = await camera(page);
  await decide(page, 'Reject');
  await frames(page);
  expect(await camera(page)).toEqual(turned);
});

test('a preview of a part that was there is framed again when the assistant opens beside it', async ({ page }) => {
  await newProject(page);
  await preview(page, 'floor', boxOf('floor', [100, 60, 20]));
  await decide(page, 'Accept');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  await ask(page, 'floor', [{ tool: 'set_feature', input: { part: 'floor', id: 'body', set: { distance_mm: 21 } } }], true);
  await build(page);
  await page.evaluate(() => {
    document.querySelector<HTMLButtonElement>('[data-action="panel.assistant.minimize"]')?.click();
  });
  await expect(assistant(page).getByRole('button', { name: 'Allow', exact: true })).toHaveCount(0);
  // The floor fills the wide picture, and Fit view leaves the view to the app.
  await page.keyboard.press('f');
  const floor = firstPart(100, 60, 21);
  expect(await takes(page, floor)).toBeLessThan(1);
  await page.evaluate(() => window.__acwMockCore?.invoke('chat_confirm', { allow: true }));
  await expect(change(page)).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect.poll(() => takes(page, floor)).toBeLessThan(1);
});

test('a longer wheelbase that pushes the wheels out of the picture takes the view along (F-111)', async ({ page }) => {
  await openRacer(page);
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  const row = page.locator('[data-layout-parameter]').getByRole('button', { name: /^wheelbase / });
  const card = page.locator('.layout').getByRole('group', { name: 'wheelbase', exact: true });
  const setTo = async (value: string) => {
    await card.getByLabel('Value', { exact: true }).fill(value);
    await page.keyboard.press('Enter');
    await expect(card).toHaveCount(0);
  };
  const front = () => page.evaluate(() => window.__acwScene!.extent('x')![1]);
  /** The middles of the outer sides of the wheels. */
  const wheels = (base: number) => [-1, 1].flatMap((x) => [-1, 1].map((y): Point => [(x * base) / 2, y * 140, 45]));
  await orbit(page, 40, 10);
  await row.click();
  await setTo('1500 mm');
  await expect.poll(front).toBeGreaterThan(700);
  await expect.poll(() => takes(page, wheels(1500))).toBeLessThan(1);
  // Turned while the form is open, the view is the user's.
  await row.click();
  await orbit(page, 80, 10);
  const turned = await camera(page);
  await setTo('4000 mm');
  await expect.poll(front).toBeGreaterThan(1900);
  await frames(page);
  expect(await camera(page)).toEqual(turned);
});

test('a redo takes the view along though the user turned it before (F-111)', async ({ page }) => {
  await openRacer(page);
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await page.locator('[data-layout-parameter]').getByRole('button', { name: /^wheelbase / }).click();
  const card = page.locator('.layout').getByRole('group', { name: 'wheelbase', exact: true });
  await card.getByLabel('Value', { exact: true }).fill('1500 mm');
  await page.keyboard.press('Enter');
  const front = () => page.evaluate(() => window.__acwScene!.extent('x')![1]);
  await expect.poll(front).toBeGreaterThan(700);
  await expect(card).toHaveCount(0);
  await page.keyboard.press('Control+z');
  await expect.poll(front).toBeLessThan(700);
  await page.keyboard.press('f');
  await orbit(page, 40, 10);
  await page.keyboard.press('Control+Shift+z');
  await expect.poll(front).toBeGreaterThan(700);
  const wheels = [-750, 750].flatMap((x) => [-140, 140].map((y): Point => [x, y, 45]));
  await expect.poll(() => takes(page, wheels)).toBeLessThan(1);
});

test('a view that holds each part, but not a box around them all, stays when one of them changes', async ({ page }) => {
  await openRacer(page);
  const parts: Point[][] = await page.evaluate(() => {
    const scene = window.__acwScene! as unknown as { bodies: Map<string, { parsed: { positions: Float32Array } }> };
    return [...scene.bodies.values()].map(({ parsed: { positions } }) =>
      Array.from({ length: positions.length / 3 }, (_, i) => [positions[3 * i]!, positions[3 * i + 1]!, positions[3 * i + 2]!] as [number, number, number]),
    );
  });
  const all = parts.flat();
  const range = (axis: number) => [Math.min(...all.map((p) => p[axis]!)), Math.max(...all.map((p) => p[axis]!))];
  const around = range(0).flatMap((x) => range(1).flatMap((y) => range(2).map((z): Point => [x, y, z])));
  await canvas(page).hover();
  for (let step = 0; step < 60 && (await takes(page, around)) < 1.01; step += 1) {
    await page.mouse.wheel(0, -40);
    await frames(page);
  }
  expect(await takes(page, around)).toBeGreaterThan(1.01);
  expect(await takes(page, all)).toBeLessThan(1);
  const near = await camera(page);
  await preview(page, 'nose', [{ tool: 'set_feature', input: { part: 'nose', id: 'body', set: { distance_mm: 1 } } }]);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await frames(page);
  expect(await camera(page)).toEqual(near);
});
