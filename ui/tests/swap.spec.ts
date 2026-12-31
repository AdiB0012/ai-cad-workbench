import { expect, test, type Page } from '@playwright/test';
import type { ToolWarning } from '../src/lib/core';
import { open } from './app';

// One bought component in place of another (F-405, AC-07; docs/architecture.md,
// "Components to build around"): the others of its kind with what differs, what
// follows the new one, what no longer fits, and the assistant for the rest. The
// real kernel swaps ten of them in crates/acw-app/tests/component_swaps.rs.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const form = (page: Page, name = 'Swap a component') => page.getByRole('dialog', { name, exact: true });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);
const properties = (page: Page) => panel(page).getByRole('region', { name: 'Properties' });

const MOTOR = 'hobbywing-quicrun-3652sl-g2';
const MOTOR_NAME = 'Hobbywing QuicRun 3652SL G2 4000KV';
const MABUCHI = 'mabuchi-rs-540sh';
const TOO_LONG: ToolWarning = { code: 'SWAP_SCREW_LONG', part: 'motor_mount', feature: 'screws', mm: 0.5, message: 'the screws screws are 0.50 mm too long: they end on the ground of the threads of mabuchi-rs-540sh' };

const calls = (page: Page, command: string) =>
  page.evaluate((c) => window.__acwMockCore!.calls.filter((call) => call.command === c).map((call) => call.args as Record<string, unknown>), command);

/** Adds something to the motor mount behind the window. */
const edit = (page: Page, tool: string, input: object) =>
  page.evaluate(
    async ([name, what]) => {
      const core = window.__acwMockCore!;
      const { project } = (await core.invoke('project_snapshot')).slices;
      const { result } = await core.invoke('edit_call', { tool: name, input: { part: 'motor_mount', ...what }, label: name, based_on: project!.revision });
      if (!result.ok) throw new Error(result.error?.message);
    },
    [tool, input] as const,
  );

/** The gearbox with the motor on its mount and the holes for its screws, all made by hand. */
async function openMounted(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await edit(page, 'add_component', { id: 'motor', intent: 'It drives', component: MOTOR, on: { face: 'base.end' }, at_mm: [0, 0] });
  const screws = { id: 'screws', intent: 'For its screws', kind: 'clearance', size: 'M3', on: { face: 'base.end' }, at: { component: 'motor' }, depth_mm: 'through' };
  await edit(page, 'add_hole', screws);
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).first().click();
  await feature(page, 'motor_mount.motor').click();
  return opened;
}

test('another motor takes the place of one in one step, and its holes go along (F-405)', async ({ page }) => {
  const { errors, outside } = await openMounted(page);
  await properties(page).getByRole('button', { name: 'Swap for another…' }).click();
  const swap = form(page);
  await expect(swap).toContainText(`${MOTOR_NAME} in Motor mount.`);
  // The library has one other motor. The list says what it has otherwise before it is picked.
  const others = swap.getByRole('radiogroup', { name: 'Others of its kind' });
  await expect(others.getByRole('radio')).toHaveCount(1);
  await expect(others).toContainText('Mabuchi Motor RS-540SH');
  await expect(others).toContainText('Ø35.8 × 50 mm · 2 × M3, up to 5 mm deep · 160 g');
  await expect(swap.getByRole('button', { name: 'Swap', exact: true })).toBeDisabled();

  await others.getByRole('radio').check();
  const different = swap.getByLabel('What is different');
  await expect(different).toContainText('Ø36 × 52 mm');
  await expect(different).toContainText('Ø35.8 × 50 mm');
  await expect(different).toContainText('on a circle of 25.4 mm');
  await expect(different).toContainText('224 g');
  await expect(swap.getByLabel('What follows')).toContainText('Motor mount · Screws');
  await expect(swap.getByLabel('What follows')).toContainText('moves to the new holes');
  await expect(swap).toContainText('The app finds nothing that no longer fits.');
  await expect(swap.getByRole('button', { name: 'Swap and ask the assistant' })).toHaveCount(0);

  await swap.getByRole('button', { name: 'Swap', exact: true }).click();
  await expect(swap).toHaveCount(0);
  expect((await calls(page, 'edit_call')).at(-1)).toMatchObject({
    tool: 'set_feature',
    input: { part: 'motor_mount', id: 'motor', set: { component: MABUCHI } },
    label: `Swap ${MOTOR_NAME} for Mabuchi Motor RS-540SH`,
  });
  await expect(properties(page)).toContainText('Mabuchi Motor RS-540SH');
  // One undo brings the old one back.
  await page.keyboard.press('Control+z');
  await expect(properties(page)).toContainText(MOTOR_NAME);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('what no longer fits is said before the swap, and the assistant repairs it (F-405)', async ({ page }) => {
  const { errors } = await openMounted(page);
  await page.evaluate((found) => window.__acwMockCore!.misfits([found]), TOO_LONG);
  await feature(page, 'motor_mount.motor').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Swap for another…' }).click();
  const swap = form(page);
  await swap.getByRole('radio').check();
  await expect(swap).toContainText('Screws too long. Screws: 0.5 mm too long. They end in the new component before they hold.');
  await expect(swap).not.toContainText('nothing that no longer fits');

  await swap.getByRole('button', { name: 'Swap and ask the assistant' }).click();
  await expect(swap).toHaveCount(0);
  const text = `I swapped ${MOTOR_NAME} in Motor mount for Mabuchi Motor RS-540SH. Repair what no longer fits.`;
  await expect.poll(() => calls(page, 'chat_ask_swap')).toEqual([{ text }]);
  await expect(page.getByRole('complementary', { name: 'Assistant' })).toContainText(text);

  // The properties say it too, until something else changes, and offer the same.
  await expect(properties(page)).toContainText('Screws too long.');
  await expect(properties(page).getByRole('button', { name: 'Let the assistant repair it' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('a right-click on a component is about it, also while its whole part is picked (F-120, F-405)', async ({ page }) => {
  const { errors } = await openMounted(page);
  // As right after a ready-made mount was added.
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).first().click();
  const picked = page.getByRole('region', { name: 'Selection' });
  await expect(picked).toContainText('Motor mount');
  await page.keyboard.press('f');
  // The motor stands on the middle of the plate, so it is what reaches highest there.
  const [x, y] = await page.evaluate(() => window.__acwScene!.screenPoint([25, 0, window.__acwScene!.extent('z')![1]]) as [number, number]);
  await canvas(page).click({ button: 'right', position: { x, y } });
  await expect(page.getByRole('menuitem', { name: 'Swap for another…' })).toBeVisible();
  await expect(picked).toContainText('Motor');
  await page.keyboard.press('Escape');
  expect(errors).toEqual([]);
});

test('a kind with one component only says where more come from', async ({ page }) => {
  const { errors } = await openMounted(page);
  await edit(page, 'add_component', { id: 'receiver', intent: 'It listens', component: 'flysky-fs-ia6b', on: { plane: 'XY' }, at_mm: [0, 0] });
  await feature(page, 'motor_mount.receiver').click();
  await properties(page).getByRole('button', { name: 'Swap for another…' }).click();
  await expect(form(page)).toContainText('The library has no other component of this kind.');
  await form(page).getByRole('button', { name: 'Component library' }).click();
  await expect(page.getByRole('dialog', { name: 'Component library' })).toBeVisible();
  expect(errors).toEqual([]);
});
