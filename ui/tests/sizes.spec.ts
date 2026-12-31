import { readFileSync } from 'node:fs';
import { expect, test, type Locator, type Page } from '@playwright/test';
import { called, frames, heldReply, open, steps, viewPicture } from './app';

// The sizes of what is picked stand on the model, and a click or a drag
// changes them there (F-107, F-109). The mocked project `gearbox` has two
// boxes side by side: motor_mount, 60 x 40 x 4 mm, whose thickness is the
// parameter `base_t`, and spur_gear, 40 x 40 x 8 mm, 10 mm to its right,
// whose thickness is a plain number. Which sizes a feature has is tested in
// crates/acw-tools/tests/on_model.rs.

type Point = [number, number, number];

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main', { includeHidden: true }).locator('canvas');
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant' });
const labels = (page: Page) => page.getByRole('group', { name: 'Labels on the model' });
const own = (page: Page) => labels(page).locator('button.label.own');
/** The size `name` of `feature` on the model. */
const size = (page: Page, feature: string, name: string) => page.locator(`[data-action="size.edit.${feature}.${name}"]`);
const arrow = (page: Page, id: string) => page.locator(`[data-arrow="own:${id}"]`);
const field = (page: Page) => labels(page).getByRole('form');
const input = (page: Page) => field(page).getByRole('textbox');
const property = (page: Page, name: string) => panel(page).getByRole('region', { name: 'Properties' }).getByRole('textbox', { name });

const MOUNT_TOP: Point = [30, 0, 4];
const GEAR_TOP: Point = [90, 0, 8];

async function openProject(page: Page, name = 'gearbox') {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  return opened;
}

async function clickAt(page: Page, at: Point) {
  const [x, y] = await page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], at);
  await canvas(page).click({ position: { x: x ?? 0, y: y ?? 0 } });
}

async function pickFeature(page: Page, part: string, feature: string) {
  await panel(page).getByRole('button', { name: called(part), exact: true }).click();
  await page.locator(`[data-feature="${part}.${feature}"]`).click();
}

/** The calls of `command` so far, with what each sent. */
const sent = (page: Page, command: string) =>
  page.evaluate((name) => (window.__acwMockCore?.calls ?? []).filter((c) => c.command === name).map((c) => c.args as Record<string, unknown>), command);

const middle = async (of: Locator): Promise<[number, number]> => {
  const box = (await of.boundingBox())!;
  return [box.x + box.width / 2, box.y + box.height / 2];
};

/** Takes hold of an arrow, and goes `by` pixels along the screen in `count` moves. */
async function drag(page: Page, of: Locator, [dx, dy]: [number, number], count = 10) {
  const [x, y] = await middle(of);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: count });
}

/** Has each look at what the model hides take longer than the labels get of a frame, as on a busy computer. */
const slowLooks = (page: Page) =>
  page.evaluate(() => {
    const scene = window.__acwScene as unknown as { sees(spot: unknown): boolean };
    const sees = scene.sees.bind(scene);
    scene.sees = (spot) => {
      const until = performance.now() + 4;
      while (performance.now() < until);
      return sees(spot);
    };
  });

test('a picked face and a picked feature show their sizes, and nothing picked shows none', async ({ page }) => {
  const { errors, outside } = await openProject(page);
  await expect(own(page)).toHaveCount(0);

  await clickAt(page, MOUNT_TOP);
  await expect(own(page)).toHaveText(['base_t = 4.00 mm', '60.00 mm', '40.00 mm']);
  await expect(size(page, 'base', 'distance_mm')).toHaveAccessibleName('Change Distance of Motor mount · Base: base_t = 4.00 mm');
  await expect(size(page, 'base', 'distance_mm')).toBeVisible();
  // The back of the plate is out of sight, so its width waits for another view.
  await expect(size(page, 'outline', 'r.width_mm')).toBeHidden();

  // Another part's face shows that one's.
  await clickAt(page, GEAR_TOP);
  await expect(own(page)).toHaveText(['8.00 mm', 'Ø 40.00 mm']);

  // A feature of the project tree has them too, and Escape takes them away while it stays picked there.
  await pickFeature(page, 'motor_mount', 'bolt_holes');
  await expect(own(page)).toHaveText(['Ø 3.20 mm']);
  await page.keyboard.press('Escape');
  await expect(own(page)).toHaveCount(0);
  await expect(property(page, 'Diameter')).toHaveValue('3.2');

  // Two faces have none: which one would it be?
  await clickAt(page, MOUNT_TOP);
  await expect(own(page)).toHaveCount(3);
  await page.keyboard.down('Shift');
  await clickAt(page, GEAR_TOP);
  await page.keyboard.up('Shift');
  await expect(own(page)).toHaveCount(0);

  // The switch for the labels is theirs too.
  await clickAt(page, MOUNT_TOP);
  await expect(own(page)).toHaveCount(3);
  await page.keyboard.press('l');
  await expect(own(page)).toHaveCount(0);
  await page.keyboard.press('l');
  await expect(own(page)).toHaveCount(3);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Assemble' }).click();
  await expect(own(page)).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a plate goes from 4 to 7 mm on the model: Enter shows it, Enter keeps it, one undo step', async ({ page }) => {
  const { errors } = await openProject(page);
  await clickAt(page, MOUNT_TOP);
  await size(page, 'base', 'distance_mm').click();
  await expect(field(page)).toHaveAccessibleName('Distance of Motor mount · Base');
  await expect(input(page)).toBeFocused();
  await expect(input(page)).toHaveValue('4');
  // It stands alone meanwhile, beside the part it changes.
  await expect(own(page)).toHaveCount(0);
  await expect(field(page)).toContainText('base_t =');

  await page.keyboard.type('7');
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(field(page)).toContainText('Enter again applies it.');
  await expect(field(page).getByRole('button', { name: 'Apply' })).toBeVisible();
  expect(await sent(page, 'edit_call')).toEqual([]);

  await page.keyboard.press('Enter');
  await expect(field(page)).toHaveCount(0);
  await expect(own(page).first()).toHaveText('base_t = 7.00 mm');
  await expect(own(page).first()).toBeFocused();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  expect(await sent(page, 'edit_call')).toMatchObject([{ tool: 'set_parameter', input: { name: 'base_t', value: '7 mm' } }]);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText('Set base_t = 7 mm');

  await page.keyboard.press('Control+z');
  await expect(own(page).first()).toHaveText('base_t = 4.00 mm');
  expect(errors).toEqual([]);
});

test('a size far too large takes the view along, and the right one brings it back to where it was (F-109)', async ({ page }) => {
  await openProject(page);
  const camera = () => page.evaluate(() => [[0, 0, 0], [50, 0, 0], [0, 50, 0], [0, 0, 50]].map((at) => window.__acwScene!.screenPoint(at as [number, number, number])!.map((c) => Math.round(c * 10) / 10)));
  const height = () => page.evaluate(() => window.__acwScene!.extent('z')![1]);
  await clickAt(page, MOUNT_TOP);
  const start = await camera();
  const preview = async (value: string, mm: number) => {
    await input(page).fill(value);
    await page.keyboard.press('Enter');
    await expect.poll(height).toBe(mm);
  };
  await size(page, 'base', 'distance_mm').click();
  // As "5 m" is, half of "5 mm": the mocked core knows mm alone.
  await preview('5000', 5000);
  await expect.poll(camera).not.toEqual(start);
  await preview('5', 8);
  await expect.poll(camera).toEqual(start);
  // Escape leaves the size as it was, and so the view.
  await preview('5000', 5000);
  await expect.poll(camera).not.toEqual(start);
  await page.keyboard.press('Escape');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect.poll(camera).toEqual(start);
  // Enter again keeps what shows, and with it the view that shows all of it.
  await size(page, 'base', 'distance_mm').click();
  await preview('5000', 5000);
  await expect.poll(camera).not.toEqual(start);
  const whole = await camera();
  await page.keyboard.press('Enter');
  await expect(field(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await frames(page);
  expect(await camera()).toEqual(whole);
});

test('a hole that is narrow for its depth shows its size from a corner of the view (F-109)', async ({ page }) => {
  await open(page);
  // A block the real worker made, 60 x 40 x 20 mm with a hole of 3.4 mm: the mocked core has only boxes.
  const block = readFileSync(new URL('../src/lib/viewport/fixtures/block-with-narrow-hole.bin', import.meta.url)).toString('base64');
  await page.evaluate((bytes) => {
    window.__acwMockCore!.mesh = () => Promise.resolve(Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0)).buffer);
    return window.__acwMockCore!.pickFolder('/projects/gearbox');
  }, block);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await panel(page).getByRole('button', { name: 'Show only Motor mount' }).click();
  await page.evaluate(async () => {
    const bore = { part: 'motor_mount', id: 'bore', face: 'base.end', kind: 'heat_insert', size: 'M3', at: [{ id: 'insert', at_mm: [0, 0] }] };
    await window.__acwMockCore!.invoke('edit_call', { tool: 'add_hole', input: bore, label: 'Bore', based_on: 0 });
  });
  await page.keyboard.press('0');
  await page.keyboard.press('f');
  await pickFeature(page, 'motor_mount', 'bore');
  // The sizes the mocked core knows of a hole with walls are those for an insert.
  const diameter = own(page).filter({ hasText: 'Ø' });
  await expect(diameter).toHaveCount(1);
  for (const view of ['0', '2', '0']) {
    await page.keyboard.press(view);
    await expect(diameter).toBeVisible();
  }
  // From the side, the block hides it.
  await page.keyboard.press('1');
  await expect(diameter).toBeHidden();
});

test('a hole goes from 3.2 to 4 mm on the model, through the tool its form takes', async ({ page }) => {
  await openProject(page);
  await pickFeature(page, 'motor_mount', 'bolt_holes');
  await size(page, 'bolt_holes', 'diameter_mm').click();
  await expect(field(page)).not.toContainText('everywhere');
  await input(page).fill('4');
  await field(page).getByRole('button', { name: 'Preview' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await field(page).getByRole('button', { name: 'Apply' }).click();
  await expect(own(page)).toHaveText(['Ø 4.00 mm']);
  await expect(property(page, 'Diameter')).toHaveValue('4');
  await expect(panel(page).getByRole('button', { name: 'Why is Diameter 4 mm?' })).toBeVisible();
  expect(await sent(page, 'edit_call')).toMatchObject([
    { tool: 'set_feature', input: { part: 'motor_mount', id: 'bolt_holes', set: { diameter_mm: 4 } }, label: 'Change Motor mount · Bolt holes: Diameter = 4 mm' },
  ]);
});

test("a parameter's size changes everywhere, or for this feature alone", async ({ page }) => {
  await openProject(page);
  await clickAt(page, MOUNT_TOP);
  await size(page, 'base', 'distance_mm').click();
  const everywhere = field(page).getByRole('radio', { name: 'Change base_t, everywhere it is used' });
  const alone = field(page).getByRole('radio', { name: 'Change this size alone' });
  await expect(everywhere).toBeChecked();
  await expect(field(page)).toContainText('Motor mount · Base, plate_h');

  await alone.check();
  await expect(input(page)).toHaveValue('4');
  await input(page).fill('5');
  await page.keyboard.press('Enter');
  await expect(field(page)).toContainText('Enter again applies it.');
  // Another choice was never previewed, so the next Enter shows it first.
  await everywhere.check();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await alone.check();
  await input(page).fill('5');
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await page.keyboard.press('Enter');

  await expect(own(page).first()).toHaveText('5.00 mm');
  await expect(panel(page).getByRole('textbox', { name: 'Expression of base_t' })).toHaveValue('4 mm');
  expect(await sent(page, 'edit_call')).toMatchObject([{ tool: 'set_feature', input: { part: 'motor_mount', id: 'base', set: { distance_mm: 5 } } }]);
});

test('a second click and a right-click where an edge was picked are for the model, and so is a right-click on a size', async ({ page }) => {
  await openProject(page);
  const edge: Point = [50, -20, 4];
  await clickAt(page, edge);
  await expect(size(page, 'base', 'distance_mm')).toBeVisible();
  // The size that shows now stands beside the pointer, not below it.
  await clickAt(page, edge);
  await expect(field(page)).toHaveCount(0);
  const [x, y] = await page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], edge);
  await canvas(page).click({ button: 'right', position: { x: x ?? 0, y: y ?? 0 } });
  const menu = page.getByRole('menu');
  await expect(menu.getByRole('menuitem', { name: 'Fillet…' })).toBeVisible();
  await page.keyboard.press('Escape');

  // Below the size lies the plate's top, or its side: the menu is that one's.
  await size(page, 'base', 'distance_mm').click({ button: 'right' });
  await expect(menu).toBeVisible();
  await expect(field(page)).toHaveCount(0);
});

test('Escape, the button and a click elsewhere leave the field, and nothing has changed', async ({ page }) => {
  await openProject(page);
  await clickAt(page, GEAR_TOP);
  const thickness = size(page, 'blank', 'distance_mm');
  await thickness.click();
  await input(page).fill('12');
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await page.keyboard.press('Escape');
  await expect(field(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(thickness).toBeFocused();
  // The face is still picked: the key left the field alone.
  await expect(own(page)).toHaveCount(2);

  await thickness.press('Enter');
  await expect(input(page)).toHaveValue('8');
  await field(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(field(page)).toHaveCount(0);
  await expect(thickness).toBeFocused();

  await thickness.click();
  await input(page).fill('12');
  await clickAt(page, MOUNT_TOP);
  await expect(field(page)).toHaveCount(0);
  await expect(own(page).first()).toHaveText('base_t = 4.00 mm');
  expect(await sent(page, 'edit_call')).toEqual([]);
});

test('the focus goes back to the size once it shows, however slow the computer is', async ({ page }) => {
  const { errors } = await openProject(page);
  await slowLooks(page);
  await clickAt(page, MOUNT_TOP);
  const thickness = size(page, 'base', 'distance_mm');
  await thickness.click();
  await page.keyboard.press('Escape');
  await expect(thickness).toBeFocused();

  // The keyboard goes on from there, and Enter leaves the field as well.
  await page.keyboard.press('Enter');
  await expect(input(page)).toBeFocused();
  await page.keyboard.type('7');
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await page.keyboard.press('Enter');
  await expect(thickness).toHaveText('base_t = 7.00 mm');
  await expect(thickness).toBeFocused();

  // The sizes are looked at anew when the model changes, and the one with the focus keeps it.
  await page.keyboard.press('Control+z');
  await expect(thickness).toHaveText('base_t = 4.00 mm');
  await expect(thickness).toBeFocused();

  // So it does when a view hides its face for a while.
  await page.keyboard.press('5');
  await expect(thickness).toBeHidden();
  await page.keyboard.press('0');
  await expect(thickness).toBeFocused();
  expect(errors).toEqual([]);
});

test('a size takes the focus from nothing the user went on to', async ({ page }) => {
  await openProject(page);
  await slowLooks(page);
  await clickAt(page, GEAR_TOP);
  const thickness = size(page, 'blank', 'distance_mm');
  /** Leaves the field with Escape, and does the next thing before the size shows. */
  const leaveAnd = async (next: 'write' | 'press') => {
    await thickness.click();
    await expect(input(page)).toBeFocused();
    await page.evaluate((then) => {
      document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      if (then === 'write') document.querySelector<HTMLElement>('[aria-label="Message to the assistant"]')?.focus();
      else document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    }, next);
    await expect(own(page)).toHaveCount(2);
    await expect(thickness).toBeVisible();
  };
  await leaveAnd('write');
  await expect(assistant(page).getByRole('textbox', { name: 'Message to the assistant' })).toBeFocused();
  await leaveAnd('press');
  await expect(thickness).not.toBeFocused();
});

test('a value the core refuses stays in the field with the reason', async ({ page }) => {
  await openProject(page);
  await clickAt(page, GEAR_TOP);
  await size(page, 'blank', 'distance_mm').click();
  await input(page).fill('0');
  await page.keyboard.press('Enter');
  await expect(field(page).getByRole('status')).toContainText('Refused: Spur gear · Blank · Distance. It must be above zero, not 0 mm.');
  await expect(input(page)).toHaveValue('0');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await input(page).fill('9');
  await expect(field(page).getByRole('status')).toHaveCount(0);
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await page.keyboard.press('Enter');
  await expect(own(page).first()).toHaveText('9.00 mm');
});

test('a size the app works out is locked, and says why it is what it is', async ({ page }) => {
  const { errors } = await openProject(page, 'enclosure');
  await pickFeature(page, 'lid', 'inserts');
  const bore = own(page).first();
  await expect(bore).toHaveAccessibleName('Why is Diameter of Lid · Inserts Ø 4.404 mm?');
  await bore.click();
  const answer = labels(page).getByRole('group', { name: 'Why: Diameter' });
  await expect(answer).toContainText('Heat-insert hole, M3x5.7');
  await expect(answer).toContainText('Default, not calibrated');
  await expect(labels(page).getByRole('textbox')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(answer).toHaveCount(0);
  await expect(bore).toBeFocused();
  expect(errors).toEqual([]);
});

test('an arrow drags a flat face: the number and the ghost follow, and only its end is an undo step', async ({ page }) => {
  const { errors } = await openProject(page);
  await clickAt(page, GEAR_TOP);
  const thickness = size(page, 'blank', 'distance_mm');
  await expect(thickness).toBeVisible();
  const view = () => page.evaluate(() => window.__acwScene?.screenPoint([90, 0, 0]));
  const stood = await view();
  await drag(page, arrow(page, 'spur_gear:blank:distance_mm'), [0, -30]);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  // The other size and the name go meanwhile, and the number goes in steps of half a millimetre.
  await expect(own(page)).toHaveCount(1);
  const reads = Number.parseFloat((await thickness.textContent())!);
  expect(reads).toBeGreaterThan(10);
  expect(reads * 2).toBe(Math.round(reads * 2));
  expect(await sent(page, 'edit_call')).toEqual([]);

  await page.mouse.up();
  await expect(own(page)).toHaveCount(2);
  await expect(thickness).toHaveText(`${reads.toFixed(2)} mm`);
  expect(await sent(page, 'edit_call')).toMatchObject([{ tool: 'set_feature', input: { part: 'spur_gear', id: 'blank', set: { distance_mm: reads } } }]);
  // The camera held still, or the face would have run from the pointer.
  expect(await view()).toEqual(stood);

  await page.keyboard.press('Control+z');
  await expect(thickness).toHaveText('8.00 mm');
  expect(errors).toEqual([]);
});

test('a drag that is left or ends where it began changes nothing, and one on a parameter moves the parameter', async ({ page }) => {
  await openProject(page);
  await clickAt(page, MOUNT_TOP);
  const thickness = size(page, 'base', 'distance_mm');
  const grip = arrow(page, 'motor_mount:base:distance_mm');
  await expect(thickness).toBeVisible();
  await drag(page, grip, [0, -30]);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await page.keyboard.press('Escape');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await page.mouse.up();
  await expect(thickness).toHaveText('base_t = 4.00 mm');

  const [x, y] = await middle(grip);
  await drag(page, grip, [0, -30]);
  await expect(thickness).not.toHaveText('base_t = 4.00 mm');
  await page.mouse.move(x, y, { steps: 6 });
  await expect(thickness).toHaveText('base_t = 4.00 mm');
  await page.mouse.up();
  await expect(own(page)).toHaveCount(3);
  expect(await sent(page, 'edit_call')).toEqual([]);

  // Down past the plate's underside it stops at half a millimetre.
  await drag(page, grip, [0, 200]);
  await expect(thickness).toHaveText('base_t = 0.50 mm');
  await page.mouse.up();
  await expect(own(page)).toHaveCount(3);
  await expect(panel(page).getByRole('textbox', { name: 'Expression of base_t' })).toHaveValue('0.5 mm');
  expect(await sent(page, 'edit_call')).toMatchObject([{ tool: 'set_parameter', input: { name: 'base_t', value: '0.5 mm' } }]);
});

test('a side of a sketch that grows round its middle stays under the pointer', async ({ page }) => {
  await openProject(page);
  await clickAt(page, MOUNT_TOP);
  const length = size(page, 'outline', 'r.length_mm');
  await expect(length).toBeVisible();
  const grip = arrow(page, 'motor_mount:outline:r.length_mm');
  const from = await middle(grip);
  await drag(page, grip, [40, 18]);
  await expect(length).not.toHaveText('60.00 mm');
  await frames(page);
  const to = await middle(grip);
  // The length takes twice the way of its one side.
  expect(Math.hypot(to[0] - from[0] - 40, to[1] - from[1] - 18)).toBeLessThan(8);
  await page.mouse.up();
  await expect(own(page)).toHaveCount(3);
  const [edit] = await sent(page, 'edit_call');
  expect(edit).toMatchObject({ tool: 'set_feature', input: { part: 'motor_mount', id: 'outline' } });
});

test('no size changes while the assistant works or its change waits', async ({ page }) => {
  await openProject(page);
  await clickAt(page, GEAR_TOP);
  const thickness = size(page, 'blank', 'distance_mm');
  await expect(thickness).toBeEnabled();
  const send = async (text: string) => {
    await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill(text);
    await page.keyboard.press('Enter');
  };
  const answer = await heldReply(page, { pieces: ['It is 8 mm thick.'] });
  await send('How thick is it?');
  await expect(thickness).toBeDisabled();
  await expect(thickness).toHaveAttribute('title', 'The assistant is at work. Wait for it, or stop it first.');
  await answer();
  await expect(thickness).toBeEnabled();

  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    const plan = { steps: ['Change it'], assertions: [{ id: 'a', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 0.1, max_mm: 500 }] };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
    core?.scriptReply({ pieces: ['Building.'], calls: [{ id: 'c', tool: 'set_parameter', input: { name: 'base_t', value: '6 mm' }, ...call }] });
    core?.scriptReply({ pieces: ['Built.'] });
  });
  await send('Change it');
  await assistant(page).getByRole('button', { name: 'Approve' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(own(page)).toHaveCount(0);
  await assistant(page).getByRole('list', { name: 'Conversation' }).getByRole('button', { name: 'Reject' }).click();
  await expect(thickness).toBeEnabled();
});

test('the view is the same picture once a size was left', async ({ page }) => {
  await openProject(page);
  await clickAt(page, GEAR_TOP);
  await expect(own(page)).toHaveCount(2);
  const before = await viewPicture(canvas(page));
  await drag(page, arrow(page, 'spur_gear:blank:distance_mm'), [0, -30]);
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await page.mouse.move(5, 5);
  expect((await viewPicture(canvas(page))).equals(before)).toBe(true);
});
