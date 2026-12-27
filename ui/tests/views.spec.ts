import { expect, test, type Page } from '@playwright/test';
import { called, open, viewPicture } from './app';

// Which parts the viewport shows and where it looks from (F-109): the eye
// of each part, "Show only this part", the standard views with their keys,
// and what brings a hidden part back. Hiding belongs to the window: the
// core hears nothing of it (AD-01). The mocked project `car` has four
// parts where a car has them: the nose cone stands over two wheels of one
// shape in one place, and beside a side pod.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
// Hidden too: without a project, the start page covers the view.
const canvas = (page: Page) => page.getByRole('main', { includeHidden: true }).locator('canvas');
const selection = (page: Page) => page.getByRole('region', { name: 'Selection' });
const hiddenParts = (page: Page) => page.getByRole('status', { name: 'View status' });
const viewMenu = (page: Page) => page.getByRole('button', { name: /^View: / });
const part = (page: Page, id: string) => project(page).getByRole('button', { name: called(id), exact: true });
const eye = (page: Page, id: string) => project(page).getByRole('button', { name: new RegExp(`^(Hide|Show) ${called(id)}$`) });
const only = (page: Page, id: string) => project(page).getByRole('button', { name: `Show only ${called(id)}` });
/** "Show only" stands with the details of the open part, so a click on its name comes first. */
async function showOnly(page: Page, id: string) {
  await part(page, id).click();
  await only(page, id).click();
}

/** The middle of the wheels' tops, where the bearing seat of their hub is; the nose cone's top is at 50 mm. */
const HUB: [number, number, number] = [60, 0, 25];
const NOSE_TOP: [number, number, number] = [60, 0, 50];
/** On the front of the nose cone, with no other part behind it. */
const NOSE_ALONE: [number, number, number] = [170, -35, 10];
const WHEEL_TOP: [number, number, number] = [50, -10, 25];
const POD_TOP: [number, number, number] = [60, 40, 40];

async function openProject(page: Page, name: string) {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  return opened;
}

const PARTS = ['nose_cone', 'side_pod', 'wheel_front', 'wheel_rear'];
const wheel = (id: string) => id.startsWith('wheel');

/** Waits until the viewport shows `parts` and no other, and each eye says so. */
async function shows(page: Page, parts: string[]) {
  for (const id of PARTS) {
    await expect(eye(page, id)).toHaveAccessibleName(`${parts.includes(id) ? 'Hide' : 'Show'} ${called(id)}`);
  }
  // The two wheels share one mesh.
  const meshes = parts.filter((id) => !wheel(id)).length + (parts.some(wheel) ? 1 : 0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(meshes));
}

async function openCar(page: Page) {
  const opened = await openProject(page, 'car');
  await shows(page, PARTS);
  return opened;
}

const pointOf = (page: Page, at: [number, number, number]) =>
  page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], at);

/** Clicks the canvas where the model's point `at` shows. */
async function clickAt(page: Page, at: [number, number, number], options: Parameters<ReturnType<typeof canvas>['click']>[0] = {}) {
  const [x, y] = await pointOf(page, at);
  await canvas(page).click({ position: { x: x ?? 0, y: y ?? 0 }, ...options });
}

/** The commands the window sent the core so far. */
const commands = (page: Page) => page.evaluate(() => window.__acwMockCore?.calls.map((c) => c.command) ?? []);

/** Makes the first extrusion of `part` `depth` mm deep, as a hand edit does; the part rebuilds. */
async function deepen(page: Page, id: string, depth: number) {
  await page.evaluate(
    ([part, distance_mm]) =>
      window.__acwMockCore?.invoke('edit_call', {
        tool: 'set_feature',
        input: { part, id: 'body', set: { distance_mm } },
        label: 'Deeper',
        based_on: 0,
      }),
    [id, depth] as const,
  );
}

/** Asks the mocked model for a rear wheel `depth` mm deep, and approves its plan, so the change waits. */
async function proposeWheel(page: Page, depth: number) {
  await page.evaluate((distance_mm) => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    const plan = {
      steps: ['Make the rear wheel wider'],
      assertions: [{ id: 'wide', kind: 'size', part: 'wheel_rear', axis: 'Z', min_mm: distance_mm - 1, max_mm: distance_mm + 1 }],
    };
    const build = { part: 'wheel_rear', id: 'body', set: { distance_mm } };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
    core?.scriptReply({ pieces: ['Building.'], calls: [{ id: 'b', tool: 'set_feature', input: build, ...call }] });
    core?.scriptReply({ pieces: ['Built.'] });
  }, depth);
  await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('A wider rear wheel');
  await page.keyboard.press('Enter');
  await expect(plan(page)).toContainText('Waits for your approval');
}

const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const plan = (page: Page) => assistant(page).getByRole('region', { name: 'Plan from the assistant' });

async function approve(page: Page) {
  await plan(page).getByRole('button', { name: 'Approve' }).click();
  await expect(assistant(page).getByRole('group', { name: "The assistant's change" })).toBeVisible();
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

test('among four overlapping parts, two clicks leave only the wheel, and its hub can be selected', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  // The nose cone stands over the wheels.
  await clickAt(page, HUB);
  await expect(selection(page).getByRole('listitem')).toHaveText(['Nose cone: body.end']);
  // The picture of the project comes on its own time, and once.
  await expect.poll(() => commands(page), { timeout: 15_000 }).toContain('project_picture');
  const before = await commands(page);
  const saved = await page.evaluate(() => window.__acwMockCore?.invoke('project_snapshot'));

  await part(page, 'wheel_rear').click();
  await only(page, 'wheel_rear').click();
  await shows(page, ['wheel_rear']);
  await expect(only(page, 'wheel_rear')).toHaveAttribute('aria-pressed', 'true');
  await expect(hiddenParts(page)).toContainText('Hidden parts: 3');
  await clickAt(page, HUB);
  // The front wheel has the same mesh in the same place: the click is on the one that shows.
  await expect(selection(page).getByRole('listitem')).toHaveText([/^Wheel rear: hub\[c\]\.wall/]);

  // The core heard of the two clicks on a part and a face, and of nothing else but the question for the face's sizes.
  const heard = (await commands(page)).slice(before.length).filter((command) => command !== 'model_sizes');
  expect(heard).toEqual(['project_snapshot', 'selection_set', 'selection_set']);
  const now = await page.evaluate(() => window.__acwMockCore?.invoke('project_snapshot'));
  expect(now?.slices.project).toEqual(saved?.slices.project);
  expect(now?.slices.parts).toEqual(saved?.slices.parts);

  // The same button brings every part back.
  await only(page, 'wheel_rear').click();
  await shows(page, PARTS);
  await expect(hiddenParts(page)).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the eye hides and shows a part, and a hidden part takes no click, no measure and no section cut', async ({ page }) => {
  const { errors } = await openCar(page);
  await expect(eye(page, 'nose_cone')).toHaveAccessibleName('Hide Nose cone');
  await eye(page, 'nose_cone').click();
  await expect(eye(page, 'nose_cone')).toHaveAccessibleName('Show Nose cone');
  await shows(page, ['side_pod', 'wheel_front', 'wheel_rear']);

  // The click goes through to the wheel below. Both wheels are there; the first takes it.
  await clickAt(page, WHEEL_TOP);
  await expect(selection(page).getByRole('listitem')).toHaveText(['Wheel front: body.end']);
  // An edge too: the nose cone in front of it hides it no more.
  await clickAt(page, [60, -20, 25]);
  await expect(selection(page).getByRole('listitem')).toHaveText([
    'Wheel front: the edge between body.end and body.side[front]',
  ]);
  // Where only the nose cone was, a click meets nothing.
  await clickAt(page, NOSE_ALONE);
  await expect(selection(page)).toHaveCount(0);
  // Neither does a right-click, which opens the menu only on something.
  await clickAt(page, NOSE_ALONE, { button: 'right' });
  await expect(page.getByRole('menu')).toHaveCount(0);

  // Measuring takes no face of it either.
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  await clickAt(page, NOSE_ALONE);
  await expect(canvas(page)).toHaveAttribute('data-picked', '0');
  await clickAt(page, WHEEL_TOP);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await page.getByRole('button', { name: 'Select', exact: true }).click();

  // The section spans what shows: up to the side pod's 40 mm, not the nose cone's 50.
  await page.getByRole('button', { name: 'Section view' }).click();
  const cut = page.getByRole('group', { name: 'Section' }).getByRole('slider', { name: 'Cut at' });
  await expect(cut).toHaveAttribute('max', '40');
  await eye(page, 'nose_cone').click();
  await expect(cut).toHaveAttribute('max', '50');
  await shows(page, PARTS);
  expect(errors).toEqual([]);
});

test('keys, the palette and the right-click menu hide the selected parts and show only them', async ({ page }) => {
  await openCar(page);
  // Nothing is selected: the keys do nothing.
  await page.keyboard.press('i');
  await page.keyboard.press('h');
  await shows(page, PARTS);

  await clickAt(page, NOSE_TOP);
  await expect(selection(page).getByRole('listitem')).toHaveText(['Nose cone: body.end']);
  await page.keyboard.press('h');
  await shows(page, ['side_pod', 'wheel_front', 'wheel_rear']);
  await page.keyboard.press('h');
  await shows(page, PARTS);
  await page.keyboard.press('i');
  await shows(page, ['nose_cone']);
  await expect(only(page, 'nose_cone')).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Shift+H');
  await shows(page, PARTS);

  // A key right after a click means the part clicked, not the one before it.
  await page.evaluate(() => window.__acwMockCore?.slow('selection_set', 300));
  await part(page, 'side_pod').click();
  await page.keyboard.press('i');
  await shows(page, ['side_pod']);
  await page.keyboard.press('Shift+H');
  await part(page, 'nose_cone').click();
  await page.keyboard.press('h');
  await shows(page, ['side_pod', 'wheel_front', 'wheel_rear']);
  await page.keyboard.press('Shift+H');
  await shows(page, PARTS);
  await page.evaluate(() => window.__acwMockCore?.slow('selection_set', 0));

  // Two parts at once: a wheel and the side pod, with the nose cone out of the way.
  await page.keyboard.press('h');
  await clickAt(page, WHEEL_TOP);
  await clickAt(page, POD_TOP, { modifiers: ['Shift'] });
  await expect(selection(page).getByRole('listitem')).toHaveCount(2);
  await page.keyboard.press('i');
  await shows(page, ['side_pod', 'wheel_front']);
  await hiddenParts(page).getByRole('button', { name: 'Show all' }).click();
  await shows(page, PARTS);

  // The menu, on the part under the pointer.
  await clickAt(page, NOSE_TOP, { button: 'right' });
  await page.getByRole('menu').getByRole('menuitem', { name: 'Hide this part' }).click();
  await shows(page, ['side_pod', 'wheel_front', 'wheel_rear']);
  await part(page, 'side_pod').click({ button: 'right' });
  await page.getByRole('menu').getByRole('menuitemcheckbox', { name: 'Show only this part' }).click();
  await shows(page, ['side_pod']);
  await expect(only(page, 'side_pod')).toHaveAttribute('aria-pressed', 'true');

  // The palette has the way back, and each part's own (NF-20).
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await page.keyboard.press('Control+K');
  await palette.getByRole('combobox').fill('Show all parts');
  await page.keyboard.press('Enter');
  await shows(page, PARTS);
  await page.keyboard.press('Control+K');
  await palette.getByRole('combobox').fill('Show only wheel_front');
  await page.keyboard.press('Enter');
  await shows(page, ['wheel_front']);
});

for (const theme of ['light', 'dark'] as const) {
  test(`each standard view shows the same picture after any orbit, in ${theme}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme });
    const { errors } = await openCar(page);
    const views = [
      ['0', 'Iso'],
      ['1', 'Front'],
      ['2', 'Top'],
      ['3', 'Right'],
      ['4', 'Back'],
      ['5', 'Bottom'],
      ['6', 'Left'],
    ] as const;
    const pictures: Buffer[] = [];
    for (const [key, name] of views) {
      await page.keyboard.press(key);
      await expect(viewMenu(page)).toHaveText(`View: ${name}`);
      pictures.push(await viewPicture(canvas(page)));
    }
    // Each view is a picture of its own: the two wheels and the side pod make no two sides alike.
    expect(new Set(pictures.map((p) => p.toString('base64'))).size).toBe(views.length);

    for (const [i, [key, name]] of views.entries()) {
      await orbit(page, 90 + 40 * i, i % 2 === 0 ? 50 : -60);
      await page.mouse.wheel(0, i % 2 === 0 ? 300 : -200);
      await expect(viewMenu(page)).toHaveText('View: Free');
      await page.keyboard.press(key);
      await expect(viewMenu(page)).toHaveText(`View: ${name}`);
      await expect.poll(async () => (await viewPicture(canvas(page))).equals(pictures[i]!), { message: name }).toBe(true);
    }
    expect(errors).toEqual([]);
  });
}

test('the view menu lists the views with their keys, and marks the one that shows', async ({ page }) => {
  await openCar(page);
  await viewMenu(page).click();
  const menu = page.getByRole('menu', { name: 'Standard views, lines and labels' });
  const items = menu.getByRole('menuitemradio');
  const lines = menu.getByRole('group', { name: 'Lines between smooth faces' }).getByRole('menuitemradio');
  await expect(lines).toHaveText(['Like sharp edges', 'Lighter', 'Hidden']);
  await expect(items).toHaveText(['Iso 0', 'Front 1', 'Back 4', 'Left 6', 'Right 3', 'Top 2', 'Bottom 5', 'Like sharp edges', 'Lighter', 'Hidden']);
  await expect(items.nth(0)).toHaveAttribute('aria-checked', 'true');
  await expect(items.nth(0)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(menu).toHaveCount(0);
  await expect(viewMenu(page)).toHaveText('View: Front');
  await expect(viewMenu(page)).toBeFocused();
  // The front looks along +Y: X points right, and Z up.
  const [origin, x, z] = [await pointOf(page, [0, 0, 0]), await pointOf(page, [10, 0, 0]), await pointOf(page, [0, 0, 10])];
  expect(x[0]!).toBeGreaterThan(origin[0]! + 5);
  expect(Math.abs(x[1]! - origin[1]!)).toBeLessThan(0.5);
  expect(z[1]!).toBeLessThan(origin[1]! - 5);
  expect(Math.abs(z[0]! - origin[0]!)).toBeLessThan(0.5);

  await viewMenu(page).click();
  await expect(items.nth(1)).toHaveAttribute('aria-checked', 'true');
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  await expect(viewMenu(page)).toBeFocused();
  // A press beside the menu closes it.
  await viewMenu(page).click();
  await page.getByRole('main').click({ position: { x: 300, y: 20 } });
  await expect(menu).toHaveCount(0);
});

test('a view keeps the selected part in the middle', async ({ page }) => {
  await openCar(page);
  const box = (await canvas(page).boundingBox())!;
  const offset = async (at: [number, number, number]) => {
    const [x, y] = await pointOf(page, at);
    return Math.hypot((x ?? 0) - box.width / 2, (y ?? 0) - box.height / 2);
  };
  // Without a selection, the middle of all four: x 0 to 180, y -35 to 55, z 0 to 50.
  await page.keyboard.press('2');
  await expect.poll(() => offset([90, 10, 25])).toBeLessThan(2);
  await part(page, 'side_pod').click();
  await expect(selection(page).getByRole('listitem')).toHaveText(['Side pod (the whole part)']);
  for (const key of ['2', '1', '3', '0']) {
    await page.keyboard.press(key);
    // The middle of the side pod: 120 x 30 x 40 mm around [60, 40].
    await expect.poll(() => offset([60, 40, 20])).toBeLessThan(2);
  }
});

test('a finding on a hidden part shows the part again', async ({ page }) => {
  await openCar(page);
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('wheel_rear', [
      { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['body.start'] },
    ]),
  );
  await showOnly(page, 'side_pod');
  await shows(page, ['side_pod']);
  const row = page
    .getByRole('region', { name: 'Checks and history' })
    .getByRole('region', { name: 'Wheel rear', exact: true })
    .locator('li[data-check="overhang"]');
  await row.getByRole('button', { name: 'Show' }).click();
  await expect(selection(page).getByRole('listitem')).toHaveText(['Wheel rear: body.start']);
  await shows(page, ['side_pod', 'wheel_rear']);
  await expect(canvas(page)).toHaveAttribute('data-marked', '1');

  // So does the next step's link to it (F-906).
  await eye(page, 'wheel_rear').click();
  await shows(page, ['side_pod']);
  await page.locator('[data-next-step]').getByRole('button', { name: 'Overhang 90°' }).click();
  await shows(page, ['side_pod', 'wheel_rear']);
});

test('a plan and a change that waits show the hidden parts they point at', async ({ page }) => {
  const { errors } = await openCar(page);
  await showOnly(page, 'side_pod');
  await shows(page, ['side_pod']);
  await proposeWheel(page, 30);
  await shows(page, ['side_pod', 'wheel_rear']);

  // The user may hide it once more; the change that then waits for Accept shows it again.
  await eye(page, 'wheel_rear').click();
  await shows(page, ['side_pod']);
  await approve(page);
  await expect(eye(page, 'wheel_rear')).toHaveAccessibleName('Hide Wheel rear');
  expect(errors).toEqual([]);
});

test('a hidden part stays hidden while it rebuilds, and a measured face keeps its mark', async ({ page }) => {
  await openCar(page);
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  await clickAt(page, NOSE_TOP);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await eye(page, 'side_pod').click();
  await shows(page, ['nose_cone', 'wheel_front', 'wheel_rear']);

  // Meshes that take a moment to load, and every count of drawn bodies meanwhile.
  await page.evaluate(() => {
    const mock = window.__acwMockCore!;
    const original = mock.mesh.bind(mock);
    mock.mesh = (handle: string) => new Promise((done) => setTimeout(() => done(original(handle)), 300));
    const canvas = document.querySelector('main canvas')!;
    const seen: (string | null)[] = [];
    new MutationObserver(() => seen.push(canvas.getAttribute('data-bodies'))).observe(canvas, { attributeFilter: ['data-bodies'] });
    (window as unknown as { __seen: typeof seen }).__seen = seen;
  });
  const extent = () => page.evaluate(() => window.__acwScene?.extent('z')?.[1]);
  await deepen(page, 'side_pod', 80);
  await expect.poll(() => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').length)).toBe(1);
  await page.waitForTimeout(600);
  expect(await page.evaluate(() => (window as unknown as { __seen: string[] }).__seen)).toEqual([]);
  expect(await extent()).toBe(50);

  // The nose cone rebuilds: its measured face is marked on the new mesh.
  await page.evaluate(() =>
    window.__acwMockCore?.invoke('edit_call', {
      tool: 'set_feature',
      input: { part: 'nose_cone', id: 'body', set: { distance_mm: 55 } },
      label: 'Deeper',
      based_on: 1,
    }),
  );
  await expect.poll(extent).toBe(55);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await eye(page, 'side_pod').click();
  await expect.poll(extent).toBe(80);
});

test('the ghost of a hidden part takes no room in the cut or the view', async ({ page }) => {
  await openCar(page);
  await proposeWheel(page, 120);
  await approve(page);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await page.getByRole('button', { name: 'Section view' }).click();
  const cut = page.getByRole('group', { name: 'Section' }).getByRole('slider', { name: 'Cut at' });
  await expect(cut).toHaveAttribute('max', /^120/);
  await eye(page, 'wheel_rear').click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(cut).toHaveAttribute('max', '50');
  await eye(page, 'wheel_rear').click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(cut).toHaveAttribute('max', /^120/);
  await page.getByRole('button', { name: 'Section view' }).click();

  // The fit after "Show only" already leaves the ghost out: another fit changes nothing.
  await showOnly(page, 'side_pod');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  const corner = async () => (await pointOf(page, [120, 25, 0])).map((c) => Math.round(c * 100) / 100);
  const shown = await corner();
  await page.keyboard.press('f');
  await page.waitForTimeout(100);
  expect(await corner()).toEqual(shown);
});

test('another fix for a hidden part shows it again (F-214)', async ({ page }) => {
  await openProject(page, 'gearbox');
  await project(page).getByRole('option', { name: /Corners/ }).click();
  const radius = project(page).getByRole('textbox', { name: 'Radius (mm) of Motor mount · Corners' });
  await radius.fill('30');
  await radius.press('Enter');
  const previews = page.getByRole('region', { name: 'Guided recovery' }).getByRole('button', { name: 'Preview fix' });
  await expect(previews).toHaveCount(2);
  await eye(page, 'motor_mount').click();
  await previews.nth(1).click();
  await expect(eye(page, 'motor_mount')).toHaveAccessibleName('Hide Motor mount');
  await eye(page, 'motor_mount').click();
  await expect(eye(page, 'motor_mount')).toHaveAccessibleName('Show Motor mount');
  await previews.first().click();
  await expect(eye(page, 'motor_mount')).toHaveAccessibleName('Hide Motor mount');
});

test('the eye and "Show only" cover nothing of a part\'s row in the narrowest panel', async ({ page }) => {
  await openCar(page);
  await page.getByRole('separator', { name: 'Resize the project panel' }).press('Home');
  for (const id of PARTS) {
    await part(page, id).click();
    await only(page, id).focus();
    const row = project(page).locator('.parts > li', { has: page.locator(`[data-action="part.eye.${id}"]`) });
    const buttons = [await eye(page, id).boundingBox(), await only(page, id).boundingBox()];
    const others = [await part(page, id).boundingBox(), await row.locator('.status').boundingBox(), await row.locator('.what').boundingBox()];
    for (const button of buttons) {
      for (const other of others) {
        if (!button || !other) throw new Error('not in view');
        const apart =
          button.x + button.width <= other.x + 0.5 || other.x + other.width <= button.x + 0.5 ||
          button.y + button.height <= other.y + 0.5 || other.y + other.height <= button.y + 0.5;
        expect(apart, `${id}: ${JSON.stringify([button, other])}`).toBe(true);
      }
    }
  }
});

test('another project starts with every part in view, and one part alone has nothing to be shown without', async ({ page }) => {
  await openCar(page);
  await showOnly(page, 'side_pod');
  await shows(page, ['side_pod']);
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await page.keyboard.press('Control+K');
  await palette.getByRole('combobox').fill('Close project');
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/car'));
  await page.getByRole('main', { name: 'Your projects' }).getByRole('button', { name: 'Open project…' }).click();
  await shows(page, PARTS);
});

test('hiding and the views speak German', async ({ page }) => {
  await openCar(page);
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Ansicht: Iso' })).toBeVisible();
  const tree = page.getByRole('complementary', { name: 'Projekt', exact: true });
  await tree.getByRole('button', { name: 'Nose cone ausblenden' }).click();
  await expect(tree.getByRole('button', { name: 'Nose cone einblenden' })).toBeVisible();
  await expect(page.getByRole('status', { name: 'Ansichtsstatus' })).toContainText('Ausgeblendete Teile: 1');
});
