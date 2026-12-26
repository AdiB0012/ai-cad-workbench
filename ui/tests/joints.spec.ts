import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The joint picker (F-507, F-120): two pieces chosen by their faces, every
// kind of joint with a picture and what the core says of it, and one call
// that builds both sides.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const entry = (page: Page, name: string) => page.getByRole('menu').getByRole('menuitem', { name });
const picker = (page: Page) => page.getByRole('dialog', { name: 'Connect two pieces with a joint' });
const kinds = (page: Page) => picker(page).getByRole('radiogroup', { name: 'Joints' });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);

async function openProject(page: Page, name: string, bodies: number) {
  await page.evaluate((folder) => window.__acwMockCore?.pickFolder(folder), `/projects/${name}`);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(bodies));
}

/** Clicks the canvas where the model's point `at` shows. */
async function clickAt(page: Page, at: [number, number, number], options: Parameters<ReturnType<typeof canvas>['click']>[0] = {}) {
  const point = await page.evaluate((p) => window.__acwScene?.screenPoint(p), at);
  if (!point) throw new Error('no scene');
  await canvas(page).click({ position: { x: point[0], y: point[1] }, ...options });
}

const sent = (page: Page, command: string, tool: string) =>
  page.evaluate(
    ([c, t]) =>
      window.__acwMockCore?.calls
        .filter((call) => call.command === c)
        .map((call) => call.args as { tool: string; input: unknown; label?: string })
        .filter((args) => args.tool === t) ?? [],
    [command, tool] as const,
  );

// The floor's halves are 60 × 80 × 5 mm and touch at x = 60. The rear one
// ends at x = 120.
const FRONT = { part: 'floor_front', face: 'body.side[right]' };
const REAR = { part: 'floor_rear', face: 'body.side[left]' };

/** Opens the picker for the floor's cut: hides the rear half to reach the front one's cut face. */
async function openOnTheCut(page: Page) {
  await openProject(page, 'floor', 2);
  await page.getByRole('button', { name: 'Hide Floor rear' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  await page.keyboard.press('3');
  await clickAt(page, [60, 40, 2.5], { button: 'right' });
  await entry(page, 'Connect with a joint…').click();
  await expect(picker(page)).toBeVisible();
}

test('the picker finds the other half, recommends a joint and builds both sides in one step (F-507)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openOnTheCut(page);

  // The face that lies against the picked one is taken without a click, also while its part is hidden.
  await expect(picker(page)).toContainText('Floor front: body.side[right]');
  await expect(picker(page)).toContainText('Floor rear: body.side[left]');
  await expect(picker(page)).toContainText('The cut is 80 mm long and 5 mm thick.');
  expect(await sent(page, 'read_call', 'suggest_joints')).toEqual([{ tool: 'suggest_joints', input: { a: FRONT, b: REAR } }]);

  // All twelve kinds show, each with its picture; those that do not fit come last and say why.
  await expect(kinds(page).getByRole('radio')).toHaveCount(12);
  await expect(kinds(page).locator('svg')).toHaveCount(12);
  const flange = kinds(page).getByRole('radio', { name: /Screw flange/ });
  await expect(flange).toBeChecked();
  await expect(kinds(page).locator('[data-joint="screw_flange"]')).toContainText('Recommended');
  await expect(kinds(page).locator('[data-joint="tongue_groove"]')).toContainText('Better avoided');
  await expect(kinds(page).getByRole('radio', { name: /Sliding joint with a catch/ })).toBeDisabled();
  await expect(kinds(page).locator('label').last()).toContainText('The cut is 5 mm thick. This joint needs 8 mm.');
  const about = picker(page).getByRole('region', { name: 'Screw flange' });
  await expect(about).toContainText('screws and heat inserts');
  await expect(about).toContainText('Floor front gets 2 mm longer.');
  // F-504: what needs support says so before it is added, and the flange as it stands needs none.
  await expect(kinds(page).getByText('Needs support')).toHaveCount(4);
  await expect(kinds(page).locator('[data-joint="screw_flange"]')).not.toContainText('Needs support');
  await expect(about).toContainText('Up to M4, the holes print without support.');
  await about.getByLabel('Other side').check();
  await expect(kinds(page).locator('[data-joint="screw_flange"]')).toContainText('Needs support');
  await expect(about).toContainText('this joint needs support on both: it reaches lower than the piece itself. Without “Other side” it needs none.');
  await about.getByLabel('Other side').uncheck();
  await expect(about).not.toContainText('needs support');

  await about.getByLabel('How many').fill('3');
  await about.getByLabel('Fit').selectOption('loose');
  await picker(page).getByRole('button', { name: 'Add the joint' }).click();

  // Then the dialog says what the joint takes.
  const after = page.getByRole('dialog', { name: 'Screw flange added' });
  await expect(after).toContainText('To buy: 3 × M3x10 socket head screw, 3 × M3x5.7 heat insert.');
  await expect(after).toContainText('Print the fit coupon first');
  await after.getByRole('button', { name: 'Done' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(await sent(page, 'edit_call', 'add_joint')).toEqual([
    {
      tool: 'add_joint',
      input: { id: 'joint_1', intent: 'Connects Floor front and Floor rear', a: FRONT, b: REAR, kind: 'screw_flange', count: 3, fit: 'loose' },
      label: 'Screw flange between Floor front and Floor rear',
      based_on: 0,
    },
  ]);

  // Both sides are there, and one undo takes both back.
  await expect(feature(page, 'floor_front.joint_1_head_lugs')).toHaveCount(1);
  await panel(page).getByRole('button', { name: 'Floor rear', exact: true }).click();
  await expect(feature(page, 'floor_rear.joint_1_insert_lugs')).toHaveCount(1);
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(feature(page, 'floor_rear.body')).toHaveCount(1);
  await expect(feature(page, 'floor_rear.joint_1_insert_lugs')).toHaveCount(0);
  await panel(page).getByRole('button', { name: 'Floor front', exact: true }).click();
  await expect(feature(page, 'floor_front.body')).toHaveCount(1);
  await expect(feature(page, 'floor_front.joint_1_head_lugs')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('what the user needs changes the list and the recommendation, and the pieces swap', async ({ page }) => {
  await open(page);
  await openOnTheCut(page);
  const apart = picker(page).getByRole('radiogroup', { name: 'Must the pieces come apart again?' });

  await apart.getByRole('radio', { name: 'No, glue is fine' }).check();
  await expect(kinds(page).getByRole('radio', { name: /Alignment pins/ })).toBeChecked();
  await expect(picker(page).getByRole('region', { name: 'Alignment pins' })).toContainText('printed pins, glue');
  // The last answer stands until the core has given the next one.
  const answer = await page.evaluateHandle(() => window.__acwMockCore!.hold('read_call'));
  await apart.getByRole('radio', { name: 'Yes' }).check();
  await expect(kinds(page)).toHaveAttribute('aria-busy', 'true');
  await expect(picker(page)).not.toContainText('No joint fits this cut');
  await expect(picker(page).getByRole('region', { name: 'Alignment pins' })).toBeVisible();
  await expect(picker(page).getByRole('button', { name: 'Add the joint' })).toBeDisabled();
  await answer.evaluate((release) => release());
  await expect(kinds(page).getByRole('radio', { name: /Screw flange/ })).toBeChecked();
  // A joint that holds only with glue is no choice then.
  await expect(kinds(page).getByRole('radio')).toHaveCount(7);
  await expect(kinds(page).getByRole('radio', { name: /Lap joint/ })).toHaveCount(0);

  await apart.getByRole('radio', { name: 'No, glue is fine' }).check();
  await expect(kinds(page).getByRole('radio', { name: /Alignment pins/ })).toBeChecked();
  await kinds(page).getByRole('radio', { name: /Scarf joint/ }).check();
  const scarf = picker(page).getByRole('region', { name: 'Scarf joint' });
  await expect(scarf).toContainText('glue');
  // It runs along the whole seam, so there is no number of places to choose.
  await expect(scarf.getByLabel('How many')).toHaveCount(0);
  await expect(scarf.getByLabel('Screw')).toHaveCount(0);
  // The other side only moves the support to the other piece, so turning a piece over is what helps.
  await expect(scarf).toContainText('As Floor front lies on the plate, this joint needs support on it: part of it hangs in the air. Laid on the plate the other way up, Floor front needs none.');
  await scarf.getByLabel('Other side').check();
  await expect(scarf).toContainText('Laid on the plate the other way up, Floor rear needs none.');

  await picker(page).getByRole('button', { name: 'Swap the pieces' }).click();
  await expect(scarf).toContainText('Floor rear gets 10.45 mm longer.');
  await picker(page).getByRole('button', { name: 'Add the joint' }).click();
  const after = page.getByRole('dialog', { name: 'Scarf joint added' });
  await expect(after).toContainText('Glue the pieces');
  await expect(after).toContainText('Print Floor front with supports, or the other way up, where it needs none.');
  expect(await sent(page, 'edit_call', 'add_joint')).toMatchObject([{ input: { a: REAR, b: FRONT, kind: 'scarf', flip: true } }]);
});

test('the kinds are picked with the arrow keys, and Enter adds the joint', async ({ page }) => {
  await open(page);
  await openOnTheCut(page);
  await expect(kinds(page).getByRole('radio', { name: /Screw flange/ })).toBeFocused();
  for (let i = 0; i < 7; i += 1) await page.keyboard.press('ArrowRight');
  await expect(kinds(page).getByRole('radio', { name: /Bow-tie key/ })).toBeChecked();
  await picker(page).getByLabel('How many').press('Enter');
  const after = page.getByRole('dialog', { name: 'Bow-tie key added' });
  await expect(after).toContainText('To print as well: 2 × Joint 1 key.');
  await expect(after).toContainText('It holds without glue.');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(panel(page)).toContainText('Joint 1 key');
});

test('two faces picked on two parts open the picker, and a refusal shows in it', async ({ page }) => {
  await open(page);
  await openProject(page, 'gearbox', 2);
  // Two parts side by side: the tops of the motor mount and the gear.
  await clickAt(page, [30, 0, 4]);
  await clickAt(page, [90, 0, 8], { modifiers: ['Shift'] });
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveCount(2);
  await clickAt(page, [30, 0, 4], { button: 'right' });
  await entry(page, 'Connect with a joint…').click();
  await expect(picker(page)).toContainText('Motor mount: base.end');
  await expect(picker(page)).toContainText('Spur gear: ');

  // What the tool refuses, it says in the dialog, and nothing is lost.
  await picker(page).getByLabel('Name').fill('Joint 1');
  await picker(page).getByRole('button', { name: 'Add the joint' }).click();
  await expect(picker(page).getByRole('status')).toContainText('Refused: An id is lower case letters');
  await expect(picker(page).getByLabel('Name')).toHaveValue('Joint 1');
  await picker(page).getByLabel('Name').fill('seam');
  await expect(picker(page).getByRole('status')).toHaveCount(0);
  await picker(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(await sent(page, 'edit_call', 'add_joint')).toHaveLength(1);
});

test('a part picked whole is joined where it touches another one', async ({ page }) => {
  const { errors } = await open(page);
  await openProject(page, 'floor', 2);
  await panel(page).getByRole('button', { name: 'Floor rear', exact: true }).click({ button: 'right' });
  await entry(page, 'Connect with a joint…').click();
  await expect(picker(page)).toContainText('Floor rear: body.side[left]');
  await expect(picker(page)).toContainText('Floor front: body.side[right]');
  await expect(kinds(page).getByRole('radio', { name: /Screw flange/ })).toBeChecked();
  expect(errors).toEqual([]);
});

test('for a part that touches nothing, the viewport asks for both faces', async ({ page }) => {
  const { errors } = await open(page);
  await openProject(page, 'gearbox', 2);
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click({ button: 'right' });
  await entry(page, 'Connect with a joint…').click();
  await expect(page.getByText('Click the flat face of one piece, where the joint goes.')).toBeVisible();
  await clickAt(page, [30, 0, 4]);
  await expect(page.getByText('Now click the flat face where the other piece meets Motor mount.')).toBeVisible();
  await clickAt(page, [90, 0, 8]);
  await expect(picker(page)).toContainText('Motor mount: base.end');
  await expect(picker(page)).toContainText('Spur gear: ');
  expect(errors).toEqual([]);
});

test('without a face against it, the viewport asks for the other piece', async ({ page }) => {
  const { errors } = await open(page);
  await openProject(page, 'gearbox', 2);
  const hint = page.getByText('Now click the flat face where the other piece meets Motor mount.');

  await clickAt(page, [30, 0, 4], { button: 'right' });
  await entry(page, 'Connect with a joint…').click();
  await expect(hint).toBeVisible();
  await expect(picker(page)).toHaveCount(0);
  // Escape ends it, and the selection stays.
  await page.keyboard.press('Escape');
  await expect(hint).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText(['Motor mount: base.end']);

  await clickAt(page, [30, 0, 4], { button: 'right' });
  await entry(page, 'Connect with a joint…').click();
  // A face of the same piece is none of the other one.
  await clickAt(page, [30, -20, 2]);
  await expect(page.getByText('That face is on the same piece. Click one on the other piece.')).toBeVisible();
  await clickAt(page, [90, 0, 8]);
  await expect(picker(page)).toContainText('Spur gear: ');

  // Another face can be picked from the dialog, and the wait can be cancelled.
  await picker(page).getByRole('button', { name: 'Pick another face…' }).click();
  await expect(picker(page)).toHaveCount(0);
  await expect(hint).toBeVisible();
  await page.getByRole('main').getByRole('button', { name: 'Cancel' }).click();
  await expect(hint).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a joint that waits for a click ends with a measurement, a form of the tool bar and its project', async ({ page }) => {
  await open(page);
  await openProject(page, 'gearbox', 2);
  const hint = page.getByText('Click the flat face of one piece, where the joint goes.');
  const wait = async () => {
    await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click({ button: 'right' });
    await entry(page, 'Connect with a joint…').click();
    await expect(hint).toBeVisible();
  };

  // The picks of a measurement go when a joint starts, and the joint when a measurement does.
  await page.keyboard.press('m');
  await clickAt(page, [30, 0, 4]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await wait();
  await expect(canvas(page)).toHaveAttribute('data-picked', '0');
  await page.keyboard.press('m');
  await expect(hint).toHaveCount(0);
  await page.keyboard.press('m');

  // The tool bar's form takes clicks too, so the two never wait for one at the same time.
  const hole = page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Hole', exact: true });
  await hole.click();
  await expect(hole).toHaveAttribute('aria-pressed', 'true');
  await wait();
  await expect(hole).toHaveAttribute('aria-pressed', 'false');
  await hole.click();
  await expect(hint).toHaveCount(0);
  await hole.click();

  await wait();
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/floor'));
  await page.keyboard.press('Control+o');
  await expect(panel(page)).toContainText('Floor front');
  await expect(hint).toHaveCount(0);
});

test('in Assemble mode, the faces are picked where the parts stand', async ({ page }) => {
  const { errors } = await open(page);
  await openProject(page, 'racer', 4);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Assemble' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await panel(page).getByRole('button', { name: 'Chassis on floor' }).click({ button: 'right' });
  await entry(page, 'Connect with a joint…').click();
  // The plate stands 20 mm up and is 6 mm thick; the nose starts at its end and is 40 mm high.
  await clickAt(page, [-100, 0, 26]);
  await expect(page.getByText('Now click the flat face where the other piece meets chassis.')).toBeVisible();
  await clickAt(page, [260, 0, 60]);
  await expect(picker(page)).toContainText('Chassis: body.end');
  await expect(picker(page)).toContainText('Nose: body.end');
  expect(errors).toEqual([]);
});

test('a hidden part is joined at its selected face', async ({ page }) => {
  await open(page);
  await openProject(page, 'floor', 2);
  await page.getByRole('button', { name: 'Hide Floor rear' }).click();
  await page.keyboard.press('3');
  await clickAt(page, [60, 40, 2.5]);
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText(['Floor front: body.side[right]']);
  await page.getByRole('button', { name: 'Hide Floor front' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox').fill('two pieces');
  await page.keyboard.press('Enter');
  await expect(picker(page)).toContainText('Floor rear: body.side[left]');
});

test('the picker says why the core has no answer, and asks again', async ({ page }) => {
  await open(page);
  await openProject(page, 'no-target', 2);
  await clickAt(page, [30, 0, 4]);
  await clickAt(page, [90, 0, 8], { modifiers: ['Shift'] });
  await clickAt(page, [30, 0, 4], { button: 'right' });
  await page.evaluate(() => window.__acwMockCore?.failReads({ code: 'io', detail: 'the worker stopped' }));
  await entry(page, 'Connect with a joint…').click();
  await expect(picker(page).getByRole('alert')).toHaveText('The app could not look at the cut. Try again.');
  await expect(picker(page).getByRole('button', { name: 'Add the joint' })).toBeDisabled();

  // The next answer is a refusal, in the core's own words.
  await page.evaluate(() => window.__acwMockCore?.failReads(null));
  await picker(page).getByRole('button', { name: 'Try again' }).click();
  await expect(picker(page).getByRole('status')).toContainText('the part has no target');
  await expect(picker(page).getByRole('alert')).toHaveCount(0);
  await expect(kinds(page)).toHaveCount(0);
  await picker(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('the picker speaks German', async ({ page }) => {
  await open(page);
  await openOnTheCut(page);
  await page.keyboard.press('Escape');
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  await clickAt(page, [60, 40, 2.5], { button: 'right' });
  await page.getByRole('menuitem', { name: 'Mit einer Verbindung zusammenfügen…' }).click();
  const dialog = page.getByRole('dialog', { name: 'Zwei Stücke mit einer Verbindung zusammenfügen' });
  await expect(dialog.getByRole('radio', { name: /Schraubflansch/ })).toBeChecked();
  await expect(dialog).toContainText('Der Schnitt ist 80 mm lang und 5 mm dick.');
});
