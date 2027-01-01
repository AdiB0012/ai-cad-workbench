import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// What two parts share where they meet (F-118, F-119, AC-19): the section and
// the form in Assemble mode, the side a part takes with a right-click, and
// the other parts a change reaches, named before it is applied. The mocked
// project `shared` has a plate of 200 x 80 x 6 mm and a mount of 50 x 40 x
// 30 mm on it, which share the four M3 holes of `motor_mount`.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const interfaces = (page: Page) => project(page).getByRole('region', { name: 'Interfaces' });
const form = (page: Page, title: string) => project(page).locator('.layout').getByRole('group', { name: title, exact: true });
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const slices = (page: Page) => page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices);
const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: unknown; label: string }) ?? []);

async function openShared(page: Page, name = 'shared', bodies = '2') {
  const opened = await open(page);
  await page.evaluate((folder) => window.__acwMockCore?.pickFolder(folder), `/projects/${name}`);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', bodies);
  return opened;
}

/** Right-clicks where the project's point `at`, in mm, shows. */
async function menuAt(page: Page, at: [number, number, number]) {
  const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint(p), at);
  await canvas(page).click({ position: { x: x!, y: y! }, button: 'right' });
}

test('what a change does to the parts is in sight without scrolling, and the buttons stay where they are (ACW-274)', async ({ page }) => {
  await openShared(page);
  await page.keyboard.press('Control+2');
  await interfaces(page).getByRole('button', { name: /^motor_mount/ }).click();
  const card = form(page, 'motor_mount');
  const apply = card.getByRole('button', { name: 'Apply' });
  const top = async () => Math.round((await apply.boundingBox())!.y);
  const answer = card.getByRole('status');
  // In a window where the form fits, the answer stands below its buttons.
  await page.setViewportSize({ width: 1280, height: 1400 });
  let was = await top();
  await card.getByLabel('Hole a X').fill('-18');
  await expect(answer).toBeInViewport({ ratio: 1 });
  expect(await top()).toBe(was);
  expect((await answer.boundingBox())!.y).toBeGreaterThan(was);
  // In a low one the panel ends at the buttons: it stands above them.
  await card.getByLabel('Hole a X').fill('-20');
  await page.setViewportSize({ width: 1280, height: 560 });
  await card.getByLabel('Middle X').scrollIntoViewIfNeeded();
  was = await top();
  await card.getByLabel('Hole a X').fill('-19');
  await expect(answer).toHaveText('Changes the shape of Chassis, Mount');
  await expect(answer).toBeInViewport({ ratio: 1 });
  await expect(apply).toBeInViewport({ ratio: 1 });
  expect(await top()).toBe(was);
  expect((await answer.boundingBox())!.y).toBeLessThan(was);
});

test('one hole that moves in the interface moves in both parts, in one undo step', async ({ page }) => {
  const { errors, outside } = await openShared(page);
  await page.keyboard.press('Control+2');
  await expect(interfaces(page).getByRole('listitem')).toHaveText([/motor_mount\s*4 × M3/]);
  await interfaces(page).getByRole('button', { name: /^motor_mount/ }).click();
  const card = form(page, 'motor_mount');
  await expect(card.getByLabel('On plane')).toHaveValue('deck');
  await expect(card.getByLabel('Middle X')).toHaveValue('155 mm - wheelbase / 2');
  await expect(card.getByRole('button', { name: 'Apply' })).toBeDisabled();

  // The inspector says who shares it.
  const inspector = page.locator('[data-inspected="interface motor_mount"]');
  await expect(inspector.getByRole('table').getByRole('row')).toHaveText([
    /Part\s*Feature\s*Side/,
    /Chassis\s*Mount holes\s*screws pass/,
    /Mount\s*Mount holes\s*holds the screws/,
    /Mount\s*–\s*stands on it/,
  ]);

  await card.getByLabel('Hole a X').fill('-18');
  await expect(card.getByRole('status')).toHaveText('Changes the shape of Chassis, Mount');
  const before = (await slices(page)).meshes;
  await card.getByRole('button', { name: 'Apply' }).click();
  await expect.poll(async () => (await slices(page)).interfaces[0]!.holes[0]!.at_mm).toEqual([-78, 10, 26]);
  expect((await slices(page)).meshes).not.toEqual(before);
  expect((await slices(page)).history.undo).toEqual(['Change the interface motor_mount']);
  await undo(page).click();
  await expect.poll(async () => (await slices(page)).meshes).toEqual(before);

  // The parts need it, so it cannot go.
  await interfaces(page).getByRole('button', { name: /^motor_mount/ }).click();
  await expect(form(page, 'motor_mount').getByLabel('Hole a X')).toHaveValue('-15');
  await form(page, 'motor_mount').getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(form(page, 'motor_mount').getByRole('status')).toContainText('Refused');
  await expect(interfaces(page).locator('[data-interface]')).toHaveCount(1);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a longer wheelbase says that the plate gets another shape and the mount moves (AC-19)', async ({ page }) => {
  await openShared(page);
  await page.keyboard.press('Control+2');
  await project(page).locator('[data-layout-parameter="wheelbase"]').getByRole('button').click();
  const card = form(page, 'wheelbase');
  await card.getByLabel('Value', { exact: true }).fill('450 mm');
  await expect(card.getByRole('status').getByRole('listitem')).toHaveText(['Changes the shape of Chassis', 'Moves Mount']);
});

test('a form names only the parts that get another shape, also the one it places', async ({ page }) => {
  await openShared(page);
  await page.keyboard.press('Control+2');
  // The mount goes along with the middle and keeps its shape.
  await interfaces(page).getByRole('button', { name: /^motor_mount/ }).click();
  const card = form(page, 'motor_mount');
  await card.getByLabel('Middle Y').fill('5');
  await expect(card.getByRole('status').getByRole('listitem')).toHaveText(['Changes the shape of Chassis', 'Moves Mount']);
  // The same value in other words changes nothing.
  await card.getByLabel('Middle Y').fill('0');
  await card.getByLabel('Hole a X').fill('-30 mm / 2');
  await expect(card.getByRole('status')).toHaveText('Moves no part');
  await card.getByRole('button', { name: 'Cancel' }).click();
  // The plate goes elsewhere below the holes, so they move in it.
  await project(page).locator('[data-place="chassis"]').getByRole('button').click();
  await form(page, 'Chassis').getByLabel('Offset X').fill('10');
  await expect(form(page, 'Chassis').getByRole('status').getByRole('listitem')).toHaveText(['Changes the shape of Chassis', 'Moves Chassis']);
});

test('a new interface is defined, a part takes a side with a right-click, and the place names it', async ({ page }) => {
  await openShared(page);
  await page.keyboard.press('Control+2');
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Interface', exact: true }).click();
  const fresh = form(page, 'New interface');
  await fresh.getByLabel('Name', { exact: true }).fill('cover_pins');
  await fresh.getByLabel('Joined by').selectOption({ label: 'pins' });
  await expect(fresh.getByRole('button', { name: 'Apply' })).toBeDisabled();
  await fresh.getByLabel('Diameter').fill('4');
  await fresh.getByLabel('Length').fill('6');
  await fresh.getByRole('button', { name: 'Add a hole' }).click();
  await fresh.getByLabel('Hole b X').fill('60');
  await fresh.getByLabel('Hole b Y').fill('0');
  await expect(fresh.getByRole('status')).toHaveText('Moves no part');
  await fresh.getByRole('button', { name: 'Apply' }).click();
  await expect(interfaces(page).getByRole('listitem')).toHaveText([/cover_pins\s*2 pins, 4 mm/, /motor_mount/]);
  expect((await sent(page)).at(-1)).toEqual(expect.objectContaining({
    tool: 'set_interface',
    label: 'Add the interface cover_pins',
    input: {
      name: 'cover_pins',
      on: { skeleton: 'deck' },
      holes: [{ id: 'a', at_mm: [0, 0] }, { id: 'b', at_mm: [60, 0] }],
      joint: { kind: 'pins', diameter_mm: 4, length_mm: 6, fit: 'press' },
    },
  }));

  // The top of the plate, beside the mount: it takes the side the pins go into.
  await menuAt(page, [80, 20, 26]);
  await page.getByRole('menuitem', { name: 'Side of an interface…' }).click();
  const take = page.getByRole('dialog');
  await take.getByLabel('Interface').selectOption('cover_pins');
  await take.getByLabel('Side').selectOption({ label: 'Base: screws pass through, all else goes in' });
  await take.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(take).toHaveCount(0);
  expect((await sent(page)).at(-1)).toMatchObject({
    tool: 'apply_interface',
    input: { part: 'chassis', interface: 'cover_pins', side: 'base', on: { face: 'body.end' }, id: 'interface_1' },
  });
  await interfaces(page).getByRole('button', { name: /^cover_pins/ }).click();
  await expect(page.locator('[data-inspected="interface cover_pins"]').getByRole('table')).toContainText('Interface 1');

  // A place can stand on an interface, under its own name.
  await project(page).locator('[data-place="mount"]').getByRole('button').click();
  await expect(form(page, 'Mount').getByLabel('Stands on')).toHaveValue('interface.motor_mount');
  await form(page, 'Mount').getByLabel('Stands on').selectOption({ label: 'cover_pins' });
  await expect(form(page, 'Mount').getByRole('status')).not.toHaveText(/Refused/);
});

test('a snap fit that two parts share asks for its sizes and its direction, and a wider hook reaches both parts', async ({ page }) => {
  const { errors } = await openShared(page);
  await page.keyboard.press('Control+2');
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Interface', exact: true }).click();
  const fresh = form(page, 'New interface');
  await fresh.getByLabel('Name', { exact: true }).fill('lid_snap');
  await expect(fresh.getByRole('group', { name: 'Holes, from the middle' })).toBeVisible();
  await expect(fresh.getByLabel('Direction of place a')).toHaveCount(0);
  await fresh.getByLabel('Joined by').selectOption({ label: 'snap fits' });
  // A hook points a way, and it comes apart again.
  await expect(fresh.getByText('The direction points into the wall.')).toBeVisible();
  await expect(fresh.getByLabel('Fit', { exact: true })).toHaveValue('sliding');
  await expect(fresh.getByLabel('Use')).toHaveValue('repeated');
  await fresh.getByLabel('Place a X').fill('80');
  await fresh.getByLabel('Direction of place a').fill('90');
  await fresh.getByLabel('Length').fill('15');
  await fresh.getByLabel('Width').fill('8');
  await expect(fresh.getByRole('button', { name: 'Apply' })).toBeDisabled();
  await fresh.getByLabel('Undercut').fill('1.2');
  await fresh.getByRole('button', { name: 'Apply' }).click();
  await expect(interfaces(page).getByRole('listitem')).toHaveText([/lid_snap\s*1 × snap fit/, /motor_mount/]);
  const joint = { kind: 'snap_fit', length_mm: 15, width_mm: 8, undercut_mm: 1.2, use: 'repeated', fit: 'sliding' };
  const input = { name: 'lid_snap', on: { skeleton: 'deck' }, holes: [{ id: 'a', at_mm: [80, 0], toward_deg: 90 }], joint };
  expect((await sent(page)).at(-1)).toMatchObject({ tool: 'set_interface', input });

  // Each part takes its side, and then the hook gets wider.
  await page.evaluate(async () => {
    const side = (part: string, end: string, face: string) => ({ part, interface: 'lid_snap', side: end, id: 'lid_side', on: { face }, intent: 'Holds the lid' });
    const core = window.__acwMockCore!;
    const calls = [side('chassis', 'base', 'body.end'), side('mount', 'attached', 'body.start')];
    for (const input of calls) {
      const { project } = (await core.invoke('project_snapshot')).slices;
      await core.invoke('edit_call', { tool: 'apply_interface', input, label: 'Take a side', based_on: project!.revision });
    }
  });
  await interfaces(page).getByRole('button', { name: /^lid_snap/ }).click();
  await expect(page.locator('[data-inspected="interface lid_snap"]').getByRole('table').getByRole('row')).toHaveText([
    /Part\s*Feature\s*Side/,
    /Chassis\s*Lid side\s*has the catches/,
    /Mount\s*Lid side\s*has the hooks/,
  ]);
  await expect(page.locator('[data-inspected="interface lid_snap"]')).toContainText('Place a');
  const card = form(page, 'lid_snap');
  await card.getByLabel('Width').fill('11');
  await card.getByRole('button', { name: 'Apply' }).click();
  const widths = async () => (await slices(page)).parts.map((part) => part.features.at(-1)!.inputs.width_mm);
  await expect.poll(widths).toEqual([11, 11]);
  await undo(page).click();
  await expect.poll(widths).toEqual([8, 8]);
  expect(errors).toEqual([]);
});

test('without an interface the menu offers no side, and the section says what one is', async ({ page }) => {
  await openShared(page, 'racer', '4');
  await page.keyboard.press('Control+2');
  await expect(interfaces(page)).toContainText('No interfaces yet.');
  await menuAt(page, [0, 0, 26]);
  await expect(page.getByRole('menuitem', { name: 'Hole…' })).toBeVisible();
  await expect(page.getByRole('menuitem', { name: 'Side of an interface…' })).toHaveCount(0);
});

test('the preview of a build names every other part that rebuilds or moves, and opens them in Assemble', async ({ page }) => {
  await openShared(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    const plan = { steps: ['Move the mount back'], assertions: [{ id: 'one', kind: 'bodies', part: 'mount', min: 1, max: 1 }] };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
    core?.scriptReply({
      pieces: ['Building.'],
      calls: [{ id: 'a', tool: 'set_interface', input: { name: 'motor_mount', on: { skeleton: 'deck' }, at_mm: [-50, 0] }, ...call }],
    });
    core?.scriptReply({ pieces: ['Built.'] });
  });
  await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('Move the motor mount forward');
  await page.keyboard.press('Enter');
  await assistant(page).getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();

  const preview = assistant(page).getByRole('region', { name: 'Preview' });
  await expect(preview).toContainText('Interface: motor_mount');
  await expect(preview).toContainText('Also affects Chassis, Mount.');
  await expect(preview).toContainText('New shape: Chassis.');
  await expect(preview).toContainText('Moves: Mount.');
  const button = preview.getByRole('button', { name: 'Open in Assemble' });
  await button.click();
  await expect(page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Assemble' })).toHaveAttribute('aria-pressed', 'true');
  // The decision stays in sight, and the way there is gone now.
  const accept = assistant(page).getByRole('group', { name: "The assistant's change" }).getByRole('button', { name: 'Accept' });
  await expect(accept).toBeVisible();
  await expect(button).toHaveCount(0);
  await accept.click();
  await expect.poll(async () => (await slices(page)).interfaces[0]!.holes[0]!.at_mm).toEqual([-65, 10, 26]);
});
