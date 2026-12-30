import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// A part that is too big for the printer prints in pieces (F-803, AC-08;
// docs/architecture.md, "Split parts"): split with one click on the finding
// or in Print prep, shown whole or in pieces, exported piece by piece and put
// together again. In the mocked project `gearbox` the motor mount is made
// 486 mm long, which a P1S takes in two pieces. The real core is asked in
// crates/acw-app/tests/split_parts.rs.

const panel = (page: Page, name = 'Project') => page.getByRole('complementary', { name, exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const row = (page: Page, id: string) => panel(page).locator(`li[data-part="${id}"]`);
const checks = (page: Page, id: string) => page.locator(`section.part[data-part="${id}"]`);
const extent = (page: Page) => page.evaluate(() => window.__acwScene?.extent('x')?.map(Math.round));
/** Where the camera stands, as far as two points on the screen tell. */
const camera = (page: Page) => page.evaluate(() => ([[0, 0, 0], [50, 50, 50]] as const).map((at) => window.__acwScene?.screenPoint([...at]).map(Math.round)));
const sent = (page: Page) => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: unknown; label: string }).at(-1));

async function lengthen(page: Page, length_mm: number) {
  const error = await page.evaluate(async (length_mm) => {
    const core = window.__acwMockCore!;
    const { project } = (await core.invoke('project_snapshot')).slices;
    const input = { part: 'motor_mount', id: 'outline', set: { entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm, width_mm: 40 } }] } };
    const { result } = await core.invoke('edit_call', { tool: 'set_feature', input, label: 'Lengthen', based_on: project!.revision } as never);
    return result.error;
  }, length_mm);
  expect(error).toBeNull();
}

/** The gearbox with a motor mount of 486 mm, and the Checks tab open. */
async function start(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(row(page, 'motor_mount')).toBeVisible();
  await lengthen(page, 486);
  await expect(checks(page, 'motor_mount')).toContainText('Too big for the printer');
  return opened;
}

const splitOnFinding = (page: Page) => checks(page, 'motor_mount').getByRole('button', { name: 'Split into pieces' }).click();

test('a part that is too big is split with one click on the finding, and back in one step (F-803, AC-08)', async ({ page }) => {
  const { errors, outside } = await start(page);
  await row(page, 'motor_mount').getByRole('button', { name: 'Motor mount', exact: true }).click();
  const before = Number(await canvas(page).getAttribute('data-bodies'));
  await splitOnFinding(page);
  expect(await sent(page)).toMatchObject({ tool: 'split_part', input: { part: 'motor_mount' }, label: 'Split Motor mount into pieces' });

  // The pieces and the pin stand below the part, and the count stays that of the parts.
  await expect(panel(page).locator('li.piece .part')).toHaveText([/^Motor mount 1/, /^Motor mount 2/, /^Motor mount pin 1-2/]);
  await expect(panel(page).locator('li[data-part]')).toHaveCount(5);
  await expect(panel(page).getByRole('button', { name: /^Parts/ })).toContainText('2');
  const details = row(page, 'motor_mount').getByRole('group');
  const said = details.getByRole('status').first();
  await expect(said).toContainText('It prints in 2 pieces now.');
  await expect(said).toContainText('Motor mount 1 and Motor mount 2: Alignment pins (×2)');
  // The pin stands in the list below, so only the other places name it.
  await expect(said).not.toContainText('To print as well');
  await expect(checks(page, 'motor_mount')).toContainText('To print as well: 2 × Motor mount pin 1-2.');

  // Each piece has checks of its own, and the part says so.
  await expect(checks(page, 'motor_mount')).toContainText('It prints in pieces, and each piece is checked by itself.');
  await expect(checks(page, 'motor_mount_2')).toContainText('Bambu Lab P1S');
  await expect(checks(page, 'motor_mount_2').locator('[data-check="build_volume"]')).toHaveAttribute('data-status', 'pass');

  // The view shows the two pieces in place of the part, over the same 486 mm.
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(before + 1));
  const [low, high] = (await extent(page))!;
  expect(high! - low!).toBeGreaterThanOrEqual(486);
  const show = details.getByRole('button', { name: 'Show the pieces' });
  await expect(show).toHaveAttribute('aria-pressed', 'true');
  await show.click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(before));
  await expect(page.getByRole('main')).not.toContainText('hidden');
  // Splitting it anew shows the pieces, also where the cuts stay the same.
  await details.getByRole('button', { name: 'Split anew' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(before + 1));
  await show.click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(before));

  // A piece leads to the part it is cut from, and a change there reaches it.
  await row(page, 'motor_mount_2').getByRole('button', { name: 'Motor mount 2', exact: true }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(before + 1));
  await expect(panel(page)).toContainText('Motor mount 2 is cut from Motor mount and follows it.');
  await expect(row(page, 'motor_mount_2').getByRole('button', { name: 'Piece 2 of Motor mount' })).toBeVisible();
  await row(page, 'motor_mount_2').getByRole('button', { name: 'Piece 2 of Motor mount' }).click();
  await expect(row(page, 'motor_mount')).toHaveClass(/opened/);

  const undo = page.getByRole('banner').getByRole('button', { name: 'Undo' });
  await undo.click();
  await expect(panel(page).locator('li.piece')).toHaveCount(3);
  await undo.click();
  await expect(panel(page).locator('li.piece')).toHaveCount(0);
  await expect(checks(page, 'motor_mount')).toContainText('Too big for the printer');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('Print prep splits the part on the plate and lists its pieces in its place (F-803)', async ({ page }) => {
  await start(page);
  await page.keyboard.press('Control+3');
  const split = page.locator('[data-action="prep.split"]');
  await panel(page).locator('[data-action="prep.part.spur_gear"]').click();
  await expect(split).toBeDisabled();
  await panel(page).locator('[data-action="prep.part.motor_mount"]').click();
  await expect(split).toBeEnabled();
  await split.click();
  await expect(panel(page).locator('[data-action="prep.part.motor_mount"]')).toHaveCount(0);
  const first = panel(page).locator('[data-prep-part="motor_mount_1"]');
  await expect(first).toContainText('It prints in 2 pieces now.');
  await expect(first.locator('button').first()).toHaveAttribute('aria-pressed', 'true');
  await expect(split).toBeDisabled();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  // A slicer file holds one piece.
  await page.locator('[data-action="export.slicer.motor_mount_1"]').first().click();
  await expect(first).toContainText(/Saved exports\/Motor mount 1-.*print\.3mf/);
});

test('the pieces are cut anew once one is too big, and a refusal says why (F-803, F-804)', async ({ page }) => {
  await start(page);
  await splitOnFinding(page);
  await expect(checks(page, 'motor_mount_1')).toBeVisible();
  await lengthen(page, 600);
  // The cut stays where it was, so the piece behind it grew.
  await expect(checks(page, 'motor_mount_2')).toContainText('Too big for the printer');
  const before = await camera(page);
  await checks(page, 'motor_mount_2').getByRole('button', { name: 'Split anew' }).click();
  await expect(panel(page).locator('li.piece')).toHaveCount(5);
  await expect(checks(page, 'motor_mount_3').locator('[data-check="build_volume"]')).toHaveAttribute('data-status', 'pass');
  // The third piece is new and fills the room of the part, so the view stays.
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  expect(await camera(page)).toEqual(before);

  // Shortened again, the part fits whole, and the app says so where it was asked.
  await lengthen(page, 60);
  await row(page, 'motor_mount').getByRole('button', { name: 'Motor mount', exact: true }).click();
  const details = row(page, 'motor_mount').getByRole('group');
  await details.getByRole('button', { name: 'Split anew' }).click();
  await expect(details.getByRole('status')).toContainText('It fits the printer in one piece');
  await details.getByRole('button', { name: 'Print in one piece' }).click();
  await expect(panel(page).locator('li.piece')).toHaveCount(0);
  await expect(details.getByRole('status')).toContainText('It prints in one piece again.');
});

test('in Assemble mode the whole part stands for its pieces (F-803, F-111)', async ({ page }) => {
  await start(page);
  await splitOnFinding(page);
  await expect(row(page, 'motor_mount_1')).toBeVisible();
  await page.keyboard.press('Control+2');
  await expect(panel(page).locator('[data-unplaced="motor_mount"]')).toBeVisible();
  await expect(panel(page).locator('[data-unplaced^="motor_mount_"]')).toHaveCount(0);
  const [low, high] = (await extent(page))!;
  expect(high! - low!).toBeGreaterThanOrEqual(486);
});
