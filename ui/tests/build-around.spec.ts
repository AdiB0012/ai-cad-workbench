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
