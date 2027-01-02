import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// What the viewport writes on the model (F-109): the name of a picked face
// or edge, how much a waiting change alters a size (F-205), and a sign at
// each open finding, whose click opens its row in the Checks tab (F-504).
// The mocked project `gearbox` has two boxes side by side: motor_mount, 60 x
// 40 x 4 mm, and spur_gear, 40 x 40 x 8 mm, 10 mm to its right.

type Point = [number, number, number];

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
// Hidden too: without a project, the start page covers the view.
const canvas = (page: Page) => page.getByRole('main', { includeHidden: true }).locator('canvas');
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant' });
const names = (page: Page) => page.locator('.label.name');
const sizes = (page: Page) => page.locator('.label.size');
const signs = (page: Page) => page.locator('.label.sign');
const row = (page: Page, part: string, check: string) => page.locator(`section[data-part="${part}"] li[data-check="${check}"]`);

const MOUNT_TOP: Point = [30, 0, 4];
const GEAR_TOP: Point = [90, 0, 8];

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  return opened;
}

const onCanvas = (page: Page, at: Point) => page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], at);

async function clickAt(page: Page, at: Point, options: Parameters<ReturnType<typeof canvas>['click']>[0] = {}) {
  const [x, y] = await onCanvas(page, at);
  await canvas(page).click({ position: { x: x ?? 0, y: y ?? 0 }, ...options });
}

/** The checks find a ledge on the mount's front, and an island on its top once `fails`. */
async function find(page: Page, fails = false) {
  await page.evaluate((failed) => {
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces: ['base.side[front]'] },
      ...(failed ? [{ check: 'island' as const, status: 'fail' as const, count: 1, faces: ['base.end'] }] : []),
    ]);
  }, fails);
}

/** Has the assistant change parameter `name`; its preview then waits. */
async function change(page: Page, name: string, value: string) {
  await page.evaluate(
    ([parameter, to]) => {
      const core = window.__acwMockCore;
      const call = { state: 'ok' as const, code: null, detail: null };
      const plan = { steps: ['Change it'], assertions: [{ id: 'a', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 0.1, max_mm: 500 }] };
      core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
      core?.scriptReply({ pieces: ['Building.'], calls: [{ id: 'c', tool: 'set_parameter', input: { name: parameter, value: to }, ...call }] });
      core?.scriptReply({ pieces: ['Built.'] });
    },
    [name, value],
  );
  await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('Change it');
  await page.keyboard.press('Enter');
  await assistant(page).getByRole('button', { name: 'Approve' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
}

/** Turns the view by a drag over the empty corner of the canvas. */
async function orbit(page: Page, x: number, y: number) {
  const box = (await canvas(page).boundingBox())!;
  const [fromX, fromY] = [box.x + box.width / 2, box.y + box.height - 90];
  await page.mouse.move(fromX, fromY);
  await page.mouse.down();
  await page.mouse.move(fromX + x, fromY + y, { steps: 8 });
  await page.mouse.up();
}

test('a picked face and a picked edge show their names beside them, at one size', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await expect(names(page)).toHaveCount(0);
  await clickAt(page, MOUNT_TOP);
  await expect(names(page)).toHaveText(['base.end']);
  await expect(names(page)).toBeVisible();
  // It stands near its face, not on another part.
  const [x, y] = await onCanvas(page, MOUNT_TOP);
  const canvasAt = (await canvas(page).boundingBox())!;
  const label = (await names(page).boundingBox())!;
  const away = Math.hypot(label.x + label.width / 2 - canvasAt.x - x!, label.y + label.height / 2 - canvasAt.y - y!);
  expect(away).toBeLessThan(160);

  await clickAt(page, [90, -20, 8], { modifiers: ['Shift'] });
  await expect(names(page)).toHaveText(['base.end', 'Edge blank.end, blank.side[front]']);

  // The wheel zooms the model, not the name.
  const near = await onCanvas(page, [0, 0, 0]);
  await canvas(page).hover();
  await page.mouse.wheel(0, 360);
  await expect.poll(() => onCanvas(page, [0, 0, 0])).not.toEqual(near);
  await expect(names(page).first()).toBeVisible();
  const zoomed = (await names(page).first().boundingBox())!;
  expect([zoomed.width, zoomed.height]).toEqual([label.width, label.height]);

  await page.keyboard.press('Escape');
  await expect(names(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a name stays beside an open form, and with a face whose middle is out of the picture', async ({ page }) => {
  await openGearbox(page);
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Fillet', exact: true }).click();
  const form = page.getByRole('dialog', { name: 'Fillet', exact: true });
  await clickAt(page, [60, 0, 4]);
  await expect(names(page)).toHaveText(['Edge base.end, base.side[right]']);
  await expect(names(page)).toBeVisible();
  // The name stands beside the form, within its height. The form grows with the picked edge, and the name makes room a frame later.
  await expect
    .poll(async () => {
      const [label, panel] = [(await names(page).boundingBox())!, (await form.boundingBox())!];
      return {
        beside: label.x > panel.x + panel.width || label.x + label.width < panel.x,
        withinItsHeight: label.y < panel.y + panel.height,
      };
    })
    .toEqual({ beside: true, withinItsHeight: true });
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);

  await clickAt(page, MOUNT_TOP);
  await expect(names(page)).toHaveText(['base.end']);
  const box = (await canvas(page).boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  for (let i = 0; i < 6; i += 1) await page.mouse.wheel(0, -400);
  await page.keyboard.down('Shift');
  await orbit(page, 0, -300);
  await page.keyboard.up('Shift');
  const [, middle] = await onCanvas(page, MOUNT_TOP);
  expect(middle).toBeLessThan(0);
  await expect(names(page)).toBeVisible();
});

test('measuring names the picked faces, also two of one name', async ({ page }) => {
  await openGearbox(page);
  await page.keyboard.press('m');
  await clickAt(page, MOUNT_TOP);
  await clickAt(page, GEAR_TOP);
  await expect(names(page)).toHaveText(['base.end', 'blank.end']);
  await page.keyboard.press('v');
  await expect(names(page)).toHaveCount(0);
});

test('a waiting change shows how much a size changes where it acts, until it is decided', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await change(page, 'base_t', '7 mm');
  await expect(sizes(page)).toHaveText(['+3.00 mm']);
  await expect(sizes(page)).toBeVisible();
  // Its line starts at the top of the ghost, 3 mm above the saved one.
  const dot = page.locator('.labels g.size circle');
  const at = async () => [Number(await dot.getAttribute('cx')), Number(await dot.getAttribute('cy'))];
  const [x, y] = await onCanvas(page, [30, 0, 7]);
  const [cx, cy] = await at();
  expect(Math.hypot(cx! - x!, cy! - y!)).toBeLessThan(1);

  await assistant(page).getByRole('button', { name: 'Reject' }).first().click();
  await expect(sizes(page)).toHaveCount(0);
  await change(page, 'base_t', '2.5 mm');
  await expect(sizes(page)).toHaveText(['−1.50 mm']);
  expect(errors).toEqual([]);
});

test('a warning and a failure show a sign at their face, whose click opens the row', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await expect(signs(page)).toHaveCount(0);
  await find(page, true);
  await expect(signs(page)).toHaveCount(2);
  const [fail, warn] = [page.locator('.label.sign.fail'), page.locator('.label.sign.warn')];
  await expect(warn).toHaveAccessibleName('Motor mount: Warning: Overhang 62°. Click for its row in the Checks tab.');
  await expect(fail).toHaveAccessibleName(/^Motor mount: Fail: /);

  // Another tab is open, and the panel is folded away: the click brings the row.
  await page.getByRole('tab', { name: 'History' }).click();
  await page.getByRole('button', { name: 'Minimize checks and history' }).click();
  await warn.click();
  await expect(row(page, 'motor_mount', 'overhang')).toBeFocused();
  await expect(row(page, 'motor_mount', 'overhang')).toBeInViewport();
  await fail.click();
  await expect(row(page, 'motor_mount', 'island')).toBeFocused();
  // The click was the sign's: it picked nothing behind it.
  await expect(page.getByRole('region', { name: 'Selection' })).toHaveCount(0);

  // The palette reaches it without the pointer.
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill("Show Motor mount's row in the Checks tab: Overhangs");
  await page.keyboard.press('Enter');
  await expect(row(page, 'motor_mount', 'overhang')).toBeFocused();

  // An accepted warning is no longer open (F-900).
  await row(page, 'motor_mount', 'overhang').getByRole('button', { name: 'Accept…' }).click();
  await row(page, 'motor_mount', 'overhang').getByRole('button', { name: 'Accept', exact: true }).click();
  await expect(warn).toHaveCount(0);
  await expect(fail).toBeVisible();
  expect(errors).toEqual([]);
});

/** ACW-281: an overhang on seventeen faces was seventeen signs. */
test('a finding has one sign, however many faces it names, and it stands where the user looks', async ({ page }) => {
  await openGearbox(page);
  const sides = ['front', 'right', 'back', 'left'].map((side) => `base.side[${side}]`);
  const check = (ledge: string[]) =>
    page.evaluate(
      ([wall, over]) => {
        window.__acwMockCore?.checkAs('motor_mount', [
          { check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84, faces: wall },
          { check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces: over },
        ]);
      },
      [sides, ledge] as const,
    );
  await check(['base.end']);
  await expect(signs(page)).toHaveCount(2);
  const wall = page.locator('.label.sign:not([title*="Overhang"])');
  // Isometric, from the front, the back and the left: one of its faces is in
  // sight each time, and so is its sign. On the right stands the gear.
  for (const key of ['0', '1', '4', '6']) {
    await page.keyboard.press(key);
    await expect(wall).toBeVisible();
  }
  // Two findings of the same place are one sign that names both.
  await check([sides[0]!]);
  await expect(signs(page)).toHaveCount(1);
  await expect(signs(page)).toHaveAttribute('title', /0\.60 mm.*Overhang 62°/);
});

test('a label hides behind its part, and a hidden part has none', async ({ page }) => {
  await openGearbox(page);
  await find(page);
  await clickAt(page, MOUNT_TOP);
  await expect(signs(page)).toBeVisible();
  await expect(names(page)).toBeVisible();
  // From behind, the front is out of sight; from below, the top is.
  await page.keyboard.press('4');
  await expect(signs(page)).toBeHidden();
  await page.keyboard.press('5');
  await expect(names(page)).toBeHidden();
  await page.keyboard.press('0');
  await expect(names(page)).toBeVisible();

  await panel(page).getByRole('button', { name: 'Hide Motor mount' }).click();
  await expect(page.locator('[data-label]')).toHaveCount(0);
  // A finding's row brings the part back, and its sign with it.
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_clear'));
  await panel(page).getByRole('button', { name: 'Show Motor mount' }).click();
  await expect(signs(page)).toBeVisible();
});

test('a part in front hides the label of one behind it, unless it is hidden or the view is transparent', async ({ page }) => {
  await openGearbox(page);
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [{ check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces: ['base.side[right]'] }]),
  );
  // From the right the gear, twice as high, stands before the mount's side.
  await expect(signs(page)).toHaveCount(1);
  await page.keyboard.press('3');
  await expect(signs(page)).toBeHidden();
  await page.keyboard.press('t');
  await expect(signs(page)).toBeVisible();
  await page.keyboard.press('t');
  await expect(signs(page)).toBeHidden();
  await panel(page).getByRole('button', { name: 'Hide Spur gear' }).click();
  await expect(signs(page)).toBeVisible();
});

test('a bore keeps its sign when the user looks along it', async ({ page }) => {
  await open(page);
  // A plate the real worker made, 60 x 40 x 6 mm with a bore of 10 mm: the mocked core has only boxes.
  const plate = readFileSync(new URL('../src/lib/viewport/fixtures/plate-with-hole.bin', import.meta.url)).toString('base64');
  await page.evaluate((bytes) => {
    window.__acwMockCore!.mesh = () => Promise.resolve(Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0)).buffer);
    return window.__acwMockCore!.pickFolder('/projects/gearbox');
  }, plate);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await panel(page).getByRole('button', { name: 'Show only Motor mount' }).click();
  await page.evaluate(async () => {
    const core = window.__acwMockCore;
    const bore = { part: 'motor_mount', id: 'bore', face: 'base.end', kind: 'clearance', size: 'M3', at: [{ id: 'shaft', at_mm: [0, 0] }] };
    await core?.invoke('edit_call', { tool: 'add_hole', input: bore, label: 'Bore', based_on: 0 });
    core?.checkAs('motor_mount', [{ check: 'horizontal_hole', status: 'warn', value_mm: 10, limit_mm: 6.35, faces: ['bore[shaft].wall'] }]);
  });
  await expect(signs(page)).toBeVisible();
  for (const along of ['2', '5']) {
    await page.keyboard.press(along);
    await expect(signs(page)).toBeVisible();
  }
  // From the side, the plate itself hides it.
  await page.keyboard.press('1');
  await expect(signs(page)).toBeHidden();
});

test('a cut through the model takes the labels of what it hides', async ({ page }) => {
  await openGearbox(page);
  await find(page, true);
  await expect(page.locator('.label.sign.fail')).toBeVisible();
  await page.keyboard.press('s');
  await page.getByRole('radio', { name: 'Z' }).check();
  await page.getByRole('slider', { name: 'Cut at' }).fill('2');
  await expect(page.locator('.label.sign.fail')).toBeHidden();
  // Half of the front is left, and its sign with it.
  await expect(page.locator('.label.sign.warn')).toBeVisible();
});

/** A whole car with two findings a part, each on two faces. */
test('sixty findings keep apart and cost a frame little time (NF-01)', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/full-car'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', /^\d\d$/);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { meshes } = (await core.invoke('project_snapshot')).slices;
    for (const { part, bodies } of meshes) {
      const names = bodies.flatMap(({ faces }) => faces.flat());
      core.checkAs(part, [
        { check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84, faces: names.slice(0, 2) },
        { check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces: names.slice(2, 4) },
      ]);
    }
  });
  await expect(signs(page)).toHaveCount(60);
  await page.keyboard.press('2');
  const shown = () => page.locator('.label.sign').evaluateAll((all) => all.filter((el) => getComputedStyle(el).visibility === 'visible').map((el) => el.getBoundingClientRect().toJSON() as DOMRect));
  await expect.poll(async () => (await shown()).length).toBeGreaterThan(20);
  const boxes = await shown();
  boxes.forEach((a, i) => {
    for (const b of boxes.slice(i + 1)) {
      expect(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top).toBe(true);
    }
  });

  // How long the labels take of each frame while the view turns.
  await page.evaluate(() => {
    const scene = window.__acwScene!;
    const follow = scene.drew.bind(scene);
    const spent: number[] = [];
    scene.drew = () => {
      const from = performance.now();
      follow();
      spent.push(performance.now() - from);
    };
    (window as unknown as { __spent: number[] }).__spent = spent;
  });
  await orbit(page, 160, -60);
  const spent = await page.evaluate(() => (window as unknown as { __spent: number[] }).__spent.sort((a, b) => a - b));
  expect(spent.length).toBeGreaterThan(3);
  // Half of what a frame has at 60 frames a second.
  expect(spent[Math.floor(spent.length / 2)]).toBeLessThan(8);
  expect(errors).toEqual([]);
});

test('one switch hides the labels, by its key and in the view menu', async ({ page }) => {
  await openGearbox(page);
  await find(page);
  await expect(signs(page)).toBeVisible();
  await page.keyboard.press('l');
  await expect(page.locator('[data-label]')).toHaveCount(0);
  await page.getByRole('button', { name: /^View: / }).click();
  const item = page.getByRole('menuitemcheckbox', { name: 'Labels on the model' });
  await expect(item).toHaveAttribute('aria-checked', 'false');
  await item.click();
  await expect(signs(page)).toBeVisible();
});
