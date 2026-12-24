import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// What the view frames by itself (F-109; docs/architecture.md, "Viewport",
// "Framing"): a project as its parts come, and the first shape of a new
// part, from the assistant or from the shape form. What the user does with
// the view ends it.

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

/** Asks the assistant for the new part `part`, a plate of these sizes, and waits for its plan. The build then waits for a click. */
async function plan(page: Page, part: string, [length_mm, width_mm, distance_mm]: Point) {
  await page.evaluate(
    ({ part, length_mm, width_mm, distance_mm }) => {
      const core = window.__acwMockCore;
      const call = { state: 'ok' as const, code: null, detail: null };
      const proposed = {
        steps: [`Make ${part}`],
        assertions: [{ id: 'thick', kind: 'size', part, axis: 'Z', min_mm: distance_mm - 1, max_mm: distance_mm + 1 }],
      };
      const outline = { id: 'outline', rect: { centre_mm: [0, 0], length_mm, width_mm } };
      core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: proposed, ...call }] });
      core?.scriptReply({
        pieces: ['Building.'],
        calls: [
          { id: 'c', tool: 'create_part', input: { part }, ...call },
          { id: 's', tool: 'add_sketch', input: { part, id: 'body_sketch', on: { plane: 'XY' }, entities: [outline] }, ...call },
          { id: 'e', tool: 'add_extrude', input: { part, id: 'body', profile: 'body_sketch', distance_mm, operation: 'new' }, ...call },
          { id: 'x', tool: 'export', input: { part, format: 'step' }, ...call },
        ],
        confirm: { call: 'x', why: 'after_outside_text' },
      });
      core?.scriptReply({ pieces: ['Built.'] });
    },
    { part, length_mm, width_mm, distance_mm },
  );
  await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill(`Make ${part}`);
  await page.keyboard.press('Enter');
  await expect(assistant(page).getByRole('button', { name: 'Approve' })).toBeVisible();
}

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

test('a new part beside others is framed once, and a later preview moves nothing', async ({ page }) => {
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
  await change(page).getByRole('button', { name: 'Reject' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');

  await canvas(page).hover();
  await page.mouse.wheel(0, 200);
  const placed = await camera(page);
  await plan(page, 'washer', [80, 80, 2]);
  await build(page);
  await finish(page);
  await page.waitForTimeout(100);
  expect(await camera(page)).toEqual(placed);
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
