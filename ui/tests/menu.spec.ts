import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The right-click menu (F-120, AC-23, NF-20): its entries for faces, edges,
// features and parts, the short form of a tool, and the question before a
// deletion. The mocked core lists the tools the core itself lists.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const header = (page: Page) => page.getByRole('banner');
const menu = (page: Page) => page.getByRole('menu');
const entries = (page: Page) => menu(page).locator('[role^="menuitem"]');
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
}

/** Clicks the canvas where the model's point `at` shows. */
async function clickAt(page: Page, at: [number, number, number], options: Parameters<ReturnType<typeof canvas>['click']>[0] = {}) {
  const point = await page.evaluate((p) => window.__acwScene?.screenPoint(p), at);
  if (!point) throw new Error('no scene');
  await canvas(page).click({ position: { x: point[0], y: point[1] }, ...options });
}
const menuAt = (page: Page, at: [number, number, number]) => clickAt(page, at, { button: 'right' });

const sent = (page: Page, command: string) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);

// The motor mount is 60 × 40 × 4 mm, at x 0 to 60 and y -20 to 20.
const TOP: [number, number, number] = [30, 0, 4];
// Beside its middle, which the size of a picked top covers (F-107).
const FRONT_EDGE: [number, number, number] = [50, -20, 4];
const RIGHT_EDGE: [number, number, number] = [60, 0, 4];
/** What the menu offers to view the selected part among the others, with their keys (F-109). */
const VIEW_ENTRIES = ['Show only this part I', 'Hide this part H'];

test('a fillet, a chamfer and an insert hole made from the menu are tool calls in the history (AC-23, AC-05)', async ({
  page,
}) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);

  // A right-click selects the edge, and the menu offers what takes edges.
  await menuAt(page, FRONT_EDGE);
  await expect(entries(page)).toHaveText(['Fillet…', 'Chamfer…', 'Revolve…', 'Measure', 'Ask the AI', ...VIEW_ENTRIES]);
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText([
    'Motor mount: the edge between base.end and base.side[front]',
  ]);
  await page.keyboard.press('Escape');
  await expect(menu(page)).toHaveCount(0);

  // Two edges in one fillet: a right-click on a selected edge keeps both.
  await clickAt(page, RIGHT_EDGE, { modifiers: ['Shift'] });
  await expect(canvas(page)).toHaveAttribute('data-marked', '2');
  await menuAt(page, RIGHT_EDGE);
  await expect(menu(page)).toHaveAccessibleName('Actions for 2 selected');
  await expect(entries(page)).toHaveText(['Fillet…', 'Chamfer…', 'Measure', 'Ask the AI', ...VIEW_ENTRIES]);
  await entries(page).filter({ hasText: 'Fillet…' }).click();
  const fillet = page.getByRole('dialog', { name: 'Fillet' });
  await expect(fillet.getByRole('list', { name: 'Selection' }).getByRole('listitem')).toHaveCount(2);
  // The name and the reason are there; the radius is the user's to say.
  await expect(fillet.getByLabel('Name')).toHaveValue('fillet_1');
  await expect(fillet.getByLabel('Why')).toHaveValue('Fillet');
  await expect(fillet.getByLabel('Radius')).toBeFocused();
  await expect(fillet.getByRole('button', { name: 'Add' })).toBeDisabled();
  await page.keyboard.type('1.5');
  await page.keyboard.press('Enter');
  await expect(fillet).toHaveCount(0);
  // The new feature is picked, with what the change measured.
  await expect(feature(page, 'motor_mount.fillet_1')).toHaveAttribute('aria-selected', 'true');
  await expect(panel(page).getByRole('region', { name: 'Properties' })).toContainText('Volume');

  // A click leaves one edge selected.
  await clickAt(page, FRONT_EDGE);
  await menuAt(page, FRONT_EDGE);
  await entries(page).filter({ hasText: 'Chamfer…' }).click();
  const chamfer = page.getByRole('dialog', { name: 'Chamfer' });
  await chamfer.getByLabel('Distance', { exact: true }).fill('base_t / 4');
  await chamfer.getByLabel('Why').fill('Lead-in for the cover');
  await chamfer.getByRole('button', { name: 'Add' }).click();
  await expect(chamfer).toHaveCount(0);

  // A hole by kind asks for its size, never for a diameter (AD-04).
  await menuAt(page, TOP);
  await expect(entries(page)).toHaveText([
    'Add a shape…',
    'Hole…',
    'Pin…',
    'Alignment pin…',
    'Snap fit…',
    'Connect with a joint…',
    'Standard part…',
    'Component…',
    'Text…',
    'Shell…',
    'Mirror…',
    'Name the face…',
    'Lay on the plate…',
    'Place by this face…',
    'Measure',
    'Ask the AI',
    ...VIEW_ENTRIES,
  ]);
  await entries(page).filter({ hasText: 'Hole…' }).click();
  const hole = page.getByRole('dialog', { name: 'Hole' });
  await expect(hole.getByLabel('Diameter')).toBeVisible();
  await expect(hole.getByLabel('Size, such as M3')).toHaveCount(0);
  // The size named beside the field is one of the kind that is picked.
  await hole.getByLabel('Kind').selectOption({ label: 'Bearing seat' });
  await expect(hole.getByLabel('Size, such as 608')).toBeVisible();
  await hole.getByLabel('Kind').selectOption({ label: 'Heat-set insert' });
  await expect(hole.getByLabel('Diameter')).toHaveCount(0);
  await expect(hole.getByLabel('Depth')).toHaveCount(0);
  await hole.getByLabel('Size, such as M3').fill('M3');
  await hole.getByLabel('Position X').fill('10');
  await expect(hole.getByRole('button', { name: 'Add' })).toBeDisabled();
  await hole.getByLabel('Position Y').fill('-5,5');
  await hole.getByRole('button', { name: 'Add' }).click();
  await expect(hole).toHaveCount(0);

  const front = ['base.end', 'base.side[front]'];
  expect(await sent(page, 'edit_call')).toEqual([
    {
      tool: 'add_fillet',
      input: {
        part: 'motor_mount',
        id: 'fillet_1',
        intent: 'Fillet',
        edges: [
          { id: 'e1', edge: front },
          { id: 'e2', edge: ['base.end', 'base.side[right]'] },
        ],
        radius_mm: 1.5,
      },
      label: 'Add Motor mount · Fillet 1',
      based_on: 0,
    },
    {
      tool: 'add_chamfer',
      input: {
        part: 'motor_mount',
        id: 'chamfer_1',
        intent: 'Lead-in for the cover',
        edges: [{ id: 'e1', edge: front }],
        distance_mm: { expr: 'base_t / 4' },
      },
      label: 'Add Motor mount · Chamfer 1',
      based_on: 1,
    },
    {
      tool: 'add_hole',
      input: {
        part: 'motor_mount',
        id: 'hole_1',
        intent: 'Hole',
        on: { face: 'base.end' },
        kind: 'heat_insert',
        size: 'M3',
        at: [{ id: 'p1', at_mm: [10, -5.5] }],
      },
      label: 'Add Motor mount · Hole 1',
      based_on: 2,
    },
  ]);

  // Each is one step of the history, and undo takes the last one back.
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(page.getByRole('tabpanel')).toContainText('Add Motor mount · Fillet 1');
  await header(page).getByRole('button', { name: 'Undo' }).click();
  await expect(feature(page, 'motor_mount.hole_1')).toHaveCount(0);
  await expect(feature(page, 'motor_mount.chamfer_1')).toHaveCount(1);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a refusal shows in the form, which keeps what was typed', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await feature(page, 'motor_mount.corners').click();
  await menuAt(page, FRONT_EDGE);
  await entries(page).filter({ hasText: 'Fillet…' }).click();
  const form = page.getByRole('dialog', { name: 'Fillet' });
  await form.getByLabel('Radius').fill('0');
  await form.getByLabel('Name').fill('corners');
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form.getByRole('status')).toHaveText('Refused: Motor mount · Corners · Name. Motor mount has a feature corners already.');
  // It is the form's, not the properties' of the feature with that name.
  await expect(panel(page).locator('.result, [role="status"]').filter({ hasText: 'already' })).toHaveCount(0);
  await form.getByLabel('Name').fill('nose');
  // The refusal was about the call before.
  await expect(form.getByRole('status')).toHaveCount(0);
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form.getByRole('status')).toHaveText('Refused: Motor mount · Nose · Radius. It must be above zero, not 0 mm.');
  await expect(form.getByLabel('Radius')).toHaveValue('0');
  // A command that does not reach the tool says why too.
  await page.evaluate(() => {
    const mock = window.__acwMockCore;
    if (!mock) throw new Error('no mocked core');
    const original = mock.invoke.bind(mock);
    mock.invoke = ((command: string, args: unknown) =>
      command === 'edit_call'
        ? Promise.reject({ code: 'stale', detail: 'revision 0' })
        : original(command as never, args as never)) as typeof mock.invoke;
  });
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form.getByRole('alert')).toContainText('The model changed in the meantime');
  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(form).toHaveCount(0);
  await expect(feature(page, 'motor_mount.nose')).toHaveCount(0);
});

test('a form waits for its answer: Cancel and Escape take back no call under way', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.slow('edit_call', 900));
  await menuAt(page, FRONT_EDGE);
  await entries(page).filter({ hasText: 'Fillet…' }).click();
  const form = page.getByRole('dialog', { name: 'Fillet' });
  await form.getByLabel('Radius').fill('1');
  await page.keyboard.press('Enter');
  await expect(form.getByRole('button', { name: 'Cancel' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(form.getByRole('status')).toHaveText('Working on it…');
  await expect(form).toHaveCount(0);
  await expect(feature(page, 'motor_mount.fillet_1')).toHaveCount(1);

  // So does the question before a deletion.
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click({ button: 'right' });
  await entries(page).filter({ hasText: 'Delete part…' }).click();
  const question = page.getByRole('dialog', { name: 'Delete part Spur gear?' });
  await question.getByRole('button', { name: 'Delete' }).click();
  await expect(question.getByRole('button', { name: 'Cancel' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(question.getByRole('status')).toHaveText('Working on it…');
  await expect(question).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
});

test('a form offers only what its tool can use', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  // A mirror copies what adds or cuts material, so no fillet.
  await menuAt(page, TOP);
  await entries(page).filter({ hasText: 'Mirror…' }).click();
  const mirror = page.getByRole('dialog', { name: 'Mirror' });
  await expect(mirror.getByRole('checkbox')).toHaveCount(2);
  await expect(mirror.getByRole('group', { name: 'Features' })).toContainText(/Base\s+Bolt holes/);
  await page.keyboard.press('Escape');

  // The selected edge lies on a body, so a revolve makes no new one.
  await menuAt(page, FRONT_EDGE);
  await entries(page).filter({ hasText: 'Revolve…' }).click();
  const revolve = page.getByRole('dialog', { name: 'Revolve' });
  await expect(revolve.getByLabel('Operation').getByRole('option')).toHaveText([
    'Choose…',
    'Add to the body',
    'Cut from the body',
    'Keep the overlap',
  ]);
  await page.keyboard.press('Escape');

  // A name in use moves to the selected face, and the form says so first.
  await menuAt(page, [30, -20, 2]);
  await entries(page).filter({ hasText: 'Name the face…' }).click();
  const naming = page.getByRole('dialog', { name: 'Name the face' });
  const alias = naming.getByLabel('New name');
  await alias.fill('front');
  await expect(alias).toHaveAccessibleDescription('');
  await alias.fill('top');
  await expect(alias).toHaveAccessibleDescription(
    'top names base.end now. The name moves to this face, with every feature that uses it.',
  );
  await page.keyboard.press('Escape');

  // The lines under a field belong to it.
  await menuAt(page, TOP);
  await entries(page).filter({ hasText: 'Hole…' }).click();
  const hole = page.getByRole('dialog', { name: 'Hole' });
  await expect(hole.getByLabel('Depth')).toHaveAccessibleDescription('Also takes: through');
  await expect(hole.getByLabel('Position X')).toHaveAccessibleDescription("From the part's origin, in the plane of the face");
});

test('a standard part is added from the menu, with the styles of its kind (F-401)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await menuAt(page, TOP);
  await entries(page).filter({ hasText: 'Standard part…' }).click();
  const form = page.getByRole('dialog', { name: 'Standard part' });
  // The kind decides the fields, and the styles a field offers.
  await expect(form.getByLabel('Style').getByRole('option')).toHaveText(['Default', 'Socket head', 'Button head', 'Countersunk']);
  await form.getByLabel('Style').selectOption({ label: 'Countersunk' });
  await form.getByLabel('Length').fill('10');
  await form.getByLabel('Kind').selectOption({ label: 'Ball bearing' });
  await expect(form.getByLabel('Size, such as 608')).toBeVisible();
  await form.getByLabel('Kind').selectOption({ label: 'Shaft' });
  await expect(form.getByLabel('Diameter in mm, such as 8')).toBeVisible();
  await form.getByLabel('Kind').selectOption({ label: 'Nut' });
  await expect(form.getByLabel('Length')).toHaveCount(0);
  await expect(form.getByLabel('Style').getByRole('option')).toHaveText(['Default', 'Hexagon', 'Thin hexagon']);
  await expect(form.getByLabel('Style')).toHaveValue('');
  await form.getByLabel('Size, such as M3').fill('M3');
  await form.getByLabel('Position X').fill('10');
  await form.getByLabel('Position Y').fill('0');
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form).toHaveCount(0);
  await expect(feature(page, 'motor_mount.standard_part_1')).toHaveCount(1);
  expect(await sent(page, 'edit_call')).toMatchObject([
    {
      tool: 'add_standard_part',
      input: { on: { face: 'base.end' }, kind: 'nut', size: 'M3', at: [{ id: 'p1', at_mm: [10, 0] }] },
    },
  ]);
  expect(errors).toEqual([]);
});

test('a pin hole is added from the menu with its fit class, never a clearance (F-503, AD-04)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await menuAt(page, TOP);
  await menu(page).getByRole('menuitem', { name: 'Pin…', exact: true }).click();
  const form = page.getByRole('dialog', { name: 'Pin' });
  // The fit table sizes the hole: the form asks for the fit class, and no field takes a clearance.
  await expect(form.getByLabel('Fit').getByRole('option')).toHaveText([
    'Choose…',
    'Press: goes in with force and holds',
    'Sliding: moves by hand with no play',
    'Loose: drops in with play',
  ]);
  await expect(form.getByLabel('End').getByRole('option')).toHaveText(['Choose…', 'The pin', 'The hole it goes into']);
  await form.getByLabel('End').selectOption({ label: 'The hole it goes into' });
  await form.getByLabel('Diameter').fill('3');
  await form.getByLabel('Length').fill('5');
  await form.getByLabel('Position X').fill('10');
  await form.getByLabel('Position Y').fill('0');
  await expect(form.getByRole('button', { name: 'Add' })).toBeDisabled();
  await form.getByLabel('Fit').selectOption({ label: 'Sliding: moves by hand with no play' });
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form).toHaveCount(0);
  await expect(feature(page, 'motor_mount.pin_1')).toHaveCount(1);
  expect(await sent(page, 'edit_call')).toMatchObject([
    {
      tool: 'add_pin',
      input: {
        on: { face: 'base.end' },
        end: 'hole',
        fit: 'sliding',
        diameter_mm: 3,
        length_mm: 5,
        at: [{ id: 'p1', at_mm: [10, 0] }],
      },
    },
  ]);
  expect(errors).toEqual([]);
});

test('a snap fit is added from the menu with its use and fit class, never a thickness (F-503, AD-04)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await menuAt(page, TOP);
  await menu(page).getByRole('menuitem', { name: 'Snap fit…', exact: true }).click();
  const form = page.getByRole('dialog', { name: 'Snap fit' });
  // The material sizes the arm and the fit table the catch: no field takes a thickness.
  await expect(form.getByLabel('Thickness')).toHaveCount(0);
  await expect(form.getByLabel('End').getByRole('option')).toHaveText(['Choose…', 'The hook', 'The catch it snaps into']);
  await expect(form.getByLabel('Use').getByRole('option')).toHaveText([
    'Choose…',
    'Once: snapped in and left',
    'Repeated: opened again and again',
  ]);
  await form.getByLabel('End').selectOption({ label: 'The hook' });
  await form.getByLabel('Direction').fill('90');
  await form.getByLabel('Length').fill('15');
  await form.getByLabel('Width').fill('6');
  await form.getByLabel('Undercut').fill('1.2');
  await form.getByLabel('Use').selectOption({ label: 'Repeated: opened again and again' });
  await form.getByLabel('Fit').selectOption({ label: 'Loose: drops in with play' });
  await form.getByLabel('Position X').fill('10');
  await form.getByLabel('Position Y').fill('0');
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form).toHaveCount(0);
  await expect(feature(page, 'motor_mount.snap_fit_1')).toHaveCount(1);
  expect(await sent(page, 'edit_call')).toMatchObject([
    {
      tool: 'add_snap_fit',
      input: {
        on: { face: 'base.end' },
        end: 'hook',
        toward_deg: 90,
        length_mm: 15,
        width_mm: 6,
        undercut_mm: 1.2,
        use: 'repeated',
        fit: 'loose',
        at: [{ id: 'p1', at_mm: [10, 0] }],
      },
    },
  ]);
  expect(errors).toEqual([]);
});

test('a text is added from the menu, with arrows few keyboards have, and small letters are a warning (ACW-99)', async ({ page }, info) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await menuAt(page, TOP);
  await menu(page).getByRole('menuitem', { name: 'Text…', exact: true }).click();
  const form = page.getByRole('dialog', { name: 'Text' });
  const words = form.getByLabel('Text', { exact: true });
  await expect(words).toBeFocused();
  // An arrow goes in where the cursor stands.
  await words.fill('front');
  await words.press('Home');
  await form.getByRole('button', { name: 'Insert an arrow to the left' }).click();
  await expect(words).toHaveValue('←front');
  await expect(words).toBeFocused();
  await page.keyboard.type(' ');
  await expect(words).toHaveValue('← front');
  await expect(form.getByLabel('Style').getByRole('option')).toHaveText([
    'Choose…',
    'Engraved: cut into the face',
    'Raised: standing out of the face',
  ]);
  await form.getByLabel('Style').selectOption({ label: 'Engraved: cut into the face' });
  await form.getByLabel('Letter height').fill('1,5');
  await expect(form.getByRole('button', { name: 'Add' })).toBeDisabled();
  await form.getByLabel('Depth').fill('0.6');
  // The text starts at the origin of the face, and stands at one point.
  await expect(form.getByLabel('Position X')).toHaveValue('0');
  await expect(form.getByRole('button', { name: 'Another position' })).toHaveCount(0);
  await form.getByLabel('Position X').fill('30');
  await expect(form.getByLabel('Angle')).toHaveAccessibleDescription('Counter-clockwise; 0 is upright on a wall');
  await form.getByLabel('Alignment').selectOption({ label: 'Starts at the position' });
  await page.screenshot({ path: info.outputPath('text.png') });
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form).toHaveCount(0);
  await expect(feature(page, 'motor_mount.text_1')).toHaveAttribute('aria-selected', 'true');
  expect(await sent(page, 'edit_call')).toMatchObject([
    {
      tool: 'add_text',
      input: {
        part: 'motor_mount',
        id: 'text_1',
        intent: 'Text',
        on: { face: 'base.end' },
        text: '← front',
        style: 'engraved',
        height_mm: 1.5,
        depth_mm: 0.6,
        align: 'left',
        at_mm: [30, 0],
      },
    },
  ]);
  // Letters of 1.5 mm are too small for a 0.4 mm nozzle: a warning, no refusal.
  const row = page.locator('li[data-check="text_size"]');
  await expect(row).toHaveAttribute('data-status', 'warn');
  await expect(row).toContainText('Letters 1.50 mm');
  await expect(row).toContainText('Make them 4.00 mm high or more.');
  expect(errors).toEqual([]);
});

test("a standard part's face offers no tool that changes a body (F-401)", async ({ page }) => {
  const { errors } = await open(page);
  // The bearing stands on a 60 × 40 × 8 mm plate; the mocked core draws it as a box 6 mm high.
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/axle'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-standard-parts', '1');
  await menuAt(page, [30, 0, 14]);
  await expect(entries(page)).toHaveText(['Standard part…', 'Component…', 'Name the face…', 'Place by this face…', 'Measure', 'Ask the AI']);
  expect(errors).toEqual([]);
});

test('a menu that waits for the core gives way to the next click or key', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.slow('selection_set', 500));
  const selection = page.getByRole('region', { name: 'Selection' });
  const message = page.getByRole('textbox', { name: 'Message to the assistant' });
  await menuAt(page, FRONT_EDGE);
  await message.click();
  await expect(selection).toBeVisible();
  await expect(menu(page)).toHaveCount(0);
  await expect(message).toBeFocused();
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click({ button: 'right' });
  await page.keyboard.press('Shift');
  await expect(selection).toContainText('Spur gear');
  await expect(menu(page)).toHaveCount(0);
  // Left alone, it opens as soon as the core has answered.
  await menuAt(page, FRONT_EDGE);
  await expect(menu(page)).toBeVisible();
});

test('a feature opens its own menu, which edits, suppresses and deletes it', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await feature(page, 'motor_mount.corners').click({ button: 'right' });
  await expect(feature(page, 'motor_mount.corners')).toHaveAttribute('aria-selected', 'true');
  await expect(menu(page)).toHaveAccessibleName('Actions for Motor mount · Corners · Fillet');
  await expect(entries(page)).toHaveText(['Edit', 'Rename… F2', 'Suppress', 'Delete']);

  // The keys move through the menu; Enter runs an entry.
  await expect(entries(page).nth(0)).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(entries(page).nth(3)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(menu(page)).toHaveCount(0);
  await expect(panel(page).getByRole('textbox', { name: 'Radius (mm) of Motor mount · Corners' })).toBeFocused();

  await feature(page, 'motor_mount.corners').click({ button: 'right' });
  await menu(page).getByRole('menuitemcheckbox', { name: 'Suppress' }).click();
  await expect(feature(page, 'motor_mount.corners')).toContainText('suppressed');
  await feature(page, 'motor_mount.corners').click({ button: 'right' });
  await expect(menu(page).getByRole('menuitemcheckbox', { name: 'Suppress' })).toHaveAttribute('aria-checked', 'true');
  await menu(page).getByRole('menuitem', { name: 'Delete' }).click();
  await expect(feature(page, 'motor_mount.corners')).toHaveCount(0);

  // What another feature uses stays, and the panel says why.
  await feature(page, 'motor_mount.outline').click({ button: 'right' });
  await menu(page).getByRole('menuitem', { name: 'Delete' }).click();
  await expect(panel(page).getByRole('region', { name: 'Properties' })).toContainText('Refused: Motor mount · Base still uses it. Change or delete that first.');
  await expect(feature(page, 'motor_mount.outline')).toHaveCount(1);
  expect((await sent(page, 'edit_call')).map((c) => (c as { tool: string; label: string }).label)).toEqual([
    'Suppress Motor mount · Corners',
    'Delete Motor mount · Corners',
    'Delete Motor mount · Outline',
  ]);
  await header(page).getByRole('button', { name: 'Undo' }).click();
  await expect(feature(page, 'motor_mount.corners')).toHaveCount(1);
  expect(errors).toEqual([]);
});

test('the keyboard opens a feature\'s and a part\'s menu', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await feature(page, 'motor_mount.base').click();
  await feature(page, 'motor_mount.base').press('ContextMenu');
  await expect(entries(page)).toHaveText(['Edit', 'Rename… F2', 'Suppress', 'Delete']);
  await page.keyboard.press('Escape');
  await expect(feature(page, 'motor_mount.base')).toBeFocused();
  const part = panel(page).getByRole('button', { name: 'Motor mount', exact: true });
  await part.press('ContextMenu');
  await expect(entries(page)).toHaveText(['Add a shape…', 'Connect with a joint…', 'Place…', 'Ask the AI', ...VIEW_ENTRIES, 'Rename… F2', 'Delete part…']);
  await expect(part).toHaveAttribute('aria-pressed', 'true');
});

test('deleting a part asks first, and only the click sends it as confirmed (F-209)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  const part = panel(page).getByRole('button', { name: 'Spur gear', exact: true });
  await part.click({ button: 'right' });
  await expect(part).toHaveAttribute('aria-pressed', 'true');
  await menu(page).getByRole('menuitem', { name: 'Delete part…' }).click();
  const question = page.getByRole('dialog', { name: 'Delete part Spur gear?' });
  await expect(question).toContainText('The part goes with its features (5). Undo brings it back.');
  await question.getByRole('button', { name: 'Cancel' }).click();
  await expect(question).toHaveCount(0);
  expect(await sent(page, 'edit_call')).toEqual([]);

  // A face of a part that is selected whole opens the part's menu.
  await menuAt(page, [90, 0, 8]);
  await expect(entries(page)).toHaveText(['Add a shape…', 'Connect with a joint…', 'Place…', 'Ask the AI', ...VIEW_ENTRIES, 'Rename… F2', 'Delete part…']);
  await entries(page).filter({ hasText: 'Delete part…' }).click();
  await question.getByRole('button', { name: 'Delete' }).click();
  await expect(question).toHaveCount(0);
  await expect(part).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  expect(await sent(page, 'edit_call')).toEqual([
    { tool: 'delete_part', input: { part: 'spur_gear' }, label: 'Delete part Spur gear', confirmed: true, based_on: 0 },
  ]);
  await header(page).getByRole('button', { name: 'Undo' }).click();
  await expect(part).toHaveCount(1);
  expect(errors).toEqual([]);
});

test('measuring and asking the AI work on the selection', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const selection = page.getByRole('region', { name: 'Selection' });
  await menuAt(page, TOP);
  await entries(page).filter({ hasText: 'Measure' }).click();
  await expect(selection.getByRole('status')).toHaveText('Area: 2400.00 mm²');
  // It was about that face: another selection drops it.
  await clickAt(page, FRONT_EDGE);
  await expect(selection.getByRole('status')).toHaveCount(0);
  await menuAt(page, FRONT_EDGE);
  await entries(page).filter({ hasText: 'Measure' }).click();
  await expect(selection.getByRole('status')).toHaveText('Length: 60.00 mm');

  // Faces and edges together: only what takes both.
  await clickAt(page, TOP, { modifiers: ['Shift'] });
  await menuAt(page, TOP);
  await expect(entries(page)).toHaveText(['Measure', 'Ask the AI', ...VIEW_ENTRIES]);
  await page.getByRole('button', { name: 'Minimize the assistant' }).click();
  await expect(menu(page)).toHaveCount(0);
  await menuAt(page, TOP);
  await entries(page).filter({ hasText: 'Ask the AI' }).click();
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await expect(assistant.getByRole('textbox', { name: 'Message to the assistant' })).toBeFocused();
  await expect(assistant).toContainText('With the selection');
});

test('the menu stays closed for what cannot be selected, a drag and beside the model', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  // A drag with the right button moves the view.
  const box = (await canvas(page).boundingBox())!;
  const [x, y] = await page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], TOP);
  await page.mouse.move(box.x + x, box.y + y);
  await page.mouse.down({ button: 'right' });
  await page.mouse.move(box.x + x + 40, box.y + y + 10, { steps: 4 });
  await page.mouse.up({ button: 'right' });
  await expect(menu(page)).toHaveCount(0);
  await canvas(page).click({ button: 'right', position: { x: 600, y: 90 } });
  await expect(menu(page)).toHaveCount(0);

  // The core refuses the edge: the refusal shows as for a click.
  await page.evaluate(() => {
    const mock = window.__acwMockCore;
    if (!mock) throw new Error('no mocked core');
    const original = mock.invoke.bind(mock);
    mock.invoke = ((command: string, args: unknown) =>
      command === 'selection_set'
        ? Promise.reject({ code: 'edge_unnamed', detail: 'shared names' })
        : original(command as never, args as never)) as typeof mock.invoke;
  });
  await menuAt(page, FRONT_EDGE);
  await expect(page.getByRole('alert')).toContainText('The faces of that edge share their names');
  await expect(menu(page)).toHaveCount(0);

  // While measuring by clicks the selection is hidden, and so is its menu.
  await page.getByRole('button', { name: 'Measure' }).click();
  await menuAt(page, TOP);
  await expect(menu(page)).toHaveCount(0);
});

test('the palette lists the menu\'s entries for the selection (NF-20)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  const listed = async () => {
    await page.keyboard.press('Control+K');
    const ids = await palette.getByRole('option').evaluateAll((nodes) => nodes.map((n) => n.getAttribute('data-action-id') ?? ''));
    await page.keyboard.press('Escape');
    await expect(palette).toHaveCount(0);
    return ids;
  };
  // Nothing selected: no entry for a selection.
  expect((await listed()).filter((id) => id.startsWith('selection.') && !id.startsWith('selection.part.'))).toEqual([
    'selection.clear',
  ]);
  for (const at of [TOP, FRONT_EDGE]) {
    await menuAt(page, at);
    // The menu opens once the core has named what was clicked.
    await expect(menu(page)).toBeVisible();
    const ids = await entries(page).evaluateAll((nodes) => nodes.map((n) => n.getAttribute('data-action') ?? ''));
    expect(ids.length).toBeGreaterThan(3);
    await page.keyboard.press('Escape');
    expect(await listed()).toEqual(expect.arrayContaining(ids));
  }
  await feature(page, 'motor_mount.base').click();
  expect(await listed()).toEqual(expect.arrayContaining(['feature.edit', 'feature.suppress', 'feature.delete']));

  // An entry runs from there as from the menu.
  await page.keyboard.press('Control+K');
  await palette.getByRole('combobox').fill('Fillet on the selection');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog', { name: 'Fillet' }).getByLabel('Radius')).toBeFocused();
});

test('the menu keeps inside the window', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.setViewportSize({ width: 1000, height: 460 });
  await page.locator('[data-action="selection.part.spur_gear"]').click();
  await feature(page, 'spur_gear.hub').scrollIntoViewIfNeeded();
  await feature(page, 'spur_gear.hub').click({ button: 'right' });
  const box = (await menu(page).boundingBox())!;
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.y + box.height).toBeLessThanOrEqual(460);
  // Another press closes it, here on the empty canvas left of the view menu.
  await page.getByRole('main').click({ position: { x: 200, y: 20 } });
  await expect(menu(page)).toHaveCount(0);
});
