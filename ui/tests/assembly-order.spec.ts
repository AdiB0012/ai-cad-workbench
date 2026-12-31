import { expect, test, type Page } from '@playwright/test';
import type { Unreachable } from '../src/lib/core';
import { open } from './app';

// What no key and no straight way reaches (F-112): the rows of the Checks tab
// and what Show marks in the 3D view. The mocked core has no shapes to take
// apart, so the test says what it found in its project `buggy`.

const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const assembly = (page: Page) => page.getByRole('region', { name: 'Assembly', exact: true });
const rowOf = (page: Page, check: string) => assembly(page).locator(`li[data-check=${check}]`);
const card = (page: Page) => page.getByRole('group', { name: 'Out of reach', exact: true });

const side = (place: string, item: string | null = null) => ({ place, part: place, item, body: item === null ? 'main' : null, faces: [] });
const SCREW: Unreachable = {
  kind: 'screw',
  what: side('motor_mount', 'screws[s1]'),
  by: [side('engine_cover')],
  way: null,
  tool: { from_mm: [-100, 0, 53], at_mm: [-100, 0, 85], free_mm: 32, needs_mm: 57.2 },
};
const COVER: Unreachable = { kind: 'part', what: { ...side('steering_rack'), body: null }, by: [side('chassis')], way: [0, 0, 1], tool: null };

const found = (page: Page, findings: Unreachable[]) => page.evaluate((all) => window.__acwMockCore!.unreachable(all), findings);

async function openCar(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/buggy'));
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText('buggy');
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '15');
  return opened;
}

test('a screw out of reach shows with the way of its key, until the parts go together again', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Interference', exact: true }).click();
  await expect(rowOf(page, 'order')).toHaveText(/Putting it together\s*A key reaches the screw\. Every part has a straight way in\.\s*Pass/);

  await found(page, [SCREW, COVER]);
  await expect(rowOf(page, 'order')).toHaveText(/1 screw out of reach\. 1 part without a way in\.\s*Warning/);
  await expect(rowOf(page, 'stuck')).toHaveText([
    /No key reaches this screw\s*Screws s1 in Motor mount: blocked by Engine cover after 32\.00 mm, and the key needs 57\.20 mm\s*Show\s*Warning/,
    /This part cannot be put in\s*Steering rack: blocked by Chassis, whichever straight line it takes\s*Show\s*Warning/,
  ]);

  const show = rowOf(page, 'stuck').first().getByRole('button', { name: 'Show' });
  await show.click();
  await expect(show).toHaveAttribute('aria-pressed', 'true');
  await expect(card(page)).toContainText('No key reaches this screw. Screws s1 in Motor mount: blocked by Engine cover');
  // The screws are solid, the cover over them is see-through, and the other bodies are faint.
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,0,0');
  await expect(canvas(page)).toHaveAttribute('data-clash-solid', '1');
  // The ring is where the key stops, at the top of what shows. Also in a low window the line over the view leaves it free.
  await show.click();
  await page.setViewportSize({ width: 1280, height: 640 });
  await show.click();
  await expect(card(page)).toBeVisible();
  const [ring, top] = [await page.evaluate((at) => window.__acwScene!.screenPoint(at)[1], SCREW.tool!.at_mm), (await canvas(page).boundingBox())!.y];
  const line = (await card(page).boundingBox())!;
  expect(top + ring - 22).toBeGreaterThan(line.y + line.height);
  // Another one takes its place, and a part needs no ring.
  await rowOf(page, 'stuck').nth(1).getByRole('button', { name: 'Show' }).click();
  await expect(card(page)).toContainText('This part cannot be put in');
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,0,0');

  // Once it is not stuck any more, there is nothing to show.
  await found(page, []);
  await expect(card(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-clash');
  await expect(rowOf(page, 'stuck')).toHaveCount(0);
  await expect(rowOf(page, 'order')).toHaveAttribute('data-status', 'pass');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the other modes say so only while something is stuck', async ({ page }) => {
  await openCar(page);
  await mode(page, 'Design').click();
  await expect(assembly(page)).toHaveCount(0);
  await found(page, [SCREW]);
  await page.getByRole('tab', { name: /Checks/ }).click();
  await expect(rowOf(page, 'order')).toHaveText(/1 screw out of reach\.\s*Show…\s*Warning/);
  await rowOf(page, 'order').getByRole('button', { name: 'Show…' }).click();
  await expect(rowOf(page, 'stuck')).toHaveCount(1);
});

test('while the parts are looked at, no row says that all is well', async ({ page }) => {
  await openCar(page);
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Interference', exact: true }).click();
  await page.evaluate(() => window.__acwMockCore!.comparing(3));
  await expect(rowOf(page, 'order')).toHaveText(/Looking how the parts go together…\s*Not checked/);
});
