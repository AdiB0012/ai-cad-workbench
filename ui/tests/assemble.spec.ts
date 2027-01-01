import { expect, test, type Page } from '@playwright/test';
import { expectReason, open } from './app';

// Assemble mode (F-111, F-117, F-119, AC-19): the parts in their places on
// the project's skeleton, the forms that change both, and the parts a
// change moves, listed before it is applied. The mocked project `racer` has
// one wheel at four corners, a chassis plate and a nose, and a rear wing
// that stands nowhere yet. A wheel is a box of 90 x 40 x 90 mm on its axle.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const skeleton = (page: Page) => project(page).getByRole('region', { name: 'Skeleton' });
const places = (page: Page) => project(page).getByRole('region', { name: 'Parts' });
const row = (page: Page, name: string) => project(page).locator(`:is([data-layout-parameter], [data-element], [data-place], [data-unplaced])`).getByRole('button', { name: new RegExp(`^${name} `) });
const form = (page: Page, title: string) => project(page).locator('.layout').getByRole('group', { name: title, exact: true });
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Assemble tools' });
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });

async function openRacer(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('racer');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  return opened;
}

async function assemble(page: Page) {
  const opened = await openRacer(page);
  await page.keyboard.press('Control+2');
  // Six places, and the wing as it was modeled.
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  return opened;
}

const extent = (page: Page, axis: 'x' | 'y' | 'z') => page.evaluate((a) => window.__acwScene?.extent(a), axis);
const slices = (page: Page) => page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices);
const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: unknown; label: string }) ?? []);

/** Clicks the canvas where the project's point `at`, in mm, shows. */
async function clickAt(page: Page, at: [number, number, number], options: { button?: 'right' } = {}) {
  const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint(p), at);
  await canvas(page).click({ position: { x: x!, y: y! }, ...options });
}

/** The outside of the front right wheel, which looks along -Y. */
const WHEEL_FR: [number, number, number] = [215, -140, 45];

test('Assemble mode shows each part at its places, and Design mode by itself', async ({ page }) => {
  const { errors, outside } = await openRacer(page);
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '0');
  await expect(skeleton(page)).toHaveCount(0);
  await expect(bar(page)).toHaveCount(0);
  expect(await extent(page, 'x')).toEqual([-180, 180]);

  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Assemble' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '5');
  // The wheels stand at both axles, 200 mm apart, and touch the ground.
  await expect.poll(() => extent(page, 'x')).toEqual([-260, 340]);
  const [left, right] = (await extent(page, 'y'))!;
  expect([Math.round(left), Math.round(right)]).toEqual([-140, 140]);

  await expect(skeleton(page).getByRole('listitem')).toHaveText([
    /axle_h\s*45.00 mm/,
    /ride_height\s*20.00 mm/,
    /track_width\s*200.00 mm/,
    /wheelbase\s*430.00 mm/,
    /centre_plane\s*plane XZ/,
    /floor\s*plane XY/,
    /front_axle\s*axis Y/,
    /nose_mount\s*point/,
    /rear_axle\s*axis Y/,
  ]);
  await expect(places(page).getByRole('listitem')).toHaveText([
    /Chassis\s*on floor/,
    /Nose\s*on nose_mount/,
    /wheel_fl\s*Wheel on front_axle/,
    /wheel_fr\s*Wheel on front_axle/,
    /wheel_rl\s*Wheel on rear_axle/,
    /wheel_rr\s*Wheel on rear_axle/,
    /Rear wing\s*not placed/,
  ]);

  await page.keyboard.press('Control+1');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '0');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the guides go and come back with one click, and what the user works on stays (F-117)', async ({ page }) => {
  const { errors } = await assemble(page);
  const guides = bar(page).getByRole('button', { name: 'Guides' });
  const legend = page.getByRole('list', { name: 'What the colours mean' });
  await expect(guides).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '5');
  await guides.click();
  await expect(guides).toHaveAttribute('aria-pressed', 'false');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '0');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await expect(legend).not.toContainText('Skeleton');

  // The element whose form is open shows by itself, and another mode changes nothing of the switch.
  await row(page, 'front_axle').click();
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '1');
  await page.keyboard.press('Escape');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '0');
  // So does the one a new place is to stand on, as the form has it.
  await bar(page).getByRole('button', { name: 'Place' }).click();
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '1');
  await page.keyboard.press('Escape');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '0');
  await page.keyboard.press('Control+1');
  await page.keyboard.press('Control+2');
  await expect(guides).toHaveAttribute('aria-pressed', 'false');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '0');

  // The key brings them back. While the parts are apart there are none to switch.
  await canvas(page).focus();
  await page.keyboard.press('g');
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '5');
  await bar(page).getByRole('button', { name: 'Explode' }).click();
  await expect(guides).toBeDisabled();
  await expectReason(guides, 'Put the parts together first. The guides show where they stand.');
  // Nothing of it reached the project.
  expect(await sent(page)).toEqual([]);
  expect(errors).toEqual([]);
});

test('a longer wheelbase lists the wheels first, then moves them in one undo step', async ({ page }) => {
  await assemble(page);
  const versions = (await slices(page)).meshes;
  await row(page, 'wheelbase').click();
  const card = form(page, 'wheelbase');
  await expect(card.getByLabel('Value', { exact: true })).toBeFocused();
  const apply = card.getByRole('button', { name: 'Apply' });
  await expect(apply).toBeDisabled();
  const at = await apply.boundingBox();
  await card.getByLabel('Value', { exact: true }).fill('500 mm');
  await expect(card.getByRole('status')).toHaveText('Moves Wheel (wheel_fl, wheel_fr, wheel_rl, wheel_rr)');
  // The answer comes while the pointer is on its way to the button, which stays where it is.
  expect(await apply.boundingBox()).toEqual(at);
  // Nothing moved yet, and nothing is in the history.
  expect(await sent(page)).toEqual([]);
  expect(await extent(page, 'x')).toEqual([-260, 340]);

  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  await expect.poll(() => extent(page, 'x')).toEqual([-295, 340]);
  await expect(row(page, 'wheelbase')).toContainText('500.00 mm');
  // AD-14: the parts are the same, only their places moved.
  expect((await slices(page)).meshes).toEqual(versions);
  expect((await slices(page)).history.undo).toEqual(['Set wheelbase = 500 mm']);

  await undo(page).click();
  await expect.poll(() => extent(page, 'x')).toEqual([-260, 340]);
});

test('an element comes, changes and goes, and one that parts stand on stays', async ({ page }) => {
  await assemble(page);
  await bar(page).getByRole('button', { name: 'Skeleton' }).click();
  const fresh = form(page, 'New in the skeleton');
  await expect(fresh.getByLabel('Name')).toBeFocused();
  await fresh.getByLabel('Name').fill('wing_mount');
  await fresh.getByLabel('Kind').selectOption({ label: 'Point' });
  await fresh.getByLabel('At X').fill('-wheelbase / 2');
  await fresh.getByLabel('At Z').fill('100');
  await expect(fresh.getByRole('status')).toHaveText('Moves no part');
  await fresh.getByLabel('Why').fill('Where the rear wing goes');
  await fresh.getByRole('button', { name: 'Apply' }).click();
  await expect(fresh).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '6');
  expect((await sent(page)).at(-1)).toMatchObject({
    tool: 'set_skeleton',
    input: { name: 'wing_mount', point_mm: [{ expr: '-wheelbase / 2' }, 0, 100], intent: 'Where the rear wing goes' },
    label: 'Add wing_mount to the skeleton',
  });

  // A change lists what stands on it.
  await row(page, 'nose_mount').click();
  const nose = form(page, 'nose_mount');
  await nose.getByLabel('At X').fill('200');
  await expect(nose.getByRole('status')).toHaveText('Moves Nose');
  // A value that does not evaluate says so and cannot be applied unseen.
  await nose.getByLabel('At X').fill('wheel_base / 2');
  await expect(nose.getByRole('status')).toHaveText('Refused: At X. There is no parameter wheel_base.');

  // The nose stands on it: the core refuses to take it away, and the form stays.
  await nose.getByRole('button', { name: 'Remove' }).click();
  await expect(nose.getByRole('status')).toContainText('Refused: Nose stands on "nose_mount"');
  await page.keyboard.press('Escape');

  await row(page, 'wing_mount').click();
  await form(page, 'wing_mount').getByRole('button', { name: 'Remove' }).click();
  await expect(row(page, 'wing_mount')).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '5');
  await undo(page).click();
  await expect(row(page, 'wing_mount')).toContainText('point');
});

test('a part gets a place by a face picked in the view, and leaves it again', async ({ page }) => {
  const { errors } = await assemble(page);
  await row(page, 'Rear wing').click();
  const fresh = form(page, 'New place');
  await expect(fresh.getByLabel('Part', { exact: true })).toHaveValue('rear_wing');
  await expect(fresh.getByLabel('Place name')).toHaveValue('rear_wing');
  await fresh.getByLabel('Held by').selectOption({ label: 'a face' });
  await expect(fresh.getByRole('button', { name: 'Apply' })).toBeDisabled();
  // The wing's long side beside the plate, where nothing covers it.
  await clickAt(page, [0, 90, 20]);
  await expect(fresh.locator('[data-face]')).toHaveText('body.end');
  await fresh.getByLabel('Stands on').selectOption('floor');
  await fresh.getByLabel('Offset X').fill('-wheelbase / 2');
  await fresh.getByLabel('Offset Z').fill('80');
  await fresh.getByRole('button', { name: 'Apply' }).click();
  await expect(row(page, 'Rear wing')).toContainText('on floor');
  expect((await sent(page)).at(-1)).toMatchObject({
    tool: 'place_part',
    input: {
      part: 'rear_wing',
      anchor: { face: 'body.end' },
      on: { skeleton: 'floor' },
      offset_mm: [{ expr: '-wheelbase / 2' }, 0, 80],
    },
    label: 'Place Rear wing',
  });
  // Its top stands on the floor's height plus 80 mm, upside down.
  await expect.poll(async () => Math.round((await extent(page, 'z'))![1])).toBe(120);

  await row(page, 'Rear wing').click();
  await form(page, 'Rear wing').getByRole('button', { name: 'Take out' }).click();
  await expect(row(page, 'Rear wing')).toContainText('not placed');
  await undo(page).click();
  await expect(row(page, 'Rear wing')).toContainText('on floor');
  expect(errors).toEqual([]);
});

test('a click picks the part at one place and marks the face at all of them', async ({ page }) => {
  await assemble(page);
  await clickAt(page, WHEEL_FR);
  await expect(page.getByRole('region', { name: 'Selection' })).toContainText('Wheel: body.end');
  await expect(canvas(page)).toHaveAttribute('data-marked', '4');

  // The menu starts another place of the part, held by that face.
  await clickAt(page, WHEEL_FR, { button: 'right' });
  await page.getByRole('menuitem', { name: 'Place by this face…' }).click();
  const fresh = form(page, 'New place');
  await expect(fresh.getByLabel('Place name')).toHaveValue('wheel');
  await expect(fresh.locator('[data-face]')).toHaveText('body.end');
  await page.keyboard.press('Escape');
  await expect(fresh).toHaveCount(0);

  // The row of a place shows which of the four it is.
  await page.getByRole('region', { name: 'Selection' }).getByRole('button', { name: 'Clear the selection' }).click();
  await expect(canvas(page)).toHaveAttribute('data-marked', '0');
  await row(page, 'wheel_rl').click();
  await expect(canvas(page)).toHaveAttribute('data-marked', '6');
  // It shows the place as written, and a hidden part hides at every place.
  await expect(form(page, 'wheel_rl').getByLabel('Offset Y')).toHaveValue('track_width / 2');
  await assistant(page).getByRole('button', { name: 'Hide wheel' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '3');
});

test('parts are measured where they stand, also one part at two places (F-109)', async ({ page }) => {
  const { errors } = await assemble(page);
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  const measured = page.getByRole('region', { name: 'Measurements' });
  const values = measured.getByRole('status').getByRole('listitem');
  await clickAt(page, WHEEL_FR);
  await expect(values).toHaveText(['Area: 8100.00 mm²']);
  await expect(measured).toContainText('wheel_fr: body.end');
  // The other right wheel: its outside is in line with this one's, and 340 mm lie between them.
  await clickAt(page, [-215, -140, 45]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '2');
  await expect(values).toHaveText(['Shortest distance: 340.00 mm', 'Angle: 0.00°', 'Gap between the parts: 340.00 mm']);

  // An edit that moves only the wheels measures again.
  await row(page, 'wheelbase').click();
  await form(page, 'wheelbase').getByLabel('Value', { exact: true }).fill('500 mm');
  await page.keyboard.press('Enter');
  await expect(values.last()).toHaveText('Gap between the parts: 410.00 mm');
  await undo(page).click();
  await expect(values.last()).toHaveText('Gap between the parts: 340.00 mm');

  // The nose starts where the chassis ends, 180 mm before the middle.
  await clickAt(page, [0, 0, 26]);
  await clickAt(page, [280, 0, 60]);
  await expect(values.last()).toHaveText('Gap between the parts: 0.00 mm, they touch or overlap');
  // The wing stands nowhere yet: the panel says how it was measured.
  await clickAt(page, [0, 0, 26]);
  await clickAt(page, [0, 90, 20]);
  await expect(values.first()).toHaveText('Rear wing has no place yet, so it is measured as modeled.');
  expect(errors).toEqual([]);
});

test('a build that places parts shows them at their new places before Accept', async ({ page }) => {
  await openRacer(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    const plan = { steps: ['Move the axles apart', 'Put the rear wing on'], assertions: [{ id: 'one', kind: 'bodies', part: 'rear_wing', min: 1, max: 1 }] };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
    core?.scriptReply({
      pieces: ['Building.'],
      calls: [
        { id: 'a', tool: 'set_parameter', input: { name: 'wheelbase', value: '500 mm' }, ...call },
        { id: 'b', tool: 'place_part', input: { part: 'rear_wing', on: { skeleton: 'rear_axle' }, offset_mm: [0, 0, 80] }, ...call },
      ],
    });
    core?.scriptReply({ pieces: ['Built.'] });
  });
  await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('A longer car with its wing');
  await page.keyboard.press('Enter');
  await assistant(page).getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();

  // No part changed, so only Assemble mode can show it: the window goes there.
  await expect(page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Assemble' })).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '5');
  const list = assistant(page).getByRole('region', { name: 'Preview' });
  await expect(list.locator('.row')).toHaveText([
    /wheelbase\s*430.00 mm\s*→\s*to\s*500.00 mm/,
    /Skeleton: front_axle\s*215.00, 0.00, 45.00 mm\s*→\s*to\s*250.00, 0.00, 45.00 mm/,
    /Skeleton: rear_axle\s*-215.00, 0.00, 45.00 mm\s*→\s*to\s*-250.00, 0.00, 45.00 mm/,
    /Place: Rear wing\s*-250.00, 0.00, 125.00 mm\s*new/,
    /Place: wheel_fl\s*215.00, 100.00, 45.00 mm\s*→\s*to\s*250.00, 100.00, 45.00 mm/,
    /Place: wheel_fr/,
    /Place: wheel_rl/,
    /Place: wheel_rr/,
  ]);
  await assistant(page).getByRole('group', { name: "The assistant's change" }).getByRole('button', { name: 'Accept' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(row(page, 'Rear wing')).toContainText('on rear_axle');
  await undo(page).click();
  await expect(row(page, 'Rear wing')).toContainText('not placed');
  await expect(row(page, 'wheelbase')).toContainText('430.00 mm');
});

test('the palette reaches every form of Assemble mode, and one form gives way to the next', async ({ page }) => {
  const { errors } = await openRacer(page);
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Change front_axle in the skeleton');
  await page.keyboard.press('Enter');
  await expect(form(page, 'front_axle')).toBeVisible();
  await expect(form(page, 'front_axle').getByLabel('Through X')).toHaveValue('wheelbase / 2');
  // A row above the open form, and one below it: only the last one's form is open.
  await row(page, 'wheelbase').click();
  await expect(form(page, 'wheelbase')).toBeVisible();
  await row(page, 'wheel_rr').click();
  await expect(form(page, 'wheel_rr')).toBeVisible();
  await expect(project(page).locator('.layout').getByRole('button', { name: 'Apply' })).toHaveCount(1);
  await row(page, 'front_axle').click();
  await expect(form(page, 'front_axle')).toBeVisible();
  // An undo that takes away what a form is about, and another mode, close it.
  await page.keyboard.press('Control+1');
  await page.keyboard.press('Control+2');
  await expect(form(page, 'front_axle')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('an open form follows an undo, so Apply never writes the old value back', async ({ page }) => {
  await assemble(page);
  // The wheelbase: a new value, then its form again, then an undo.
  await row(page, 'wheelbase').click();
  const wheelbase = form(page, 'wheelbase');
  await wheelbase.getByLabel('Value', { exact: true }).fill('500 mm');
  await wheelbase.getByRole('button', { name: 'Apply' }).click();
  await expect(row(page, 'wheelbase')).toContainText('500.00 mm');
  await row(page, 'wheelbase').click();
  await expect(wheelbase.getByLabel('Value', { exact: true })).toHaveValue('500 mm');
  await undo(page).click();
  await expect(wheelbase.getByLabel('Value', { exact: true })).toHaveValue('430 mm');
  await expect(wheelbase.getByRole('button', { name: 'Apply' })).toBeDisabled();
  await expect(wheelbase).not.toContainText('Moves');

  // A place: the undone offset does not come back with the next change.
  await row(page, 'Nose').click();
  const nose = form(page, 'Nose');
  const [x, z] = [nose.getByLabel('Offset X'), nose.getByLabel('Offset Z')];
  const was = await x.inputValue();
  await x.fill('77');
  await nose.getByRole('button', { name: 'Apply' }).click();
  await expect(nose).toHaveCount(0);
  await row(page, 'Nose').click();
  await expect(x).toHaveValue('77');
  await undo(page).click();
  await expect(x).toHaveValue(was);
  await z.fill('5');
  await nose.getByRole('button', { name: 'Apply' }).click();
  await expect(nose).toHaveCount(0);
  await row(page, 'Nose').click();
  await expect(x).toHaveValue(was);
  await expect(z).toHaveValue('5');
});

test('a new element or place takes no name that is taken', async ({ page }) => {
  await assemble(page);
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Skeleton' }).click();
  const element = form(page, 'New in the skeleton');
  await element.getByLabel('Name').fill('front_axle');
  await element.getByLabel('Kind').selectOption('point');
  await expect(element).toContainText('There is already a front_axle.');
  await expect(element.getByRole('button', { name: 'Apply' })).toBeDisabled();
  await element.getByLabel('Name').press('Enter');
  await expect(row(page, 'front_axle')).toContainText('axis Y');
  await element.getByLabel('Name').fill('front_point');
  await expect(element).not.toContainText('There is already');
  await element.getByRole('button', { name: 'Apply' }).click();
  await expect(row(page, 'front_point')).toContainText('point');

  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Place' }).click();
  const place = form(page, 'New place');
  await place.getByLabel('Place name').fill('wheel_fl');
  await expect(place).toContainText('There is already a wheel_fl.');
  await expect(place.getByRole('button', { name: 'Apply' })).toBeDisabled();
});

test('a refusal goes once the value is back', async ({ page }) => {
  await assemble(page);
  await row(page, 'nose_mount').click();
  const point = form(page, 'nose_mount');
  const x = point.getByLabel('At X');
  const was = await x.inputValue();
  await x.fill('nope');
  await expect(point).toContainText('Refused');
  await x.fill(was);
  await expect(point).not.toContainText('Refused');
  await expect(point.getByRole('button', { name: 'Apply' })).toBeDisabled();
});

test('the whole assembly goes out as one glTF file, and what stands nowhere is named (F-703)', async ({ page }) => {
  const { errors } = await assemble(page);
  await project(page).getByRole('button', { name: 'Export everything as glTF' }).click();
  const answer = project(page).locator('.share');
  await expect(answer).toContainText(/Saved exports\/assembly-[0-9a-f]{8}\.glb/);
  await expect(answer).toContainText('Not in the file, because they stand nowhere yet: Rear wing.');
  const calls = (command: string) => page.evaluate((c) => window.__acwMockCore!.calls.filter((call) => call.command === c).map((call) => call.args), command);
  expect(await calls('export_call')).toEqual([{ tool: 'export', input: { format: 'glb' }, label: 'Export the whole assembly as glTF' }]);
  await answer.getByRole('button', { name: 'Show in folder' }).click();
  await expect.poll(() => calls('export_show')).toEqual([{ file: expect.stringMatching(/^exports\/assembly-[0-9a-f]{8}\.glb$/) }]);

  // The project's menu has it too. The panel is long, so the answer comes into view.
  await skeleton(page).getByRole('heading').first().scrollIntoViewIfNeeded();
  await expect(answer).not.toBeInViewport();
  await page.getByTestId('project-menu').click();
  await page.getByRole('menuitem', { name: 'Export the whole assembly as glTF' }).click();
  await expect.poll(async () => (await calls('export_call')).length).toBe(2);
  await expect(answer.getByText(/^Saved exports/)).toBeInViewport({ ratio: 1 });
  expect(errors).toEqual([]);
});
