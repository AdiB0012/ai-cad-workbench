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
  await expect(around).toHaveCount(2);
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
