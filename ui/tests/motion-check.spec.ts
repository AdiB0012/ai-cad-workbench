import { expect, test, type Page } from '@playwright/test';
import type { OnTheWay } from '../src/lib/core';
import { open } from './app';

// What the parts meet while the joints move (F-113): the rows of the Checks
// tab, Show, which moves the car to where two parts touch, and the button that
// moves a joint back and forth. The mocked core has no shapes to move, so the
// test says what it found in its project `steered`.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const assembly = (page: Page) => page.getByRole('region', { name: 'Assembly', exact: true });
const rowOf = (page: Page, check: string) => assembly(page).locator(`li[data-check=${check}]`);
const card = (page: Page) => page.getByRole('group', { name: 'On the way', exact: true });
const moved = (page: Page) => page.getByRole('group', { name: 'Joints moved in the view' });
const slider = (page: Page, name: string) => project(page).getByRole('slider', { name: `Move ${name}` });
const play = (page: Page, name: string) => project(page).getByRole('button', { name: `Move ${name} back and forth` });
const pause = (page: Page, name: string) => project(page).getByRole('button', { name: `Stop moving ${name}` });
/** What the core tells the window, without the projects opened before: the picture of one is taken when the window has time. */
const slices = (page: Page) =>
  page.evaluate(async () => {
    const { recent: _, ...rest } = (await window.__acwMockCore!.invoke('project_snapshot')).slices;
    return rest;
  });

const side = (place: string) => ({ place, part: place, item: null, body: 'main', faces: [] });
const HIT: OnTheWay = {
  kind: 'hit',
  a: { ...side('wheel'), faces: ['body.side'] },
  b: side('chassis'),
  asked: [{ joint: 'bump', position: [-4] }, { joint: 'steer', position: [22.5] }],
  at_mm: [40, 40, 6],
};
const NEAR: OnTheWay = { kind: 'close', a: side('upright'), b: side('chassis'), asked: [{ joint: 'steer', position: [-30] }], gap_mm: 1.5, from_mm: [80, 41.5, 12], to_mm: [80, 40, 6] };

const found = (page: Page, what: { findings?: OnTheWay[]; nearest?: OnTheWay | null; not_compared?: { places: string[]; message: string }[] }) =>
  page.evaluate((all) => window.__acwMockCore!.onTheWay(all), what);

async function openCorner(page: Page, name = 'steered', bodies = '4') {
  const opened = await open(page);
  await page.evaluate((folder) => window.__acwMockCore?.pickFolder(folder), `/projects/${name}`);
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText(name);
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', bodies);
  return opened;
}
/** Where the middle of `part` is drawn. */
const middle = (page: Page, part: string) =>
  page.evaluate((name) => {
    const { min, max } = window.__acwScene!.boxes().find(({ key }) => key.startsWith(`${name}|`))!;
    return min.map((low, i) => (low + max[i]!) / 2);
  }, part);

test('Show moves the car to where two parts first touch, and Done puts it back', async ({ page }) => {
  const { errors, outside } = await openCorner(page);
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Interference', exact: true }).click();
  await expect(rowOf(page, 'ways')).toHaveText(/Motion\s*Nothing runs into each other while the joints move\s*Pass/);
  await found(page, { findings: [HIT], nearest: NEAR });
  await expect(rowOf(page, 'ways')).toHaveText(/Motion\s*1 collision while the joints move\.\s*Fail/);
  await expect(rowOf(page, 'way')).toHaveText(/Collision on the way\s*Wheel \(body\.side\) and Chassis, with bump at -4 mm and steer at 22\.5°\s*Show\s*Fail/);
  await expect(rowOf(page, 'nearest')).toHaveText(/Smallest gap 1\.50 mm\s*Upright and Chassis, with steer at -30°\s*Show\s*Pass/);

  const before = await slices(page);
  const stood = await middle(page, 'wheel');
  const show = rowOf(page, 'way').getByRole('button', { name: 'Show' });
  await show.click();
  await expect(show).toHaveAttribute('aria-pressed', 'true');
  await expect(card(page)).toContainText('Wheel and Chassis first touch with bump at -4 mm and steer at 22.5°.');
  // One card says it: the strip about moved joints would say it again.
  await expect(moved(page)).toHaveCount(0);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '22.5°');
  await expect(slider(page, 'bump')).toHaveAttribute('aria-valuetext', '-4 mm');
  const angle = (22.5 * Math.PI) / 180;
  await expect.poll(async () => (await middle(page, 'wheel')).map((x) => Math.round(x * 100) / 100)).toEqual([70 - 24 * Math.sin(angle), 70 + 24 * Math.cos(angle), 26].map((x) => Math.round(x * 100) / 100));
  // Both parts stand out, and the others are faint.
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,2,0,0');

  // The smallest gap takes its place, with a line across it.
  await rowOf(page, 'nearest').getByRole('button', { name: 'Show' }).click();
  await expect(card(page)).toContainText('Upright and Chassis are 1.50 mm apart with steer at -30°, and never nearer.');
  await expect(slider(page, 'bump')).toHaveAttribute('aria-valuetext', '0 mm');
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,2,0,0');
  await card(page).getByRole('button', { name: 'Done' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-clash');
  await expect(canvas(page)).not.toHaveAttribute('data-moved', /./);
  expect(await middle(page, 'wheel')).toEqual(stood);
  expect(await slices(page)).toEqual(before);

  // An edit moves where they touch: the car goes along. Then nothing touches, and the marking ends.
  await show.click();
  await found(page, { findings: [{ ...HIT, asked: [HIT.asked[0]!, { joint: 'steer', position: [27] }] }], nearest: NEAR });
  await expect(card(page)).toContainText('steer at 27°');
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '27°');
  await found(page, { nearest: NEAR });
  await expect(card(page)).toHaveCount(0);
  await expect(rowOf(page, 'way')).toHaveCount(0);
  await expect(rowOf(page, 'ways')).toHaveAttribute('data-status', 'pass');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a finding is listed in every mode, what could not be moved is named, and a project without joints says that nothing was moved', async ({ page }) => {
  await openCorner(page);
  await found(page, { findings: [HIT], not_compared: [{ places: ['arm'], message: 'its shape is not known' }] });
  await expect(rowOf(page, 'not_moved')).toHaveText(/Not moved\s*Arm: its shape is not known\s*Not checked/);
  await page.keyboard.press('Control+1');
  await expect(rowOf(page, 'way')).toHaveCount(0);
  await expect(rowOf(page, 'ways')).toContainText('1 collision while the joints move.');
  await rowOf(page, 'ways').getByRole('button', { name: 'Show…' }).click();
  await expect(mode(page, 'Assemble')).toHaveAttribute('aria-pressed', 'true');
  await expect(rowOf(page, 'way')).toHaveCount(1);

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/buggy'));
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText('buggy');
  await expect(rowOf(page, 'collisions')).toHaveCount(1);
  await expect(rowOf(page, 'ways')).toHaveText(/Motion\s*No joint moves a part yet, so nothing was moved\s*Add a joint…\s*Not checked/);
  await rowOf(page, 'ways').getByRole('button', { name: 'Add a joint…' }).click();
  await expect(project(page).getByRole('group', { name: 'New joint' })).toBeVisible();
  await page.keyboard.press('Control+1');
  await expect(rowOf(page, 'ways')).toHaveCount(0);
});

test('a joint goes back and forth by itself until it is stopped, and nothing is changed', async ({ page }) => {
  const { errors } = await openCorner(page);
  const before = await slices(page);
  const at = async () => Number.parseFloat((await slider(page, 'steer').getAttribute('aria-valuetext'))!);
  await play(page, 'steer').click();
  await expect(pause(page, 'steer')).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(at).toBeGreaterThan(10);
  await expect.poll(at, { timeout: 10_000 }).toBeLessThan(-10);
  await expect(moved(page)).toBeVisible();
  // The other joint keeps where it is, and starting it stops this one.
  await play(page, 'bump').click();
  await expect(play(page, 'steer')).toBeVisible();
  await expect(pause(page, 'bump')).toBeVisible();
  // A hand on a slider ends it.
  await slider(page, 'steer').press('End');
  await expect(play(page, 'bump')).toBeVisible();
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '30°');

  // So do Show, and the button that puts the parts back.
  await play(page, 'steer').click();
  await found(page, { findings: [HIT] });
  await rowOf(page, 'way').getByRole('button', { name: 'Show' }).click();
  await expect(play(page, 'steer')).toBeVisible();
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '22.5°');
  await card(page).getByRole('button', { name: 'Done' }).click();
  await play(page, 'steer').click();
  await moved(page).getByRole('button', { name: 'Back in place' }).click();
  await expect(play(page, 'steer')).toBeVisible();
  await expect(moved(page)).toHaveCount(0);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '0°');
  expect((await slices(page)).joints).toEqual(before.joints);
  await expect(page.getByRole('banner').getByRole('button', { name: 'Undo' })).toBeDisabled();
  expect(errors).toEqual([]);
});

test('a hand on a joint ends the finding that shows, and what is found next does not take the joint back', async ({ page }) => {
  const { errors } = await openCorner(page);
  await found(page, { findings: [HIT] });
  const show = rowOf(page, 'way').getByRole('button', { name: 'Show' });
  await show.click();
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '22.5°');
  await slider(page, 'steer').press('End');
  await expect(card(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-clash');
  // The core goes on and finds more, with the same finding in it.
  await found(page, { findings: [HIT], nearest: NEAR });
  await expect(rowOf(page, 'nearest')).toHaveCount(1);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '30°');
  await expect(card(page)).toHaveCount(0);

  await show.click();
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '22.5°');
  await play(page, 'bump').click();
  await expect(card(page)).toHaveCount(0);
  await found(page, { findings: [HIT] });
  await expect(rowOf(page, 'nearest')).toHaveCount(0);
  await expect(pause(page, 'bump')).toBeVisible();
  const bump = async () => Number.parseFloat((await slider(page, 'bump').getAttribute('aria-valuetext'))!);
  const first = await bump();
  await expect.poll(async () => Math.abs((await bump()) - first)).toBeGreaterThan(1);
  await expect(slider(page, 'steer')).toHaveAttribute('aria-valuetext', '22.5°');
  expect(errors).toEqual([]);
});

test('a linkage goes up and down as far as its joints let it, from the palette too', async ({ page }) => {
  const { errors } = await openCorner(page, 'wishbones', '5');
  const lift = project(page).getByRole('slider', { name: /Lift/ });
  const at = async () => Number.parseFloat((await lift.getAttribute('aria-valuetext'))!);
  await expect(play(page, 'Wheel')).toBeEnabled();
  await play(page, 'Wheel').click();
  await expect.poll(at).toBeGreaterThan(10);
  await expect.poll(at, { timeout: 10_000 }).toBeLessThan(-5);
  await pause(page, 'Wheel').click();
  const stopped = await at();
  await page.waitForTimeout(200);
  expect(Math.abs((await at()) - stopped)).toBeLessThan(1);
  // An arm of the loop has a wider range of its own than the loop lets it go: it turns back there.
  await moved(page).getByRole('button', { name: 'Back in place' }).click();
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox', { name: 'Command palette' }).fill('move lower_in back and forth');
  await page.keyboard.press('Enter');
  const arm = async () => Number.parseFloat((await slider(page, 'lower_in').getAttribute('aria-valuetext'))!);
  await expect.poll(arm).toBeGreaterThan(20);
  await expect.poll(arm, { timeout: 10_000 }).toBeLessThan(-10);
  await pause(page, 'lower_in').click();
  expect(errors).toEqual([]);
});
