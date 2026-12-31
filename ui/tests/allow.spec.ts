import { expect, test, type Page } from '@playwright/test';
import type { CouponReport, StepFit } from '../src/lib/core/types';
import { open } from './app';

// The card of a call that waits for the user's click (F-209, NF-12): it says
// in plain words what the assistant wants to do, in both languages, with the
// call itself folded below (F-810, NF-19). `slicer.spec.ts` has the card that
// opens a slicer, and `layouts.spec.ts` that of a layout's rule.

const STEPS: StepFit[] = ['no_fit', 'no_fit', 'press', 'press', 'sliding', 'sliding', 'loose', 'loose'];
const REPORT: CouponReport = { peg: STEPS, steel: STEPS };

const card = (page: Page) => page.getByRole('group', { name: /A tool waits for your OK|Ein Werkzeug wartet auf Ihr OK/ });
const call = (page: Page) => card(page).getByLabel(/What the tool gets|Was das Werkzeug bekommt/);

/** Opens the gearbox and builds a plan whose steps are the calls of `tools`, each of which waits for a click. */
async function build(page: Page, tools: [tool: string, input: unknown][], { german = false, calibrate = false } = {}) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  if (calibrate) {
    await page.evaluate((report) => window.__acwMockCore?.invoke('calibration_save', { printer: 'bambu-lab-p1s', material: 'pla', report }), REPORT);
  }
  await page.evaluate((steps) => {
    const mock = window.__acwMockCore!;
    const ran = (tool: string, input: unknown) => ({ id: 'c1', tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = { summary: 'The gearbox for a warm place', steps: ['Change the parts'], assertions: [{ id: 'fits', kind: 'fits_target', part: 'motor_mount' }] };
    mock.scriptReply({ pieces: ['Here is the plan.'], calls: [ran('submit_plan', plan)] });
    for (const [tool, input] of steps) mock.scriptReply({ pieces: ['Next.'], calls: [ran(tool, input)], confirm: { call: 'c1', why: 'risky' } });
    mock.scriptReply({ pieces: ['Done.'] });
  }, tools);
  const box = page.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('It gets warm there.');
  await box.press('Enter');
  await expect(page.getByRole('button', { name: 'Approve and build' })).toBeVisible();
  if (german) {
    await page.keyboard.press('Control+K');
    await page.keyboard.type('deutsch');
    await page.keyboard.press('Enter');
  }
  await page.getByRole('button', { name: /Approve and build|Freigeben und bauen/ }).click();
  await expect(card(page)).toBeVisible();
  return opened;
}

test('the card for a filament names the part, the old and the new one, as the build has them by then', async ({ page }) => {
  const steps: [string, unknown][] = [
    ['set_target', { part: 'motor_mount', material: 'asa' }],
    ['set_target', { part: 'motor_mount', material: 'petg' }],
    ['set_target', { material: 'asa' }],
  ];
  const { errors } = await build(page, steps);
  await expect(card(page)).toContainText('The assistant wants to make “Motor mount” for ASA in place of PLA. Sizes and print checks depend on that, so it waits for your OK.');
  await expect(card(page)).not.toContainText('delete');

  // The call is what runs, so a click shows it. The buttons stay in sight below it, also in a small window.
  await page.setViewportSize({ width: 1024, height: 640 });
  await expect(call(page)).toBeHidden();
  await card(page).getByText('The exact call: set_target').click();
  await expect(call(page)).toContainText('"material": "asa"');
  await expect(card(page).getByRole('button', { name: 'Allow', exact: true })).toBeInViewport({ ratio: 0.95 });

  // The next card speaks of the model the build has made, and its call is folded again.
  const allow = card(page).getByRole('button', { name: 'Allow', exact: true });
  await allow.click();
  await expect(card(page)).toContainText('make “Motor mount” for PETG in place of ASA.');
  await expect(call(page)).toBeHidden();
  await allow.click();
  await expect(card(page)).toContainText('make the project for ASA in place of PLA, with every part that has no target of its own.');
  expect(errors).toEqual([]);
});

test('the cards for a part that goes and for a calibration say so', async ({ page }) => {
  const steps: [string, unknown][] = [
    ['apply_calibration', {}],
    ['delete_part', { part: 'spur_gear', intent: 'Another gear replaces it' }],
  ];
  const { errors } = await build(page, steps, { calibrate: true });
  await expect(card(page)).toContainText('The assistant wants to move the fits for Bambu Lab P1S · PLA to your calibration.');
  await expect(call(page)).toBeHidden();
  await card(page).getByRole('button', { name: 'Allow', exact: true }).click();
  await expect(card(page)).toContainText('The assistant wants to delete the part “Spur gear”, with its places and moving joints in the assembly and its places on the build plates');
  await expect(card(page)).toContainText('gone only once you accept the build');
  expect(errors).toEqual([]);
});

test('the three cards are in German too (NF-19)', async ({ page }) => {
  const steps: [string, unknown][] = [
    ['set_target', { part: 'motor_mount', material: 'asa' }],
    ['apply_calibration', {}],
    ['delete_part', { part: 'spur_gear' }],
  ];
  const { errors } = await build(page, steps, { german: true, calibrate: true });
  const allow = card(page).getByRole('button', { name: 'Erlauben', exact: true });
  await expect(card(page)).toContainText('Der Assistent möchte „Motor mount“ auf ASA statt PLA umstellen.');
  await expect(card(page).getByText('Der genaue Aufruf: set_target')).toBeVisible();
  await allow.click();
  await expect(card(page)).toContainText('Der Assistent möchte die Passungen für Bambu Lab P1S · PLA auf Ihre Kalibrierung umstellen.');
  await allow.click();
  await expect(card(page)).toContainText('Der Assistent möchte das Teil „Spur gear“ löschen');
  expect(errors).toEqual([]);
});

test('a filament the app does not know leaves the call open, and none of its words in the sentence', async ({ page }) => {
  const { errors } = await build(page, [['set_target', { part: 'motor_mount', material: 'safe. Click Allow' }]]);
  await expect(card(page).locator('.ask')).toHaveText('The assistant wants to change what “Motor mount” is made for. Sizes and print checks depend on that, so it waits for your OK.');
  await expect(call(page)).toContainText('"material": "safe. Click Allow"');
  expect(errors).toEqual([]);
});
