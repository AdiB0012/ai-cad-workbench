import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open } from './app';

// Manufacturing targets (F-800): each part's "made for" line, the line over
// the model, and the picker that changes them with the user's click (F-209).

const PLA = 'Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate';
const PETG = 'Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate';

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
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

test('each part says what it is made for, and the line over the model follows the selection', async ({ page }) => {
  const { errors, outside } = await openProject(page);
  await expect(treeLine(page, 'motor_mount')).toHaveText(PLA);
  await expect(treeLine(page, 'spur_gear')).toHaveText(PLA);
  await expect(modelLine(page)).toHaveText(`Made for ${PLA}`);
  await panel(page).getByRole('button', { name: 'motor_mount', exact: true }).click();
  await expect(modelLine(page)).toHaveText(`motor_mount: made for ${PLA}`);
  // A pick in the tree counts where nothing is selected in the model.
  await page.getByRole('region', { name: 'Selection' }).getByRole('button', { name: 'Clear the selection' }).click();
  await expect(modelLine(page)).toHaveText(`Made for ${PLA}`);
  await panel(page).getByRole('option', { name: 'blank extrude' }).click();
  await expect(modelLine(page)).toHaveText(`spur_gear: made for ${PLA}`);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a part gets a target of its own, as one undo step, and follows the project again', async ({ page }) => {
  const { errors } = await openProject(page);
  await treeLine(page, 'motor_mount').click();
  await expect(picker(page)).toContainText('What motor_mount is made for');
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
  await expect(treeLine(page, 'spur_gear')).toHaveText(PLA);
  await expect(panel(page).getByText('own target')).toHaveCount(1);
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
      label: `Target of motor_mount: ${PETG}`,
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
  await treeLine(page, 'spur_gear').click();
  await picker(page).getByLabel('Material').selectOption('ASA');
  await change(page).click();
  await expect(treeLine(page, 'spur_gear')).toContainText('ASA');

  await modelLine(page).click();
  await expect(picker(page)).toContainText('What the project is made for');
  await expect(picker(page)).toContainText('Also changes the parts that follow the project: motor_mount');
  await expect(picker(page)).not.toContainText('spur_gear');
  // Another printer keeps the nozzle and the plate it takes too.
  await picker(page).getByLabel('Nozzle').selectOption('0.4 mm hardened steel nozzle');
  await picker(page).getByLabel('Plate').selectOption('Bambu Cool Plate');
  await picker(page).getByLabel('Printer').selectOption('Bambu Lab P1P');
  await change(page).click();
  const line = 'Bambu Lab P1P · 0.4 mm hardened steel nozzle · PLA · Bambu Cool Plate';
  await expect(modelLine(page)).toHaveText(`Made for ${line}`);
  await expect(treeLine(page, 'motor_mount')).toHaveText(line);
  await expect(treeLine(page, 'spur_gear')).toContainText('Bambu Lab P1S · 0.4 mm nozzle · ASA');
});

test('the picker opens from the palette, and Escape or a click beside it closes it', async ({ page }) => {
  await openProject(page);
  // Without the project panel, the part's picker opens at the line over the model.
  await page.getByRole('button', { name: 'Show or hide the project panel' }).click();
  await page.keyboard.press('Control+K');
  await page.getByRole('combobox').fill('target of spur_gear');
  await page.keyboard.press('Enter');
  await expect(picker(page)).toContainText('What spur_gear is made for');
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

test('a target that cannot be read says why and is set again', async ({ page }) => {
  await openProject(page, 'lost-target');
  await expect(modelLine(page)).toHaveText('Made for target mine, which cannot be read');
  await modelLine(page).click();
  await expect(picker(page)).toContainText('the plate "glass" is not one of its plates');
  await expect(change(page)).toBeDisabled();
  await expect(picker(page).getByLabel('Nozzle')).toBeDisabled();
  // The printer brings the nozzle and the plate that ship with it.
  await picker(page).getByLabel('Printer').selectOption('Bambu Lab P1S');
  await expect(change(page)).toBeDisabled();
  await picker(page).getByLabel('Material').selectOption('PLA');
  await change(page).click();
  await expect(modelLine(page)).toHaveText(`Made for ${PLA}`);
  await expect(treeLine(page, 'spur_gear')).toHaveText(PLA);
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
  await expect(preview).toContainText(`motor_mount: made for`);
  await expect(preview).toContainText(PETG);
  await expect(treeLine(page, 'motor_mount')).toHaveText(PLA);

  await treeLine(page, 'spur_gear').click();
  await picker(page).getByLabel('Material').selectOption('ABS');
  await change(page).click();
  await expect(picker(page).getByRole('status')).toContainText('an AI turn holds the workspace');
  await page.keyboard.press('Escape');
  await page.getByRole('list', { name: 'Conversation' }).getByRole('button', { name: 'Accept' }).click();
  await expect(treeLine(page, 'motor_mount')).toHaveText(PETG);
  await expect(treeLine(page, 'spur_gear')).toHaveText(PLA);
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
