import { expect, test, type Locator, type Page } from '@playwright/test';
import { expectReason, frames, open } from './app';

// Joints that move (F-111): the section with a slider for each joint and the
// form in Assemble mode, and the parts in the view that turn, slide and take
// along what hangs on them, without a change to the project. The mocked
// project `steered` is a corner of a car: the wheel rolls on the upright,
// which steers on the arm about the king pin, which slides on the chassis. In
// `wishbones` two arms of 50 mm hold the upright and close a loop.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const joints = (page: Page) => project(page).getByRole('region', { name: 'Joints' });
const joint = (page: Page, name: string) => joints(page).locator(`[data-joint="${name}"]`);
const slider = (page: Page, name: string) => joints(page).getByRole('slider', { name: `Move ${name}` });
const form = (page: Page, title: string) => joints(page).getByRole('group', { name: title, exact: true });
const tool = (page: Page, name: string) => page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name, exact: true });
const moved = (page: Page) => page.getByRole('group', { name: 'Joints moved in the view' });
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
/** What the core tells the window, without the projects opened before: the picture of one is taken when the window has time. */
const slices = (page: Page) =>
  page.evaluate(async () => {
    const { recent: _, ...rest } = (await window.__acwMockCore!.invoke('project_snapshot')).slices;
    return rest;
  });

async function openProject(page: Page, name: string, bodies: string) {
  await page.evaluate((folder) => window.__acwMockCore?.pickFolder(folder), `/projects/${name}`);
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText(name);
  await expect(canvas(page)).toHaveAttribute('data-bodies', bodies);
}

async function openSteered(page: Page) {
  const opened = await open(page);
  await openProject(page, 'steered', '4');
  await page.keyboard.press('Control+2');
  await expect(joints(page).locator('[data-joint]')).toHaveCount(3);
  return opened;
}

async function openWishbones(page: Page) {
  const opened = await open(page);
  await openProject(page, 'wishbones', '4');
  await page.keyboard.press('Control+2');
  await expect(joints(page).locator('[data-joint]')).toHaveCount(5);
  return opened;
}

/** The middle of each part as it is drawn. */
const middles = (page: Page) =>
  page.evaluate(() => Object.fromEntries(window.__acwScene!.boxes().map(({ key, min, max }) => [key.split('|')[0]!, min.map((low, i) => (low + max[i]!) / 2)] as const)));

/** Whether `part` is drawn with its middle at `at`, in mm. */
async function expectAt(page: Page, part: string, at: [number, number, number]) {
  await expect.poll(async () => (await middles(page))[part]!.map((x, i) => Math.abs(x - at[i]!) < 0.01), `${part} is at ${at.join(', ')}`).toEqual([true, true, true]);
}

const [sin, cos] = [Math.sin(Math.PI / 6), Math.cos(Math.PI / 6)];

test('a wheel on its upright swings by 30 degrees each way about the king pin, and nothing is changed', async ({ page }) => {
  const { errors, outside } = await openSteered(page);
  await expect(joints(page).locator('[data-joint] .value')).toHaveText(['slides on Chassis', 'turns on Upright', 'turns on Arm']);
  const stood = await middles(page);
  const before = await slices(page);
  const calls = await page.evaluate(() => window.__acwMockCore!.calls.length);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '0°');
  await expect(moved(page)).toHaveCount(0);

  // The wheel stands 24 mm beside the king pin, which is at 70, 70.
  await slider(page, 'steer').press('End');
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '30°');
  await expect(joint(page, 'steer').locator('.at')).toHaveText('30°');
  await expectAt(page, 'wheel', [70 - 24 * sin, 70 + 24 * cos, 30]);
  await expect(canvas(page)).toHaveAttribute('data-moved', 'moved');
  await slider(page, 'steer').press('ArrowRight');
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '30°');
  await slider(page, 'steer').press('Home');
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '-30°');
  await expectAt(page, 'wheel', [70 + 24 * sin, 70 + 24 * cos, 30]);
  await slider(page, 'steer').press('ArrowRight');
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '-29.5°');
  await slider(page, 'steer').press('Home');

  // What the wheel hangs on takes it along, turned as it is: 12 mm up, and 4 mm down.
  await slider(page, 'bump').press('End');
  await expect(slider(page, 'bump')).toHaveAttribute('aria-valuetext', '12 mm');
  await expectAt(page, 'wheel', [70 + 24 * sin, 70 + 24 * cos, 42]);
  await expectAt(page, 'upright', [70, 70, 42]);
  await expectAt(page, 'chassis', [0, 0, 3]);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '-30°');
  await slider(page, 'bump').press('Home');
  await expectAt(page, 'wheel', [70 + 24 * sin, 70 + 24 * cos, 26]);

  // Looking is no change: the core was asked where the parts are, and nothing else.
  expect(await slices(page)).toEqual(before);
  await expect(undo(page)).toBeDisabled();
  const sent = await page.evaluate((n) => window.__acwMockCore!.calls.slice(n).map((c) => c.command), calls);
  expect(sent).toContain('joint_positions');
  expect(sent.filter((command) => !['joint_positions', 'project_picture', 'project_snapshot'].includes(command))).toEqual([]);

  await moved(page).getByRole('button', { name: 'Back in place' }).click();
  await expect(moved(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-moved', /./);
  expect(await middles(page)).toEqual(stood);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '0°');
  await expect(slider(page, 'bump')).toHaveAttribute('aria-valuetext', '0 mm');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a joint is added, changed and removed, each in one undo step', async ({ page }) => {
  const { errors } = await openSteered(page);
  // One part moves by one joint, so the new one starts with a part that has none.
  await tool(page, 'Joint').click();
  await expect(form(page, 'New joint')).toBeVisible();
  const card = form(page, 'New joint');
  await expect(card.getByLabel('Moves')).toHaveValue('chassis');
  await expect(card.getByLabel('Name')).toHaveValue('chassis_joint');

  await joint(page, 'roll').getByRole('button').first().click();
  await form(page, 'roll').getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(joint(page, 'roll')).toHaveCount(0);
  await expect.poll(async () => (await slices(page)).history.undo).toEqual(['Remove the joint roll']);
  // Without it the wheel stays behind.
  await slider(page, 'steer').press('End');
  await expectAt(page, 'upright', [70, 70, 30]);
  await expectAt(page, 'wheel', [70, 94, 30]);

  await joints(page).getByRole('button', { name: 'Add a joint…' }).click();
  await expect(card.getByLabel('Moves')).toHaveValue('chassis');
  await card.getByLabel('Moves').selectOption('wheel');
  await expect(card.getByLabel('Name')).toHaveValue('wheel_joint');
  // It starts at what the part stands on, and a plane is no axis to turn about.
  await expect(card.getByLabel('About')).toHaveValue('skeleton.front_axle');
  await expect(card.getByLabel('About').getByRole('option')).toHaveText(['axis X', 'axis Y', 'axis Z', 'a face', 'front_axle', 'king_pin'].map((name) => new RegExp(name, 'i')));
  await card.getByLabel('Name').fill('spin');
  await card.getByLabel('Hangs on').selectOption('upright');
  await card.getByLabel('All the way round').uncheck();
  await card.getByLabel('From').fill('-lock / 2');
  await card.getByLabel('To').fill('45');
  await card.getByRole('button', { name: 'Apply' }).click();
  await expect(card).toHaveCount(0);
  await expect(joint(page, 'spin')).toContainText('turns on Upright');
  expect((await slices(page)).joints.find(({ joint: name }) => name === 'spin')).toMatchObject({
    input: { kind: 'revolute', moves: 'wheel', on: 'upright', at: { skeleton: 'front_axle' }, range_deg: [{ expr: '-lock / 2' }, 45] },
    range: { lowest: -15, highest: 45, free: false },
  });

  // Another limit, and a way that a joint cannot be: the core says why.
  await joint(page, 'spin').getByRole('button').first().click();
  const spin = form(page, 'spin');
  await expect(spin.getByRole('button', { name: 'Apply' })).toBeDisabled();
  await spin.getByLabel('From').fill('10');
  await spin.getByRole('button', { name: 'Apply' }).click();
  await expect(spin.getByRole('status')).toContainText('Refused');
  await spin.getByLabel('From').fill('-60');
  await spin.getByRole('button', { name: 'Apply' }).click();
  await expect.poll(async () => (await slices(page)).history.undo).toEqual(['Change the joint spin', 'Add the joint spin', 'Remove the joint roll']);
  await slider(page, 'spin').press('Home');
  await expect(slider(page, 'spin')).toHaveAttribute('aria-valuetext', '-60°');

  for (const left of [['bump', 'spin', 'steer'], ['bump', 'steer'], ['bump', 'roll', 'steer']]) {
    await undo(page).click();
    await expect.poll(async () => (await slices(page)).joints.map(({ joint: name }) => name)).toEqual(left);
  }
  await expect(undo(page)).toBeDisabled();
  expect(errors).toEqual([]);
});

test('a slide goes along a face picked in the view, and a part that moves keeps its place', async ({ page }) => {
  const { errors } = await openSteered(page);
  await joint(page, 'bump').getByRole('button').first().click();
  const card = form(page, 'bump');
  await expect(card.getByLabel('From')).toHaveValue('-travel / 3');
  await card.getByLabel('Along').selectOption({ label: 'a face' });
  await expect(card.getByRole('button', { name: 'Apply' })).toBeDisabled();
  // The arm's end that points to the front is only 6 mm high, so the user goes nearer.
  const end = () => page.evaluate(() => window.__acwScene!.screenPoint([82, 60, 5]));
  const far = await end();
  await canvas(page).hover({ position: { x: far[0]!, y: far[1]! } });
  for (let i = 0; i < 6; i++) await page.mouse.wheel(0, -200);
  await frames(page);
  const [x, y] = await end();
  await canvas(page).click({ position: { x: x!, y: y! } });
  await expect(card.locator('[data-face]')).toHaveText('body.side[right]');
  await card.getByRole('button', { name: 'Apply' }).click();
  await expect.poll(async () => (await slices(page)).joints[0]!.axle?.direction).toEqual([1, 0, 0]);
  await slider(page, 'bump').press('End');
  await expectAt(page, 'wheel', [82, 94, 30]);

  // The place a joint moves cannot go while the joint is there.
  await project(page).locator('[data-place="wheel"]').getByRole('button').first().click();
  const place = project(page).locator('.layout').getByRole('group', { name: 'Wheel', exact: true });
  await place.getByRole('button', { name: 'Take out', exact: true }).click();
  await expect(place.getByRole('status')).toContainText('roll');
  expect((await slices(page)).places).toHaveLength(4);
  expect(errors).toEqual([]);
});

test('a parameter moves the limits of the joints that use it, and a joint past its new limit goes back to it', async ({ page }) => {
  await openSteered(page);
  await slider(page, 'steer').press('End');
  const row = project(page).locator('[data-layout-parameter="lock"]');
  await row.getByRole('button').click();
  const card = project(page).locator('.layout').getByRole('group', { name: 'lock', exact: true });
  await card.getByLabel('Value', { exact: true }).fill('20 deg');
  await card.getByRole('button', { name: 'Apply' }).click();
  // The joint stands at its new limit, as the core works it out.
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '20°');
  await expectAt(page, 'wheel', [70 - 24 * Math.sin(Math.PI / 9), 70 + 24 * Math.cos(Math.PI / 9), 30]);
  expect((await slices(page)).parameters.find(({ name }) => name === 'lock')?.used_by.joints).toEqual(['steer']);
});

test('joints, the exploded view, another mode and another project end one another', async ({ page }) => {
  const { errors } = await openSteered(page);
  const stood = await middles(page);
  await slider(page, 'steer').press('End');
  await expect(moved(page)).toBeVisible();
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await expect(moved(page)).toHaveCount(0);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '0°');
  await slider(page, 'steer').press('End');
  await expect(canvas(page)).not.toHaveAttribute('data-apart', /./);
  await expectAt(page, 'wheel', [70 - 24 * sin, 70 + 24 * cos, 30]);

  // Measured is what the parts are, where they stand.
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  for (const at of [[70, 60, 50], [0, 0, 6]] as const) {
    const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint([...p]), at);
    await canvas(page).click({ position: { x: x!, y: y! } });
  }
  await expect(page.getByRole('region', { name: 'Measurements' })).toContainText('Measured where the parts stand, not as the joints are moved.');
  await page.getByRole('button', { name: 'Select', exact: true }).click();

  await page.keyboard.press('Control+1');
  await expect(moved(page)).toHaveCount(0);
  await page.keyboard.press('Control+2');
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '0°');
  expect(await middles(page)).toEqual(stood);

  await slider(page, 'steer').press('End');
  await expect(moved(page)).toBeVisible();
  await openProject(page, 'buggy', '15');
  await page.keyboard.press('Control+2');
  await expect(moved(page)).toHaveCount(0);
  await expect(joints(page)).toContainText('No joints yet');
  expect(errors).toEqual([]);
});

test('a joint needs a part in a place, and the button says so', async ({ page }) => {
  await open(page);
  await openProject(page, 'gearbox', '2');
  await page.keyboard.press('Control+2');
  await expect(tool(page, 'Joint')).toBeDisabled();
  await expectReason(tool(page, 'Joint'), 'A joint moves a part that stands in a place. Place a part first.');
});

test("a change of the assistant's to a joint shows what it does, and the parts are in place meanwhile", async ({ page }) => {
  const { errors } = await openSteered(page);
  await slider(page, 'steer').press('End');
  await expect(moved(page)).toBeVisible();
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: { steps: ['Steer further'], assertions: [{ id: 'one', kind: 'bodies', part: 'wheel', min: 1, max: 1 }] }, ...call }] });
    core?.scriptReply({
      pieces: ['Building.'],
      calls: [{ id: 'a', tool: 'set_moving_joint', input: { name: 'steer', kind: 'revolute', moves: 'upright', on: 'arm', at: { skeleton: 'king_pin' }, range_deg: [-40, 40] }, ...call }],
    });
    core?.scriptReply({ pieces: ['Built.'] });
  });
  const side = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await side.getByRole('tab', { name: 'Assistant', exact: true }).click();
  await side.getByRole('textbox', { name: 'Message to the assistant' }).fill('More lock');
  await page.keyboard.press('Enter');
  await side.getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();
  const change = side.getByRole('group', { name: "The assistant's change" });
  await expect(change).toBeVisible();
  const preview = side.getByRole('region', { name: 'Preview' });
  await expect(preview).toContainText('Joint: steer');
  await expect(preview).toContainText('-lock');
  await expect(preview).toContainText('-40');
  await expect(moved(page)).toHaveCount(0);
  await expect(slider(page, 'steer')).toBeDisabled();
  await change.getByRole('button', { name: 'Accept' }).click();
  await expect(slider(page, 'steer')).toBeEnabled();
  await slider(page, 'steer').press('Home');
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '-40°');
  expect(errors).toEqual([]);
});

test('a wheel on two arms goes up and down with everything in the loop, and the panel says what ends it', async ({ page }) => {
  const { errors, outside } = await openWishbones(page);
  const stood = await middles(page);
  const before = await slices(page);
  const lift = joints(page).locator('[data-lift]');
  const up = lift.getByRole('slider', { name: 'Lift Wheel' });
  // The wheel is what the user most likely lifts, and nothing is moved yet.
  await expect(lift.getByLabel('Lift', { exact: true })).toHaveValue('wheel');
  await expect(up).toHaveAttribute('aria-valuetext', '0 mm');
  await expect(lift).toContainText('Up to 25 mm, where upper_in is at its end, 30°.');
  await expect(lift).toContainText('Down to -17.1 mm, where lower_in is at its end, -20°.');
  await expect(moved(page)).toHaveCount(0);
  // The balls only follow, so there is nothing to move them by.
  await expect(slider(page, 'lower_out')).toHaveCount(0);
  await expect(joint(page, 'lower_out')).toContainText('goes along, now at 0°');

  await up.press('End');
  await expect(up).toHaveAttribute('aria-valuetext', '25 mm');
  const nearer = 50 * (1 - cos);
  await expectAt(page, 'wheel', [70, 92 - nearer, 50]);
  await expectAt(page, 'upright', [70, 74 - nearer, 50]);
  await expect(slider(page, 'lower_in')).toHaveAttribute('aria-valuetext', '30°');
  await expect(slider(page, 'upper_in')).toHaveAttribute('aria-valuetext', '30°');
  await expect(joint(page, 'lower_out')).toContainText('goes along, now at 30°');
  await up.press('Home');
  await expect(up).toHaveAttribute('aria-valuetext', '-17.1 mm');
  await expectAt(page, 'chassis', stood.chassis as [number, number, number]);

  // One arm takes the other along. It could turn further by itself, and says what holds it.
  await slider(page, 'lower_in').press('End');
  await expect(slider(page, 'lower_in')).toHaveAttribute('aria-valuetext', '30°');
  await expect(joint(page, 'lower_in').getByRole('status')).toHaveText('It goes no further: upper_in is at its end, 30°.');
  await expect(up).toHaveAttribute('aria-valuetext', '25 mm');
  await slider(page, 'lower_in').press('ArrowLeft');
  await expect(joint(page, 'lower_in').getByRole('status')).toHaveCount(0);

  // Another part of the loop: from the list, or clicked in the view.
  await lift.getByLabel('Lift', { exact: true }).selectOption('upright');
  await expect(lift.getByRole('slider', { name: 'Lift Upright' })).toBeEnabled();

  expect(await slices(page)).toEqual(before);
  await moved(page).getByRole('button', { name: 'Back in place' }).click();
  await expect(moved(page)).toHaveCount(0);
  expect(await middles(page)).toEqual(stood);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('arms that do not meet are named with what is missing, and meet again with one spot for both parts', async ({ page }) => {
  const { errors } = await openWishbones(page);
  const row = project(page).locator('[data-layout-parameter="upper_arm"]');
  await row.getByRole('button').click();
  const length = project(page).locator('.layout').getByRole('group', { name: 'upper_arm', exact: true });
  await length.getByLabel('Value', { exact: true }).fill('52 mm');
  await length.getByRole('button', { name: 'Apply' }).click();
  const missing = joints(page).getByRole('status').filter({ hasText: 'do not meet' });
  await expect(missing).toHaveText(/^lower_arm, upper_arm, Upright do not meet: at upper_out 2 mm are missing/);
  await expect(joints(page).locator('[data-lift]')).toHaveCount(0);

  // The arm's own end said where it is. Without that the joint is where the upright has it.
  await joint(page, 'upper_out').getByRole('button').first().click();
  const card = form(page, 'upper_out');
  await expect(card.getByLabel('On that part')).toHaveValue('skeleton.upper_end');
  await card.getByLabel('On that part').selectOption({ label: 'the same spot' });
  await card.getByRole('button', { name: 'Apply' }).click();
  await expect(missing).toHaveCount(0);
  await expect(joints(page).locator('[data-lift]')).toBeVisible();
  expect((await slices(page)).joints.find(({ joint: name }) => name === 'upper_out')?.input).toEqual({
    kind: 'ball',
    moves: 'upright',
    on: 'upper_arm',
    at: { skeleton: 'upper_ball' },
    tilt_deg: 45,
  });
  expect(errors).toEqual([]);
});

test('parts that their joints bring together are drawn beside their places, and the view says so', async ({ page }) => {
  const { errors, outside } = await open(page);
  // The core turns both arms a little, so that they reach an upright that stands 2 mm too far out.
  await page.evaluate(() => {
    const mock = window.__acwMockCore!;
    const real = mock.invoke.bind(mock);
    mock.invoke = (async (command: string, args: { asked: [] }) => {
      if (command !== 'joint_positions') return real(command as 'joint_positions', args);
      const answer = await real('joint_positions', args);
      const upright = (await real('project_snapshot')).slices.places.find(({ place }) => place === 'upright')!.pose!;
      const [x, y, z] = upright.move_mm;
      return { ...answer, poses: { upright: { ...upright, move_mm: [x, y - 2, z] }, ...answer.poses } };
    }) as typeof mock.invoke;
  });
  await openProject(page, 'wishbones', '4');
  const note = page.getByRole('note').filter({ hasText: 'where their joints meet, a little beside their places' });
  await expect(note).toHaveCount(0);
  await page.keyboard.press('Control+2');
  await expect(note).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-moved', 'meet');
  await expectAt(page, 'upright', [70, 72, 25]);
  // Nothing is moved, so there is nothing to put back.
  await expect(moved(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  for (const at of [[70, 72, 50], [0, 0, 60]] as const) {
    const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint([...p]), at);
    await canvas(page).click({ position: { x: x!, y: y! } });
  }
  await expect(page.getByRole('region', { name: 'Measurements' })).toContainText('Measured where the parts stand, not where their joints bring them together.');
  await page.getByRole('button', { name: 'Select', exact: true }).click();

  await slider(page, 'roll').press('End');
  await expect(note).toHaveCount(0);
  await moved(page).getByRole('button', { name: 'Back in place' }).click();
  await expect(note).toBeVisible();
  await page.keyboard.press('Control+1');
  await expect(note).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the panel says how the wheel stands, and how that changes over its travel', async ({ page }) => {
  const { errors, outside } = await open(page);
  // The arms of the mock never lean the wheel: here it says they do, and that another part is a wheel that no loop lifts.
  await page.evaluate(() => {
    const mock = window.__acwMockCore!;
    const real = mock.invoke.bind(mock);
    const angles = (up_mm: number) => ({ camber_deg: -up_mm / 10, toe_deg: 0.5, caster_deg: 5, kingpin_deg: 8 + up_mm / 10 });
    mock.invoke = (async (command: string, args: { asked: { up_mm?: number }[]; place: string }) => {
      const answer = await real(command as 'project_snapshot', args as never);
      if (command === 'joint_positions') return { ...answer, wheels: { chassis: angles(20), wheel: angles(args.asked.at(-1)?.up_mm ?? 0) } };
      if (command !== 'lift_travel') return answer;
      const { lowest, highest } = answer as unknown as { lowest: number; highest: number };
      return { ...answer, wheel: { place: 'wheel', at: [lowest, 0, highest].map((up_mm) => ({ up_mm, ...angles(up_mm) })) } };
    }) as unknown as typeof mock.invoke;
  });
  await openProject(page, 'wishbones', '4');
  await page.keyboard.press('Control+2');
  const stands = joints(page).getByRole('table', { name: 'How Wheel stands' });
  const row = (name: string) => stands.getByRole('row').filter({ has: page.getByRole('rowheader', { name, exact: true }) }).getByRole('cell');
  await expect(row('Camber')).toHaveText(['0.0°', '+1.7°', '', '-2.5°']);
  await expect(row('King pin')).toHaveText(['+8.0°', '+6.3°', '', '+10.5°']);
  await joints(page).getByRole('slider', { name: 'Lift Wheel' }).press('End');
  await expect(row('Camber')).toHaveText(['-2.5°', '+1.7°', '', '-2.5°']);
  await expect(row('Toe')).toHaveText(['+0.5°', '+0.5°', '', '+0.5°']);
  // The other wheel shows its angles once it is picked, below the one that is lifted.
  const other = joints(page).getByRole('table', { name: 'How Chassis stands' });
  const pick = async (place: string) => {
    await project(page).locator(`[data-place="${place}"]`).getByRole('button').first().click({ button: 'right' });
    await page.keyboard.press('Escape');
  };
  await expect(other).toHaveCount(0);
  await pick('chassis');
  await expect(other.locator('[data-angle="camber"] td')).toHaveText('-2.0°');
  await expect(stands).toBeVisible();
  await pick('wheel');
  await expect(other).toHaveCount(0);
  // The panel is narrow: nothing runs out of it, in German or in a wider font either.
  const over = (table: Locator) =>
    table.evaluate((el) => {
      el.style.letterSpacing = '0.4px';
      return el.getBoundingClientRect().right - el.parentElement!.getBoundingClientRect().right;
    });
  expect(await over(stands)).toBeLessThanOrEqual(0.5);
  await page.keyboard.press('Control+k');
  await page.getByRole('dialog').getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  const german = page.getByRole('table', { name: 'So steht Wheel' });
  await expect(german.getByRole('rowheader')).toHaveText(['Sturz', 'Spur', 'Nachlauf', 'Spreizung']);
  expect(await over(german)).toBeLessThanOrEqual(0.5);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a wheel on a king pin alone shows its angles without a travel', async ({ page }) => {
  const { errors } = await openSteered(page);
  const stands = joints(page).getByRole('table', { name: 'How Wheel stands' });
  await expect(stands.getByRole('columnheader')).toHaveText(['Now']);
  await slider(page, 'steer').press('End');
  await expect(stands.locator('[data-angle="toe"] td')).toHaveText('-30.0°');
  expect(errors).toEqual([]);
});

test('a shock gets shorter and longer in the view, as far as its stroke goes', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openProject(page, 'damped', '2');
  await page.keyboard.press('Control+2');
  const shock = joints(page).locator('[data-shock="shock_fl"]');
  await expect(shock).toContainText('80 mm to 110 mm');
  const length = slider(page, 'shock_fl');
  await expect(length).toHaveAttribute('aria-valuetext', '100 mm');
  await expect(moved(page)).toHaveCount(0);
  const reach = () => page.evaluate(() => window.__acwScene!.boxes().filter(({ key }) => key.startsWith('shock_fl')).flatMap(({ min, max }) => [min[0]!, max[0]!].map(Math.round)));
  expect(await reach()).toEqual([-30, 70]);

  // The far end goes with the rod, and the housing stays where it is.
  await length.press('Home');
  await expect(length).toHaveAttribute('aria-valuetext', '80 mm');
  await expect.poll(reach).toEqual([-30, 50]);
  await length.press('End');
  await expect(length).toHaveAttribute('aria-valuetext', '110 mm');
  await expect.poll(reach).toEqual([-30, 80]);
  await moved(page).getByRole('button', { name: 'Back in place' }).click();
  await expect.poll(reach).toEqual([-30, 70]);
  await expect(length).toHaveAttribute('aria-valuetext', '100 mm');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});
