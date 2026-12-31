import { expect, test, type Page } from '@playwright/test';
import type { Collision, NoRoom } from '../src/lib/core';
import { open } from './app';

// Components the car is built around (F-404, F-407): the rooms inside the
// body as spaces of the skeleton, what lies in the room a component keeps
// free, and a component that does not fit its space. The mocked core has no
// component that stands by itself, so the test says what the core found.

const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const assembly = (page: Page) => page.getByRole('region', { name: 'Assembly', exact: true });
const rowOf = (page: Page, check: string) => assembly(page).locator(`li[data-check=${check}]`);
const card = (page: Page) => page.getByRole('group', { name: 'Collision', exact: true });

const side = (place: string, item: string | null = null, faces: string[] = []) => ({ place, part: place, item, body: item === null ? 'main' : null, faces });
const IN_THE_WAY: Collision = {
  a: side('motor_mount', 'screws[s1]'),
  b: side('engine_cover', null, ['shell.side[south]']),
  kind: 'keep_out',
  zone: 'connector',
  number: 0,
  volume_mm3: 240,
  size_mm: [12, 10, 2],
  deep_mm: 2,
  at_mm: [-100, 0, 60],
  shape: null,
};
const TOO_LONG: NoRoom = {
  place: 'battery_tray',
  part: 'battery_tray',
  space: 'battery_bay',
  zone: null,
  sticks_out: true,
  out_mm: [[9.5, 9.5], [0, 0], [0, 0]],
  too_long: [{ axis: 0, needs_mm: 139, has_mm: 120 }],
  move_mm: null,
  fits_turned: false,
};

async function openCar(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/buggy'));
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText('buggy');
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '15');
  return opened;
}

test('a space for the battery is added by its two corners and stands in the list (F-407)', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await project(page).getByRole('button', { name: 'Add a plane, axis, point or space…' }).click();
  const form = project(page).getByRole('group', { name: 'New in the skeleton' });
  await form.getByLabel('Name').fill('battery_bay');
  await form.getByLabel('Kind').selectOption('Space');
  for (const [field, value] of [['From X', '-60'], ['From Y', '-25'], ['From Z', '4'], ['To X', 'wheelbase / 2 - 100'], ['To Y', '25'], ['To Z', '24']] as const) {
    await form.getByLabel(field).fill(value);
  }
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(project(page).locator('li[data-element=battery_bay]')).toContainText('battery_bay');
  await expect(project(page).locator('li[data-element=battery_bay]')).toContainText('space');
  const [call] = await page.evaluate(() => window.__acwMockCore!.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: unknown }));
  expect(call).toMatchObject({
    tool: 'set_skeleton',
    input: { name: 'battery_bay', space: { from_mm: [-60, -25, 4], to_mm: [{ expr: 'wheelbase / 2 - 100' }, 25, 24] } },
  });
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a component without room and a part in its way say by how much, and Show marks the spot', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await page.evaluate((found) => window.__acwMockCore!.roomless(found), { findings: [IN_THE_WAY], no_room: [TOO_LONG] });
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Interference', exact: true }).click();
  await expect(rowOf(page, 'collisions')).toHaveText(/1 component without enough room\. 1 thing in a space to keep free\./);
  await expect(rowOf(page, 'collisions')).toHaveAttribute('data-status', 'fail');
  await expect(rowOf(page, 'no_room')).toHaveText(/19\.00 mm too long\s*Battery tray needs 139\.00 mm along X, and battery_bay has 120\.00 mm\.\s*Change…\s*Fail/);
  await expect(rowOf(page, 'collision')).toHaveText(
    /In the space for a connector\s*Engine cover \(shell\.side\[south\]\) is in the space that Screws s1 in Motor mount keeps free, 2\.00 mm deep\s*Show\s*Warning/,
  );

  await rowOf(page, 'collision').getByRole('button', { name: 'Show' }).click();
  await expect(card(page)).toContainText('Engine cover is in the space that Screws s1 in Motor mount keeps free for a connector, 2.00 mm deep.');
  await expect(card(page)).toHaveAttribute('data-kind', 'close');
  // The screws and the cover stand out, and the other bodies are faint.
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,0,0');

  // Its place can be changed right there.
  await rowOf(page, 'no_room').getByRole('button', { name: 'Change…' }).click();
  await expect(project(page).getByRole('group', { name: 'Battery tray' })).toBeVisible();
  // In the other modes the row stands only while something is in the way.
  await mode(page, 'Design').click();
  await expect(rowOf(page, 'collisions')).toBeVisible();
  await page.evaluate(() => window.__acwMockCore!.roomless({ findings: [], no_room: [] }));
  await expect(rowOf(page, 'collisions')).toBeHidden();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the plan card shows each component at its place and the room for it, keeps them through an edit, and says what does not hold', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const input = {
      summary: 'A floor for my motor and battery',
      components: [
        { part: 'motor', component: 'hobbywing-quicrun-3652sl-g2', at_mm: [{ expr: 'motor_x' }, 0, 22], turn_deg: [0, 90, 0], held_by: 'floor' },
        { part: 'battery', component: 'user-short-pack', space: 'battery_bay' },
      ],
      spaces: [{ name: 'battery_bay', from_mm: [-60, -25, 4], to_mm: [80, 25, 34] }],
      steps: ['Put the motor and the battery in place', 'Draw the floor'],
      assertions: [
        { id: 'apart', kind: 'no_collisions' },
        { id: 'prints', kind: 'checks_pass', part: 'floor' },
      ],
    };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
    core?.scriptReply({
      pieces: ['Built.'],
      verdict: {
        checks: [
          { id: 'apart', status: 'passed', measured_mm: null, detail: null },
          { id: 'spaces.battery_bay', status: 'passed', measured_mm: null, detail: null },
          { id: 'layout.motor', status: 'passed', measured_mm: null, detail: null },
          { id: 'layout.battery', status: 'warned', measured_mm: null, detail: 'it is turned another way than in the plan' },
          { id: 'components.motor', status: 'passed', measured_mm: null, detail: null },
          { id: 'assembly.spaces', status: 'warned', measured_mm: null, detail: 'the battery is 9 mm too long' },
        ],
      },
    });
  });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('tab', { name: 'Assistant' }).click();
  const box = assistant.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Build a floor for my motor and my battery.');
  await box.press('Enter');
  const plan = assistant.getByRole('region', { name: 'Plan from the assistant' });
  const around = plan.getByRole('list', { name: 'Built around' }).getByRole('listitem');
  const rooms = plan.getByRole('list', { name: 'Room kept for them' }).getByRole('listitem');
  await expect(around).toHaveText([
    /Not measured yet\s*Motor: Hobbywing QuicRun 3652SL G2.*\s*at X \/ Y \/ Z motor_x \/ 0 \/ 22 mm, turned about X \/ Y \/ Z by 0 \/ 90 \/ 0°, screwed to Floor\s*$/,
    /Not measured yet\s*Battery: user-short-pack\s*in battery_bay, in the middle of its floor\s*$/,
  ]);
  await expect(rooms).toHaveText([/battery_bay\s*X \/ Y \/ Z from -60 \/ -25 \/ 4 to 80 \/ 25 \/ 34 mm\s*$/]);

  // An edit of something else leaves them in the plan.
  await plan.getByRole('button', { name: 'Edit' }).click();
  await expect(plan.getByRole('group', { name: /^(Motor|Battery):/ })).toHaveCount(2);
  await plan.getByRole('button', { name: 'Remove check prints' }).click();
  await plan.getByRole('button', { name: 'Approve and build' }).click();
  const approved = await page.evaluate(
    () => window.__acwMockCore!.calls.filter((c) => c.command === 'chat_approve').map((c) => c.args as { edited: { components: unknown[]; spaces: unknown[]; assertions: unknown[] } })[0]?.edited,
  );
  expect(approved?.assertions).toHaveLength(1);
  expect(approved?.components).toHaveLength(2);
  expect(approved?.spaces).toHaveLength(1);

  await expect(around).toHaveText([/^\s*✓/, /Warning\s*Battery: user-short-pack.*it is turned another way than in the plan\s*$/s]);
  await expect(plan.getByRole('list', { name: 'Done when' }).getByRole('listitem')).toHaveText([
    /Holds\s*No two placed parts run into each other/,
    /Holds\s*Motor: the mount fits it/,
    /Warning\s*Every component fits its space\s*the battery is 9 mm too long/,
  ]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the user moves a component on the plan card, and a place that does not fit cannot be approved (F-204, F-407)', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await page.evaluate(() => {
    const input = {
      parameters: [
        { name: 'floor_t', value: '4 mm' },
        { name: 'bay_l', value: '150 mm' },
      ],
      components: [
        { part: 'battery', component: 'gens-ace-redline-2s-5000', space: 'battery_bay' },
        { part: 'shock', component: 'rc4wd-king-dual-spring-110', at_mm: [200, 0, 40], length_mm: 90 },
      ],
      spaces: [{ name: 'battery_bay', from_mm: [0, -25, { expr: 'floor_t' }], to_mm: [{ expr: 'bay_l' }, 25, 34] }],
      steps: ['Put the battery in place', 'Draw the floor'],
      assertions: [
        { id: 'apart', kind: 'no_collisions' },
        { id: 'long', kind: 'size', part: 'floor', axis: 'X', min_mm: 150, max_mm: 160 },
      ],
    };
    window.__acwMockCore?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
    // The worker fails while the assistant's own plan is tried.
    window.__acwMockCore?.planTried({ collisions: [], no_room: [], not_compared: [{ places: ['battery'], message: 'the worker died' }] });
  });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('tab', { name: 'Assistant' }).click();
  const box = assistant.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Build a floor for my battery.');
  await box.press('Enter');
  const plan = assistant.getByRole('region', { name: 'Plan from the assistant' });
  const tried = plan.getByTestId('plan-tried');
  const approve = plan.getByRole('button', { name: 'Approve and build' });
  // The card says so before any edit too, and only what speaks against the plan.
  await expect(tried).toContainText('Not compared Battery: the worker died');
  await page.evaluate(() => window.__acwMockCore!.planTried({ collisions: [], no_room: [], not_compared: [] }));
  await expect(plan).toContainText('at X / Y / Z 200 / 0 / 40 mm, 90 mm long');
  await plan.getByRole('button', { name: 'Edit' }).click();
  await expect(tried).toHaveText('At their real size they go together like this.');
  await expect(approve).toBeEnabled();
  // Only the shock has a length to set (ACW-244).
  await expect(plan.getByLabel('Length', { exact: true })).toHaveCount(1);
  await plan.getByRole('group', { name: /^Shock:/ }).getByLabel('Length', { exact: true }).fill('85');

  // The core answers each change with the component at its real size.
  await page.evaluate((found) => window.__acwMockCore!.planTried(found), { collisions: [], no_room: [{ ...TOO_LONG, place: 'battery', part: 'battery' }], not_compared: [] });
  const room = plan.getByRole('group', { name: 'Room: battery_bay' });
  await room.getByLabel('To X').fill('120');
  await expect(tried).toContainText('Battery needs 139.00 mm along X, and battery_bay has 120.00 mm.');
  await expect(approve).toBeDisabled();
  await expect(approve).toHaveAttribute('title', /./);
  await page.evaluate(() => window.__acwMockCore!.planTried({ collisions: [], no_room: [], not_compared: [] }));
  // A field that is empty is no misfit, and the old answer goes.
  await room.getByLabel('To X').fill('');
  await expect(tried).toHaveText('Fill in every field of the places first.');
  await expect(approve).toHaveAttribute('title', /Fill in every field/);
  await room.getByLabel('To X').fill('160');
  await expect(tried).toHaveText('At their real size they go together like this.');
  // A limit that is taken out of a check says nothing about the places, and neither does a new step.
  await plan.getByLabel('Maximum in mm for long').fill('');
  await plan.getByRole('button', { name: 'Add step' }).click();
  await expect(tried).toHaveAttribute('data-current', 'true');
  await expect(approve).toBeDisabled();
  await expect(approve).not.toHaveAttribute('title', /go together/);
  await plan.getByRole('textbox', { name: 'Step 3' }).fill('Check it all');
  await expect(approve).toBeEnabled();
  // What the worker could not compare is said, and holds nothing up.
  await page.evaluate(() => window.__acwMockCore!.planTried({ collisions: [], no_room: [], not_compared: [{ places: ['battery'], message: 'the worker died' }] }));
  await plan.getByRole('group', { name: /^Battery:/ }).getByLabel('Turn Z').fill('180');
  await expect(tried).toContainText('No overlap found, but not every pair could be compared');
  await expect(tried).toContainText('Not compared Battery: the worker died');
  await expect(approve).toBeEnabled();
  // A size that is taken out leaves its number where it was used.
  await plan.getByRole('button', { name: 'Take out floor_t' }).click();
  await expect(room.getByLabel('From Z')).toHaveValue('4 mm');
  await expect(tried).toHaveAttribute('data-current', 'true');
  await approve.click();
  const approved = await page.evaluate(
    () => window.__acwMockCore!.calls.filter((c) => c.command === 'chat_approve').map((c) => c.args as { edited: Record<string, unknown> })[0]?.edited,
  );
  expect(approved).toMatchObject({
    parameters: [{ name: 'bay_l', value: '150 mm' }],
    components: [
      { part: 'battery', component: 'gens-ace-redline-2s-5000', space: 'battery_bay', turn_deg: [0, 0, 180] },
      { part: 'shock', component: 'rc4wd-king-dual-spring-110', at_mm: [200, 0, 40], length_mm: 85 },
    ],
    spaces: [{ name: 'battery_bay', from_mm: [0, -25, { expr: '4 mm' }], to_mm: [160, 25, 34] }],
  });
  expect(approved!.assertions).toContainEqual({ id: 'long', kind: 'size', part: 'floor', axis: 'X', min_mm: 150 });
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a component comes from the library to its place by hand, and a hole in the plate below goes by it (F-404)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder('/projects/gearbox');
  });
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  const edits = () =>
    page.evaluate(() => window.__acwMockCore!.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: Record<string, unknown> }));

  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  const library = page.getByRole('dialog', { name: 'Component library' });
  await library.getByRole('button', { name: /3652SL/ }).click();
  await library.getByRole('button', { name: 'Build around it…' }).click();
  await expect(library).toHaveCount(0);
  const form = project(page).getByRole('group', { name: 'New place' });
  await expect(form.getByLabel('Part', { exact: true }).locator('option:checked')).toHaveText(/3652SL/);
  await expect(form.getByLabel('Place name')).toHaveValue('motor');

  // Nothing to stand on yet: the first plane is made on the way, and the form comes back with the motor.
  await form.getByRole('button', { name: 'Add a plane, axis, point or space…' }).click();
  const element = project(page).getByRole('group', { name: 'New in the skeleton' });
  await element.getByLabel('Name').fill('deck');
  await element.getByLabel('Kind').selectOption('Plane');
  await element.getByRole('button', { name: 'Apply' }).click();
  await expect(form.getByLabel('Part', { exact: true }).locator('option:checked')).toHaveText(/3652SL/);
  // It has no face that a rebuild made.
  await expect(form.getByLabel('Held by').locator('option')).toHaveText(['its mounting face', 'its axis X', 'its axis Y', 'its axis Z']);
  await form.getByLabel('Offset X').fill('30');
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(form).toHaveCount(0);
  expect((await edits()).at(-1)).toMatchObject({
    tool: 'place_part',
    input: { part: 'motor', component: 'hobbywing-quicrun-3652sl-g2', on: { skeleton: 'deck' }, offset_mm: [30, 0, 0] },
  });
  await expect(project(page).locator('li[data-place=motor]')).toBeVisible();

  // The plate stands there too, so its holes can go where the motor has its own.
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Place', exact: true }).click();
  await form.getByLabel('Part', { exact: true }).selectOption('Motor mount');
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(form).toHaveCount(0);
  await mode(page, 'Design').click();
  const top = await page.evaluate(() => window.__acwScene?.screenPoint([55, 0, 4]));
  await canvas(page).click({ position: { x: top![0], y: top![1] } });
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Hole', exact: true }).click();
  const hole = page.getByRole('dialog', { name: 'Hole', exact: true });
  await hole.getByLabel('Where the holes go').selectOption('Mounting holes of Motor');
  await expect(hole).toContainText('6 × M3, up to 5.5 mm deep');
  await hole.getByLabel('Kind').selectOption('Clearance for a screw');
  // The holes say which screw they take.
  await expect(hole.getByLabel('Size, such as M3')).toHaveValue('M3');
  await hole.getByRole('button', { name: 'Add' }).click();
  await expect(hole).toHaveCount(0);
  expect((await edits()).at(-1)).toMatchObject({ tool: 'add_hole', input: { part: 'motor_mount', at: { component: 'motor', item: 'mount.holes' } } });
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a shock stands at the length its place needs, and each of its eyes gets a hole of its own (ACW-244)', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder('/projects/gearbox');
  });
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  const edits = () =>
    page.evaluate(() => window.__acwMockCore!.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: Record<string, unknown> }));

  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  const library = page.getByRole('dialog', { name: 'Component library' });
  await library.getByRole('button', { name: /King Off-Road/ }).click();
  await library.getByRole('button', { name: 'Build around it…' }).click();
  const form = project(page).getByRole('group', { name: 'New place' });
  await form.getByRole('button', { name: 'Add a plane, axis, point or space…' }).click();
  const element = project(page).getByRole('group', { name: 'New in the skeleton' });
  await element.getByLabel('Name').fill('deck');
  await element.getByLabel('Kind').selectOption('Plane');
  await element.getByRole('button', { name: 'Apply' }).click();

  // The form says how long it can be, and takes the length of this place.
  const length = form.getByLabel('Length');
  await expect(length).toHaveValue('');
  await expect(form).toContainText('75 to 110 mm');
  await length.fill('90');
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(form).toHaveCount(0);
  expect((await edits()).at(-1)).toMatchObject({ tool: 'place_part', input: { component: 'rc4wd-king-dual-spring-110', length_mm: 90 } });

  // The next time it is opened it shows what the place has.
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Place', exact: true }).click();
  await form.getByLabel('Part', { exact: true }).selectOption('Motor mount');
  await expect(form.getByLabel('Length')).toHaveCount(0);
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(form).toHaveCount(0);

  await mode(page, 'Design').click();
  const top = await page.evaluate(() => window.__acwScene?.screenPoint([55, 0, 4]));
  await canvas(page).click({ position: { x: top![0], y: top![1] } });
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Hole', exact: true }).click();
  const hole = page.getByRole('dialog', { name: 'Hole', exact: true });
  const where = hole.getByLabel('Where the holes go');
  const offered = await where.locator('option').allTextContents();
  expect(offered.filter((text) => text.includes('Shock'))).toHaveLength(2);
  await where.selectOption(offered.filter((text) => text.includes('Shock'))[1]!);
  await hole.getByLabel('Kind').selectOption('Clearance for a screw');
  // The holes say which screw they take.
  await expect(hole.getByLabel('Size, such as M3')).toHaveValue('M3');
  await hole.getByRole('button', { name: 'Add' }).click();
  await expect(hole).toHaveCount(0);
  expect((await edits()).at(-1)).toMatchObject({ tool: 'add_hole', input: { part: 'motor_mount', at: { component: 'shock', item: 'm2' } } });
  expect(errors).toEqual([]);
});
