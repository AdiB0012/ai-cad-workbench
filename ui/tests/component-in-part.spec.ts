import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open } from './app';

// A bought component in a part (F-404, F-407, F-414; docs/architecture.md,
// "Component library"): picked from the library in the Design tool bar, with
// the holes of its mount drilled where its own are, and what nobody has
// measured named in the form, the Checks tab and the plan card. The real
// kernel does the same in crates/acw-app/tests/rebuild.rs.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const button = (page: Page, name: string) => page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name, exact: true });
const form = (page: Page, name: string) => page.getByRole('dialog', { name, exact: true });
const add = (page: Page, name: string) => form(page, name).getByRole('button', { name: 'Add' });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);
const note = (page: Page) => page.locator('li[data-check="component"]');
const library = (page: Page) => page.getByRole('dialog', { name: 'Component library' });

const MOTOR = 'hobbywing-quicrun-3652sl-g2';
const MOTOR_NAME = 'Hobbywing QuicRun 3652SL G2 4000KV';
const OPEN_SIZES = 'Not measured on the real part: body, shaft, and mounting holes. Size not known yet: boss round the shaft.';

const sent = (page: Page, command: CommandName) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);
const edits = async (page: Page) =>
  ((await sent(page, 'edit_call')) as { tool: string; input: Record<string, unknown> }[]).map(({ tool, input }) => ({ tool, input }));

async function start(page: Page, folder: string, action: string) {
  const opened = await open(page);
  // By hand means with no model to help.
  await page.evaluate((at) => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder(at);
  }, folder);
  await panel(page).getByRole('button', { name: action }).click();
  return opened;
}

async function openGearbox(page: Page) {
  const opened = await start(page, '/projects/gearbox', 'Open project…');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  return opened;
}

/** Clicks the canvas where the model's point `at` shows. */
async function clickAt(page: Page, at: [number, number, number]) {
  const point = await page.evaluate((p) => window.__acwScene?.screenPoint(p), at);
  if (!point) throw new Error('no scene');
  await canvas(page).click({ position: { x: point[0], y: point[1] } });
}

/** Puts the motor on the top of the motor mount. */
async function addMotor(page: Page) {
  await clickAt(page, [55, 0, 4]);
  await button(page, 'Component').click();
  await form(page, 'Component').getByLabel('Component').selectOption(MOTOR_NAME);
  await add(page, 'Component').click();
  await expect(form(page, 'Component')).toHaveCount(0);
}

test('a new part starts with a component from the library, on a base plane (F-404)', async ({ page }) => {
  const { errors, outside } = await start(page, '/projects/by-hand', 'New project…');
  await panel(page).getByRole('button', { name: 'New part' }).click();
  await panel(page).getByRole('form', { name: 'New part' }).getByLabel('Name').fill('Motor mount');
  await page.keyboard.press('Enter');
  await expect(feature(page, 'motor_mount')).toHaveCount(0);

  await button(page, 'Component').click();
  const component = form(page, 'Component');
  const pick = component.getByLabel('Component');
  await expect(pick.locator('option')).toHaveCount(8);
  await expect(add(page, 'Component')).toBeDisabled();
  await pick.selectOption('Hitec HS-422');
  await expect(component).toContainText('Size not known yet: ears, shaft, and mounting holes.');
  await pick.selectOption(MOTOR_NAME);
  await expect(component).toContainText(OPEN_SIZES);
  // The plane is the only thing left to say; a component needs no offset twice.
  await component.getByLabel('Stands on').selectOption({ label: 'XY: lying flat' });
  await expect(component.getByLabel('Offset from the face')).toHaveCount(1);
  await add(page, 'Component').click();
  await expect(component).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-standard-parts', '1');
  await expect(feature(page, 'motor_mount.component_1')).toHaveAttribute('aria-selected', 'true');
  expect((await edits(page)).at(-1)).toEqual({
    tool: 'add_component',
    input: {
      part: 'motor_mount',
      id: 'component_1',
      intent: 'Component',
      component: MOTOR,
      on: { plane: 'XY' },
      at_mm: [0, 0],
    },
  });
  // It is bought, not printed: the part has nothing to check yet, and says what nobody measured.
  await expect(note(page)).toHaveCount(1);
  await expect(note(page)).toContainText(MOTOR_NAME);
  const properties = panel(page).getByRole('region', { name: 'Properties' });
  await expect(properties).toContainText(MOTOR_NAME);
  await expect(properties).toContainText(OPEN_SIZES);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the right-click menu of a face adds a component too (AC-23)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const point = await page.evaluate(() => window.__acwScene?.screenPoint([55, 0, 4]));
  await canvas(page).click({ position: { x: point![0], y: point![1] }, button: 'right' });
  await page.getByRole('menu').getByRole('menuitem', { name: 'Component…' }).click();
  await form(page, 'Component').getByLabel('Component').selectOption(MOTOR_NAME);
  await expect(form(page, 'Component')).toContainText(OPEN_SIZES);
  await add(page, 'Component').click();
  await expect(feature(page, 'motor_mount.component_1')).toHaveAttribute('aria-selected', 'true');
  expect((await edits(page)).at(-1)).toMatchObject({ tool: 'add_component', input: { component: MOTOR, on: { face: 'base.end' } } });
  expect(errors).toEqual([]);
});

test('the holes of a mount go where the motor has its own (F-404)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await addMotor(page);
  await expect(feature(page, 'motor_mount.component_1')).toHaveAttribute('aria-selected', 'true');

  // The motor is what is picked, so the hole goes to its mounting holes.
  await button(page, 'Hole').click();
  const hole = form(page, 'Hole');
  const where = hole.getByLabel('Where the holes go');
  await expect(where.locator('option')).toHaveText(['Positions you type', 'Mounting holes of Component 1', 'Shaft of Component 1']);
  await expect(where).toHaveValue('component_1/mount.holes');
  await expect(hole).toContainText('6 × M3, up to 5.5 mm deep');
  await expect(hole.getByLabel('Position X')).toHaveCount(0);
  await expect(hole.getByRole('button', { name: 'Another position' })).toHaveCount(0);
  // Typed positions are one choice away, and back.
  await where.selectOption({ label: 'Positions you type' });
  await expect(hole.getByLabel('Position X')).toBeVisible();
  await where.selectOption({ label: 'Mounting holes of Component 1' });
  await clickAt(page, [55, 0, 4]);
  await expect(where).toHaveValue('component_1/mount.holes');
  await hole.getByLabel('Kind').selectOption({ label: 'Clearance for a screw' });
  await hole.getByLabel('Size, such as M3').fill('M3');
  await add(page, 'Hole').click();
  await expect(hole).toHaveCount(0);
  expect((await edits(page)).at(-1)).toEqual({
    tool: 'add_hole',
    input: {
      part: 'motor_mount',
      id: 'hole_1',
      intent: 'Hole',
      on: { face: 'base.end' },
      kind: 'clearance',
      size: 'M3',
      at: { component: 'component_1', item: 'mount.holes' },
    },
  });

  // With the form open, a click on the motor in the tree does the same.
  await feature(page, 'motor_mount.base').click();
  await button(page, 'Hole').click();
  await expect(where).toHaveValue('');
  await feature(page, 'motor_mount.component_1').click();
  await expect(where).toHaveValue('component_1/mount.holes');
  expect(errors).toEqual([]);
});

test('the library sends a component into the form of the tool bar (F-404)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  // From the library: the form opens with the component, on the face that was picked.
  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  await library(page).getByRole('button', { name: /^Hitec HS-422/ }).click();
  await library(page).getByRole('button', { name: 'Add to a part…' }).click();
  await expect(library(page)).toHaveCount(0);
  const component = form(page, 'Component');
  await expect(component.getByLabel('Component').locator('option:checked')).toHaveText('Hitec HS-422');
  // From the form: the library opens at its component, and another one takes its place there.
  await component.getByLabel('Offset from the face').fill('0.5');
  await component.getByRole('button', { name: 'Component library…' }).click();
  await expect(library(page).locator('#component-title')).toHaveText('Hitec HS-422');
  await library(page).getByRole('button', { name: /3652SL/ }).click();
  await library(page).getByRole('button', { name: 'Add to a part…' }).click();
  await expect(component.getByLabel('Component').locator('option:checked')).toHaveText(MOTOR_NAME);
  await expect(component.getByLabel('Offset from the face')).toHaveValue('0.5');
  await add(page, 'Component').click();
  await expect(component).toHaveCount(0);
  expect((await edits(page)).at(-1)).toMatchObject({ tool: 'add_component', input: { part: 'motor_mount', component: MOTOR } });
  expect(errors).toEqual([]);
});

test('the library says so when it does not have the component of a part (F-414)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await clickAt(page, [55, 0, 4]);
  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  // A component of the user's own goes into the part and is then deleted from the library.
  await library(page).getByRole('button', { name: /^Hitec HS-422/ }).click();
  await library(page).getByRole('button', { name: 'Copy', exact: true }).click();
  await library(page).getByLabel('Model').fill('Kit servo');
  await library(page).getByRole('button', { name: 'Save', exact: true }).click();
  await library(page).getByRole('button', { name: 'Add to a part…' }).click();
  const component = form(page, 'Component');
  await add(page, 'Component').click();
  await expect(component).toHaveCount(0);
  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  await library(page).getByRole('button', { name: 'Delete', exact: true }).click();
  await library(page).getByRole('group', { name: /Delete Hitec Kit servo/ }).getByRole('button', { name: 'Delete' }).click();
  // Escape closes the library only once the core has deleted it.
  await expect(library(page).locator('#component-title')).toHaveText(MOTOR_NAME);
  await page.keyboard.press('Escape');
  // The note in Checks leads to no other component.
  await note(page).getByRole('button', { name: 'Component library' }).click();
  await expect(library(page).locator('#component-title')).toHaveText('The library does not have this component');
  await expect(library(page).getByRole('button', { name: 'Edit', exact: true })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  await expect(library(page).locator('#component-title')).toHaveText(MOTOR_NAME);
  expect(errors).toEqual([]);
});

test('a component sent from the library waits for the part (F-404)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  await library(page).getByRole('button', { name: /^Hitec HS-422/ }).click();
  await library(page).getByRole('button', { name: 'Add to a part…' }).click();
  const component = form(page, 'Component');
  await component.getByLabel('Part').selectOption({ label: 'Motor mount' });
  await expect(component.getByLabel('Component').locator('option:checked')).toHaveText('Hitec HS-422');
  expect(errors).toEqual([]);
});

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('a part says what nobody measured, and takes the sizes the user measured (F-402, F-414)', async ({ page }, info) => {
      const { errors } = await openGearbox(page);
      await expect(note(page)).toHaveCount(0);
      const status = page.locator('section.part[data-part="motor_mount"]').getByText('Not measured');
      await addMotor(page);
      await expect(note(page)).toContainText(OPEN_SIZES);
      await expect(note(page)).toContainText('Note');
      await expect(status).toHaveCount(1);
      await info.attach(`Not measured, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });

      // The user measures the real motor.
      await note(page).getByRole('button', { name: 'Component library' }).click();
      await expect(library(page).locator('#component-title')).toHaveText(MOTOR_NAME);
      await library(page).getByRole('button', { name: 'Edit', exact: true }).click();
      const group = (name: string) => library(page).getByRole('group', { name, exact: true });
      await group('Boss round the shaft').getByLabel('This part').selectOption('known');
      await group('Boss round the shaft').getByLabel('Diameter').fill('11.1');
      await group('Boss round the shaft').getByLabel('Height').fill('2');
      for (const name of ['Body', 'Shaft', 'Mounting holes', 'Boss round the shaft']) await group(name).getByRole('checkbox').check();
      await library(page).getByRole('button', { name: 'Save', exact: true }).click();
      await expect(library(page)).toContainText('Every size is measured on the real part.');
      await page.keyboard.press('Escape');

      // The project keeps its own sizes until the user takes the new ones.
      await expect(note(page)).toContainText('Your library has other sizes for it now.');
      await note(page).getByRole('button', { name: "Use the library's sizes" }).click();
      await expect(note(page)).toHaveCount(0);
      expect((await edits(page)).at(-1)).toEqual({
        tool: 'set_feature',
        input: { part: 'motor_mount', id: 'component_1', set: { component: MOTOR } },
      });
      await page.keyboard.press('Control+Z');
      await expect(note(page)).toContainText('Your library has other sizes for it now.');
      expect(errors).toEqual([]);
    });
  });
}

test('the plan card shows how the part meets the motor, with the sizes nobody measured (F-204, F-414)', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  const said = 'nobody has measured the body of hobbywing-quicrun-3652sl-g2 on the real part yet';
  await page.evaluate((detail) => {
    const core = window.__acwMockCore;
    const input = { summary: 'A mount for my motor', steps: ['Add the motor'], assertions: [{ id: 'prints', kind: 'checks_pass', part: 'motor_mount' }] };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
    core?.scriptReply({
      pieces: ['Built.'],
      verdict: {
        checks: [
          { id: 'prints', status: 'passed', measured_mm: null, detail: null },
          { id: 'components.motor_mount.motor', status: 'passed', measured_mm: null, detail },
        ],
      },
    });
  }, said);
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  const box = assistant.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('A mount for my motor.');
  await box.press('Enter');
  const card = assistant.getByRole('region', { name: 'Plan from the assistant' });
  await card.getByRole('button', { name: 'Approve and build' }).click();
  await expect(card.getByRole('list', { name: 'Done when' }).getByRole('listitem')).toHaveText([
    /Holds\s*Motor mount: the print checks pass/,
    new RegExp(`Holds\\s*Motor mount · Motor: the mount fits it\\s*${said}`),
  ]);
  await expect(card).toContainText('2 of 2 hold');
  expect(errors).toEqual([]);
});
