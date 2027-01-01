import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open } from './app';

// Manufacturing targets (F-800): each part's "made for" line, the line over
// the model, and the picker that changes them with the user's click (F-209).

const PLA = 'Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate';
const PETG = 'Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate';

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
/** The project panel shows what the open part is made for; a click on another part opens that one. */
const openPart = (page: Page, part: string) => panel(page).locator(`[data-action="selection.part.${part}"]`).click();
const treeLine = (page: Page, part: string) => panel(page).locator(`[data-action="target.choose.${part}"]`);
const modelLine = (page: Page) => page.locator('[data-target-line="viewport"]');
const picker = (page: Page) => page.getByRole('dialog', { name: /made for/ });
const change = (page: Page) => picker(page).getByRole('button', { name: 'Change', exact: true });

async function openProject(page: Page, name = 'gearbox') {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  return opened;
}

function sent(page: Page, command: CommandName) {
  return page.evaluate(
    (c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [],
    command,
  );
}

test('the open part says what it is made for, and the line over the model follows the selection', async ({ page }) => {
  const { errors, outside } = await openProject(page);
  await expect(treeLine(page, 'motor_mount')).toHaveText(PLA);
  await expect(treeLine(page, 'spur_gear')).toHaveCount(0);
  await expect(modelLine(page)).toHaveText(`Made for ${PLA}`);
  await openPart(page, 'spur_gear');
  await expect(treeLine(page, 'spur_gear')).toHaveText(PLA);
  await expect(treeLine(page, 'motor_mount')).toHaveCount(0);
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click();
  await expect(modelLine(page)).toHaveText(`Motor mount: made for ${PLA}`);
  // A pick in the tree counts where nothing is selected in the model.
  await page.getByRole('region', { name: 'Selection' }).getByRole('button', { name: 'Clear the selection' }).click();
  await expect(modelLine(page)).toHaveText(`Made for ${PLA}`);
  await panel(page).getByRole('option', { name: /^Bolt holes/ }).click();
  await expect(modelLine(page)).toHaveText(`Motor mount: made for ${PLA}`);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the open part shows its estimated mass for its target, and another material changes it (F-600)', async ({ page }) => {
  const { errors } = await openProject(page);
  const mass = (part: string) => panel(page).locator(`[data-mass="${part}"]`);
  await expect(mass('motor_mount')).toHaveText(/^≈ \d+\.\d g · PLA, 2 walls, 15 % infill$/);
  await expect(mass('motor_mount')).toHaveAttribute('title', /\nEstimated mass of the printed part, for its target\. Volume 9\.47 cm³, centre of mass /);
  await openPart(page, 'spur_gear');
  const pla = await mass('spur_gear').textContent();
  await treeLine(page, 'spur_gear').click();
  await picker(page).getByLabel('Material').selectOption('ASA');
  await change(page).click();
  await expect(mass('spur_gear')).toContainText('ASA');
  // ASA is lighter than PLA: the same part weighs less.
  const grams = (text: string | null) => Number(/≈ ([\d.]+) g/.exec(text ?? '')?.[1]);
  expect(grams(await mass('spur_gear').textContent())).toBeLessThan(grams(pla));
  await openPart(page, 'motor_mount');
  await expect(mass('motor_mount')).toContainText('PLA');
  expect(errors).toEqual([]);
});

test('a part gets a target of its own, as one undo step, and follows the project again', async ({ page }) => {
  const { errors } = await openProject(page);
  await treeLine(page, 'motor_mount').click();
  await expect(picker(page)).toContainText('What Motor mount is made for');
  const follows = picker(page).getByRole('checkbox', { name: /Same as the project/ });
  await expect(follows).toBeChecked();
  await expect(follows).toBeFocused();
  await expect(change(page)).toBeDisabled();

  await picker(page).getByLabel('Material').selectOption('PETG');
  await expect(follows).not.toBeChecked();
  await change(page).click();
  await expect(picker(page)).toHaveCount(0);
  await expect(treeLine(page, 'motor_mount')).toHaveText(PETG);
  await expect(treeLine(page, 'motor_mount')).toBeFocused();
  await expect(panel(page).getByText('own target')).toHaveCount(1);
  await openPart(page, 'spur_gear');
  await expect(treeLine(page, 'spur_gear')).toHaveText(PLA);
  await expect(panel(page).getByText('own target')).toHaveCount(0);
  await openPart(page, 'motor_mount');
  // The whole choice goes to the core, with the click that confirms it.
  expect(await sent(page, 'edit_call')).toEqual([
    {
      tool: 'set_target',
      input: {
        part: 'motor_mount',
        printer: 'bambu-lab-p1s',
        nozzle_mm: 0.4,
        nozzle_material: 'stainless_steel',
        plate: 'textured_pei',
        material: 'petg',
      },
      label: `Target of Motor mount: ${PETG}`,
      confirmed: true,
      based_on: 0,
    },
  ]);

  await page.keyboard.press('Control+z');
  await expect(treeLine(page, 'motor_mount')).toHaveText(PLA);
  await page.keyboard.press('Control+Shift+Z');
  await expect(treeLine(page, 'motor_mount')).toHaveText(PETG);

  await treeLine(page, 'motor_mount').click();
  await follows.check();
  await expect(picker(page).getByLabel('Material')).toHaveValue('pla');
  await change(page).click();
  await expect(treeLine(page, 'motor_mount')).toHaveText(PLA);
  await expect(panel(page).getByText('own target')).toHaveCount(0);
  expect((await sent(page, 'edit_call')).at(-1)).toMatchObject({
    input: { part: 'motor_mount', follow_default: true },
    confirmed: true,
  });
  expect(errors).toEqual([]);
});

test("the project's target changes every part that follows it", async ({ page }) => {
  await openProject(page);
  await openPart(page, 'spur_gear');
  await treeLine(page, 'spur_gear').click();
  await picker(page).getByLabel('Material').selectOption('ASA');
  await change(page).click();
  await expect(treeLine(page, 'spur_gear')).toContainText('ASA');

  // With nothing selected, the line over the model is the project's.
  await page.getByRole('region', { name: 'Selection' }).getByRole('button', { name: 'Clear the selection' }).click();
  await modelLine(page).click();
  await expect(picker(page)).toContainText('What the project is made for');
  await expect(picker(page)).toContainText('Also changes the parts that follow the project: Motor mount');
  await expect(picker(page)).not.toContainText('Spur gear');
  // Another printer keeps the nozzle and the plate it takes too.
  await picker(page).getByLabel('Nozzle').selectOption('0.4 mm hardened steel nozzle');
  await picker(page).getByLabel('Plate').selectOption('Bambu Cool Plate');
  await picker(page).getByLabel('Printer').selectOption('Bambu Lab P1P');
  await change(page).click();
  const line = 'Bambu Lab P1P · 0.4 mm hardened steel nozzle · PLA · Bambu Cool Plate';
  await expect(modelLine(page)).toHaveText(`Made for ${line}`);
  await expect(treeLine(page, 'spur_gear')).toContainText('Bambu Lab P1S · 0.4 mm nozzle · ASA');
  await openPart(page, 'motor_mount');
  await expect(treeLine(page, 'motor_mount')).toHaveText(line);
});

test('the picker opens from the palette, and Escape or a click beside it closes it', async ({ page }) => {
  await openProject(page);
  // Without the project panel, the part's picker opens at the line over the model.
  await page.getByRole('button', { name: 'Show or hide the project panel' }).click();
  await page.keyboard.press('Control+K');
  await page.getByRole('combobox').fill('target of spur_gear');
  await page.keyboard.press('Enter');
  await expect(picker(page)).toContainText('What Spur gear is made for');
  // From a part's picker, a button goes on to the project's.
  await picker(page).getByRole('button', { name: "Project's target…" }).click();
  await expect(picker(page)).toContainText('What the project is made for');
  await page.keyboard.press('Escape');
  await expect(picker(page)).toHaveCount(0);
  await expect(modelLine(page)).toBeFocused();

  await modelLine(page).click();
  await expect(picker(page)).toBeVisible();
  await modelLine(page).click();
  await expect(picker(page)).toHaveCount(0);
  await modelLine(page).click();
  await page.getByRole('banner').click();
  await expect(picker(page)).toHaveCount(0);
  expect(await sent(page, 'edit_call')).toEqual([]);
});

test('a target that cannot be read says why, and starts again from what it still names', async ({ page }) => {
  await openProject(page, 'lost-target');
  await expect(modelLine(page)).toHaveText('Made for target mine, which cannot be read');
  await modelLine(page).click();
  await expect(picker(page)).toContainText('the plate "glass" is not one of its plates');
  await expect(picker(page).getByLabel('Nozzle')).toHaveValue('0.6 hardened_steel');
  await expect(picker(page).getByLabel('Material')).toHaveValue('petg');
  // The printer has no such plate: the one it ships with takes its place.
  await expect(picker(page).getByLabel('Plate')).toHaveValue('textured_pei');
  await change(page).click();
  const line = 'Bambu Lab P1S · 0.6 mm hardened steel nozzle · PETG · Bambu Textured PEI Plate';
  await expect(modelLine(page)).toHaveText(`Made for ${line}`);
  await expect(treeLine(page, 'motor_mount')).toHaveText(line);
});

test('a project without a target gets one', async ({ page }) => {
  await openProject(page, 'no-target');
  await expect(modelLine(page)).toHaveText('No target yet');
  await expect(treeLine(page, 'motor_mount')).toHaveText('No target yet');
  // A part has no project's target to follow, so the focus goes to the printer.
  await treeLine(page, 'motor_mount').click();
  await expect(picker(page).getByRole('checkbox', { name: /Same as the project/ })).toBeDisabled();
  await expect(picker(page).getByLabel('Printer')).toBeFocused();
  await picker(page).getByRole('button', { name: "Project's target…" }).click();
  await expect(change(page)).toBeDisabled();
  await expect(picker(page).getByLabel('Nozzle')).toBeDisabled();
  // The printer brings the nozzle and the plate that ship with it.
  await picker(page).getByLabel('Printer').selectOption('Bambu Lab P1S');
  await expect(change(page)).toBeDisabled();
  await picker(page).getByLabel('Material').selectOption('PLA');
  await change(page).click();
  await expect(modelLine(page)).toHaveText(`Made for ${PLA}`);
  await expect(treeLine(page, 'motor_mount')).toHaveText(PLA);
});

test('the picker starts again when the model changes under it, and closes with its project', async ({ page }) => {
  await openProject(page);
  await treeLine(page, 'motor_mount').click();
  await picker(page).getByLabel('Material').selectOption('PETG');
  await change(page).click();
  await expect(treeLine(page, 'motor_mount')).toHaveText(PETG);

  // An undo while the picker is open: Change must not set the undone target again.
  await treeLine(page, 'motor_mount').click();
  const material = picker(page).getByLabel('Material');
  await expect(material).toHaveValue('petg');
  await page.keyboard.press('Control+z');
  await expect(material).toHaveValue('pla');
  await expect(change(page)).toBeDisabled();

  // Ticking "Same as the project" and back keeps the part's own choices.
  await material.selectOption('ABS');
  const follows = picker(page).getByRole('checkbox', { name: /Same as the project/ });
  await follows.check();
  await expect(material).toHaveValue('pla');
  await follows.uncheck();
  await expect(material).toHaveValue('abs');

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/lost-target'));
  await follows.focus();
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText('lost-target');
  await expect(picker(page)).toHaveCount(0);
});

test('an answer that comes late leaves the picker that is open by then alone', async ({ page }) => {
  await openProject(page);
  await page.evaluate(() => window.__acwMockCore?.slow('edit_call', 800));
  await treeLine(page, 'motor_mount').click();
  await picker(page).getByLabel('Material').selectOption('PETG');
  await change(page).click();
  await page.keyboard.press('Escape');
  await openPart(page, 'spur_gear');
  await treeLine(page, 'spur_gear').click();
  await picker(page).getByLabel('Material').selectOption('ABS');
  await expect(page.getByRole('group', { name: 'Target changed' })).toContainText('PLA → PETG');
  await expect(picker(page)).toContainText('What Spur gear is made for');
  await expect(picker(page).getByLabel('Material')).toHaveValue('abs');
  await expect(change(page)).toBeEnabled();
});

test('the picker stays in the window, also for a part whose line is out of sight', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 420 });
  await openProject(page);
  // A part that is not open has no line of its own: its picker opens at the one over the model.
  await page.keyboard.press('Control+K');
  await page.getByRole('combobox').fill('target of spur_gear');
  await page.keyboard.press('Enter');
  await expect(picker(page)).toContainText('What Spur gear is made for');
  await expect(picker(page)).toBeInViewport({ ratio: 1 });
  await page.keyboard.press('Escape');
  await expect(modelLine(page)).toBeFocused();
  // Nor has any part while the section with the parts is folded.
  const parts = panel(page).getByRole('region', { name: 'Parts' }).getByRole('button', { name: /^Parts/ });
  await parts.click();
  await page.keyboard.press('Control+K');
  await page.getByRole('combobox').fill('target of motor_mount');
  await page.keyboard.press('Enter');
  await expect(picker(page)).toContainText('What Motor mount is made for');
  await page.keyboard.press('Escape');
  await expect(modelLine(page)).toBeFocused();
  await parts.click();

  await openPart(page, 'spur_gear');
  await panel(page).getByRole('region', { name: 'Parameters' }).getByRole('group').last().scrollIntoViewIfNeeded();
  await expect(treeLine(page, 'spur_gear')).not.toBeInViewport();
  await page.keyboard.press('Control+K');
  await page.getByRole('combobox').fill('target of spur_gear');
  await page.keyboard.press('Enter');
  await expect(picker(page)).toBeInViewport({ ratio: 1 });
  await expect(treeLine(page, 'spur_gear')).toBeInViewport();
  // Its line goes with the panel: the picker moves to the line over the model.
  await page.keyboard.press('Control+b');
  await expect(treeLine(page, 'spur_gear')).toHaveCount(0);
  await expect(picker(page)).toBeInViewport({ ratio: 1 });
  await page.keyboard.press('Escape');
  await expect(modelLine(page)).toBeFocused();
});

test("the assistant's target shows in the preview, and the picker says why it must wait", async ({ page }) => {
  await openProject(page);
  await page.evaluate(() => {
    const call = (id: string, tool: string, input: unknown) => ({ id, tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = { summary: 'PETG mount', steps: ['Set the target'], assertions: [] };
    window.__acwMockCore?.scriptReply({ pieces: ['Plan.'], calls: [call('c1', 'submit_plan', plan)] });
    const petg = { part: 'motor_mount', material: 'petg' };
    window.__acwMockCore?.scriptReply({ pieces: ['Building.'], calls: [call('c2', 'set_target', petg)] });
    window.__acwMockCore?.scriptReply({ pieces: ['Built.'] });
  });
  await page.getByRole('textbox', { name: 'Message to the assistant' }).fill('Make the mount from PETG.');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Approve and build' }).click();
  const preview = page.getByRole('region', { name: 'Preview' });
  await expect(preview).toContainText(`Motor mount: made for`);
  await expect(preview).toContainText(PETG);
  await expect(treeLine(page, 'motor_mount')).toHaveText(PLA);

  await openPart(page, 'spur_gear');
  await treeLine(page, 'spur_gear').click();
  await picker(page).getByLabel('Material').selectOption('ABS');
  await change(page).click();
  await expect(picker(page).getByRole('status')).toContainText('Refused: An AI turn holds the workspace');
  await page.keyboard.press('Escape');
  await page.getByRole('list', { name: 'Conversation' }).getByRole('button', { name: 'Accept' }).click();
  await openPart(page, 'motor_mount');
  await expect(treeLine(page, 'motor_mount')).toHaveText(PETG);
  await openPart(page, 'spur_gear');
  await expect(treeLine(page, 'spur_gear')).toHaveText(PLA);
});

test("the preview weighs each part for the assistant's new material (F-600)", async ({ page }) => {
  await openProject(page);
  await page.evaluate(() => {
    const call = (id: string, tool: string, input: unknown) => ({ id, tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = { summary: 'ASA project', steps: ['Set the target'], assertions: [] };
    window.__acwMockCore?.scriptReply({ pieces: ['Plan.'], calls: [call('c1', 'submit_plan', plan)] });
    window.__acwMockCore?.scriptReply({ pieces: ['Building.'], calls: [call('c2', 'set_target', { material: 'asa' })] });
    window.__acwMockCore?.scriptReply({ pieces: ['Built.'] });
  });
  await page.getByRole('textbox', { name: 'Message to the assistant' }).fill('Make the project from ASA.');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Approve and build' }).click();
  const preview = page.getByRole('region', { name: 'Preview' });
  await expect(preview).toContainText('Motor mount: estimated mass');
  await expect(preview.getByText(/^\d+(\.\d+)? g, PLA$/).first()).toBeVisible();
  await expect(preview.getByText(/^\d+(\.\d+)? g, ASA$/).first()).toBeVisible();
});

test('the line and the picker speak German (NF-19)', async ({ page }) => {
  await openProject(page);
  await page.getByRole('button', { name: 'EN', exact: true }).click();
  await expect(modelLine(page)).toHaveText('Gemacht für Bambu Lab P1S · 0,4-mm-Düse · PLA · Bambu Textured PEI Plate');
  await modelLine(page).click();
  const dialog = page.getByRole('dialog', { name: 'Wofür das Projekt gemacht ist' });
  await expect(dialog.getByLabel('Drucker')).toHaveValue('bambu-lab-p1s');
  await expect(dialog).toContainText('Ändert auch die Bauteile, die dem Projekt folgen');
});
