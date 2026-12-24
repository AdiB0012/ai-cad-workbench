import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Measuring in the viewport (F-109, ACW-109): edges, holes and what lies
// between two parts, with values that can be copied. The mocked core answers
// `measure@1` as the kernel would on its boxes; `viewport.spec.ts` has the
// faces, and `assemble.spec.ts` parts at their places.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const measured = (page: Page) => page.getByRole('region', { name: 'Measurements' });
const values = (page: Page) => measured(page).getByRole('status').getByRole('listitem');
const clear = (page: Page) => measured(page).getByRole('button', { name: 'Clear' }).click();

/** Clicks the canvas where the model's point `at`, in mm, shows. */
async function clickAt(page: Page, at: [number, number, number]) {
  const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint(p), at);
  await canvas(page).click({ position: { x: x!, y: y! } });
}

/**
 * The guide's motor mount as far as the mocked core has it: a plate 60 mm
 * long, at x 0 to 60, with the motor's four M3 holes, 16 and 19 mm apart.
 * The gear beside it is 40 x 40 x 8 mm, at x 70 to 110.
 */
async function openMount(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await page.evaluate(() => {
    const at = [['left', -8, 0], ['right', 8, 0], ['front', 0, -9.5], ['back', 0, 9.5]].map(([id, x, y]) => ({ id, at_mm: [x, y] }));
    const input = { part: 'motor_mount', id: 'motor_screws', face: 'base.end', kind: 'clearance', size: 'M3', depth_mm: 'through', at };
    return window.__acwMockCore?.invoke('edit_call', { tool: 'add_hole', input, label: 'Holes', based_on: 0 });
  });
  // Twelve triangles for each box, and for the mark of each hole.
  await expect(canvas(page)).toHaveAttribute('data-triangles', '72');
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  return opened;
}

/** The middle of a hole's mark, on the plate's top. */
const HOLES = { left: [22, 0, 4.2], right: [38, 0, 4.2], front: [30, -9.5, 4.2], back: [30, 9.5, 4.2] } as const;

/** Looks at the plate from above and near, so that a hole's mark is more than its edges. */
async function lookAtHoles(page: Page) {
  await panel(page).getByRole('button', { name: 'Show only motor_mount' }).click();
  await page.keyboard.press('2');
  await page.getByRole('button', { name: 'Fit view' }).click();
}

test('an edge gives its length, and is found again after an edit', async ({ page }) => {
  const { errors } = await openMount(page);
  // The front edge of the top.
  await clickAt(page, [30, -20, 4]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(measured(page)).toContainText('motor_mount: the edge between base.end and base.side[front]');
  await expect(values(page)).toHaveText(['Length: 60.00 mm']);
  // Its name shows on the model too.
  await expect(page.locator('.label.name')).toHaveText('Edge base.end, base.side[front]');

  const expression = panel(page).getByRole('textbox', { name: 'Expression of base_t' });
  await expression.fill('9 mm');
  await expression.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(values(page)).toHaveText(['Length: 60.00 mm']);
  await clear(page);
  // An edge that stands up is as long as the plate is thick now.
  await clickAt(page, [0, -20, 4.5]);
  await expect(values(page)).toHaveText(['Length: 9.00 mm']);
  expect(errors).toEqual([]);
});

test('two holes give their centre distance, along X, Y and Z too', async ({ page }) => {
  const { errors } = await openMount(page);
  await lookAtHoles(page);
  await clickAt(page, [...HOLES.left]);
  await expect(values(page)).toHaveText(['Diameter: 3.40 mm', 'Depth: 4.00 mm', /^Area: /]);
  await clickAt(page, [...HOLES.right]);
  await expect(values(page)).toHaveText([
    'Centre distance: 16.00 mm',
    'Along X: 16.00 mm',
    'Along Y: 0.00 mm',
    'Along Z: 0.00 mm',
    'Shortest distance: 12.60 mm',
  ]);
  await clickAt(page, [...HOLES.front]);
  await clickAt(page, [...HOLES.back]);
  await expect(values(page).first()).toHaveText('Centre distance: 19.00 mm');
  await expect(values(page).nth(2)).toHaveText('Along Y: 19.00 mm');
  // From one hole to a side of the plate.
  await clickAt(page, [...HOLES.left]);
  await page.keyboard.press('0');
  await page.getByRole('button', { name: 'Fit view' }).click();
  await clickAt(page, [30, -20, 2]);
  await expect(values(page).first()).toHaveText('Centre distance: 20.00 mm');
  expect(errors).toEqual([]);
});

test('two parts give the gap between them, as the view shows them', async ({ page }) => {
  const { errors } = await openMount(page);
  await clickAt(page, [52, 0, 4]);
  await clickAt(page, [90, 0, 8]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '2');
  await expect(measured(page)).toContainText('motor_mount: base.end');
  await expect(measured(page)).toContainText('spur_gear: blank.end');
  await expect(values(page)).toHaveText([
    'Between the parts as modeled. Assemble mode measures them where they stand.',
    // The tops are 10 mm apart along X and 4 mm in height.
    'Shortest distance: 10.77 mm',
    'Angle: 0.00°',
    'Gap between the parts: 10.00 mm',
  ]);
  // Two faces of one part, and nothing is left of the other.
  await clickAt(page, [52, 0, 4]);
  await clickAt(page, [52, -20, 2]);
  await expect(values(page)).toHaveText(['Shortest distance: 0.00 mm', 'Angle: 90.00°']);
  expect(errors).toEqual([]);
});

test('each value is copied with its unit, by its button or from the palette', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const pasted = () => page.evaluate(() => navigator.clipboard.readText());
  const { errors } = await openMount(page);
  await clickAt(page, [52, 0, 4]);
  await clickAt(page, [52, -20, 2]);
  await expect(values(page)).toHaveCount(2);
  await measured(page).getByRole('button', { name: 'Copy 90.00 deg' }).click();
  await expect(measured(page).getByRole('button', { name: 'Copied 90.00 deg' })).toBeVisible();
  expect(await pasted()).toBe('90.00 deg');
  // The button offers it again after a moment.
  await expect(measured(page).getByRole('button', { name: 'Copy 90.00 deg' })).toBeVisible();

  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Copy 0.00 mm');
  await page.keyboard.press('Enter');
  await expect.poll(pasted).toBe('0.00 mm');

  // Without the webview's clipboard, a field is copied from instead.
  await page.evaluate(() => {
    const say = (text: string) => ((window as unknown as { __copied: string }).__copied = text);
    navigator.clipboard.writeText = () => Promise.reject(new Error('not allowed'));
    document.addEventListener('copy', () => say((document.activeElement as HTMLTextAreaElement).value));
  });
  await measured(page).getByRole('button', { name: 'Copy 90.00 deg' }).click();
  await expect(measured(page).getByRole('button', { name: 'Copied 90.00 deg' })).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { __copied: string }).__copied)).toBe('90.00 deg');
  expect(errors).toEqual([]);
});

test('the values that are there show while the gap is worked out, and an answer to other picks shows nowhere', async ({ page }) => {
  await openMount(page);
  // The core holds back the gap between the parts.
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    const invoke = core.invoke.bind(core) as (command: string, args?: unknown) => Promise<unknown>;
    const held: (() => void)[] = [];
    (window as unknown as { __release: () => void }).__release = () => held.forEach((go) => go());
    core.invoke = ((command: string, args?: { input?: { what?: string; refs?: unknown } }) => {
      const gap = command === 'read_call' && args?.input?.what === 'distance' && args.input.refs === undefined;
      return gap ? new Promise<void>((go) => held.push(go)).then(() => invoke(command, args)) : invoke(command, args);
    }) as typeof core.invoke;
  });
  await clickAt(page, [52, 0, 4]);
  await clickAt(page, [90, 0, 8]);
  await expect(values(page).last()).toHaveText('Angle: 0.00°');
  // The third pick starts again. Calls to the core go one after another, so its values follow the gap's.
  await clickAt(page, [90, 0, 8]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(values(page)).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { __release: () => void }).__release());
  await expect(values(page)).toHaveText(['Area: 1600.00 mm²']);
});

test('on its plate, a part that lies turned gives no X, Y and Z, and gives them again in Design mode', async ({ page }) => {
  const { errors } = await openMount(page);
  await lookAtHoles(page);
  await clickAt(page, [...HOLES.left]);
  await clickAt(page, [...HOLES.right]);
  await expect(values(page)).toHaveCount(5);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    const input = { part: 'motor_mount', up: '+X' };
    await core.invoke('edit_call', { tool: 'set_orientation', input, label: 'Orient', based_on: slices.project!.revision });
  });
  const mode = (name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
  await mode('Print prep').click();
  await expect(canvas(page)).toHaveAttribute('data-picked', '2');
  await expect(values(page)).toHaveText(['Centre distance: 16.00 mm', 'Shortest distance: 12.60 mm']);
  await mode('Design').click();
  await expect(values(page)).toHaveCount(5);

  // The right-click menu's measurement does the same with the selection.
  const selection = page.getByRole('region', { name: 'Selection' });
  const measureSelection = async () => {
    await page.keyboard.press('Control+K');
    const palette = page.getByRole('dialog', { name: 'Command palette' });
    await palette.getByRole('combobox').fill('Measure');
    await palette.locator('[data-action-id="selection.measure"]').click();
  };
  await page.getByRole('button', { name: 'Select', exact: true }).click();
  await clickAt(page, [...HOLES.left]);
  const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint(p), [...HOLES.right] as [number, number, number]);
  await canvas(page).click({ position: { x: x!, y: y! }, modifiers: ['Shift'] });
  await measureSelection();
  await expect(selection.getByRole('status').getByRole('listitem')).toHaveCount(5);
  await mode('Print prep').click();
  await expect(selection.getByRole('status')).toHaveCount(0);
  await measureSelection();
  await expect(selection.getByRole('status').getByRole('listitem')).toHaveText(['Centre distance: 16.00 mm', 'Shortest distance: 12.60 mm']);
  expect(errors).toEqual([]);
});
