import { expect, type Page, test } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { makeEmpty, open } from './app';

// A project that starts from a layout, against the mocked core (F-413): the
// dialog that offers it, the places it has for bought parts and its rules.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project' });
const dialog = (page: Page) => page.getByRole('dialog', { name: 'New project' });
const offer = (page: Page) => page.getByTestId('layout-offer');
const slot = (page: Page, id: string) => page.locator(`[data-slot="${id}"]`);
const rule = (page: Page, id: string) => page.locator(`[data-rule="${id}"]`);
const sent = (page: Page, command: CommandName) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);

async function ask(page: Page) {
  const opened = await open(page);
  // By hand means with no model to help.
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder('/projects/my-car');
  });
  await panel(page).getByRole('button', { name: 'New project…' }).click();
  await expect(dialog(page)).toBeVisible();
  return opened;
}

async function startCar(page: Page) {
  const opened = await ask(page);
  await dialog(page).getByRole('radio', { name: /1:7/ }).check();
  await dialog(page).getByRole('button', { name: 'Choose a folder…' }).click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(slot(page, 'battery')).toBeVisible();
  return opened;
}

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('a new project offers a layout with its picture and what it needs', async ({ page }, info) => {
      const { errors, outside } = await ask(page);
      // An empty one is the start, and nothing is made before the folder is chosen.
      await expect(dialog(page).getByRole('radio', { name: /Empty project/ })).toBeChecked();
      await expect(dialog(page).getByRole('radio', { name: /Empty project/ })).toBeFocused();
      await expect(offer(page)).toHaveCount(0);
      await dialog(page).getByRole('radio', { name: /1:7/ }).check();
      await expect(offer(page).getByRole('img', { name: /seen from above/ })).toBeVisible();
      await expect(offer(page).locator('ol li')).toHaveCount(6);
      await expect(offer(page).locator('svg text')).toHaveCount(6);
      await offer(page).getByText('Where the proportions come from').click();
      await expect(offer(page).locator('.url').first()).toContainText('https://');
      // A source is a text: the app opens no page of its own (NF-11).
      await expect(offer(page).getByRole('link')).toHaveCount(0);
      const cut = await dialog(page).evaluate((box) => [...box.querySelectorAll('p, span, li, h2, h3, button')].filter((e) => e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent));
      expect(cut).toEqual([]);
      expect(await sent(page, 'project_create')).toEqual([]);
      await page.screenshot({ path: info.outputPath('offer.png') });
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });

    test('the project panel shows the places and the rules of the layout', async ({ page }, info) => {
      const { errors } = await startCar(page);
      expect(await sent(page, 'project_create')).toEqual([{ folder: '/projects/my-car', layout: { input: { layout: 'f1_pan_car', language: 'en' }, label: expect.stringContaining('Start from') } }]);
      await expect(page.locator('[data-slot]')).toHaveCount(6);
      await expect(page.locator('[data-rule]')).toHaveCount(9);
      await expect(page.locator('[data-rule][data-state="holds"]')).toHaveCount(9);
      // Its skeleton is in Assemble mode, and its open questions are in the plan.
      await expect(page.getByRole('button', { name: 'Assemble', exact: true })).toHaveAttribute('aria-pressed', 'true');
      await expect(panel(page)).toContainText('rear_axle');
      await expect(page.getByRole('button', { name: 'Plan', exact: true })).toBeVisible();
      await page.screenshot({ path: info.outputPath('panel.png') });
      // What the user began to write stays through the modes that show it.
      await rule(page, 'width').getByRole('button', { name: /Let go of the rule/ }).click();
      await page.getByRole('textbox', { name: 'Why does your project leave it?' }).fill('Wide');
      await page.getByRole('button', { name: 'Design', exact: true }).click();
      await expect(panel(page)).toContainText('No parts yet.');
      await expect(page.getByRole('textbox', { name: 'Why does your project leave it?' })).toHaveValue('Wide');
      expect(errors).toEqual([]);
    });
  });
}

test('an empty project has no layout, and Escape makes none', async ({ page }) => {
  await ask(page);
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  expect(await sent(page, 'project_create')).toEqual([]);
  await panel(page).getByRole('button', { name: 'New project…' }).click();
  await makeEmpty(page);
  await expect(panel(page)).toContainText('No parts yet.');
  await expect(page.locator('[data-slot]')).toHaveCount(0);
  expect(await sent(page, 'project_create')).toEqual([{ folder: '/projects/my-car' }]);
});

test('whoever picks no folder can choose something else', async ({ page }) => {
  await ask(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder(null));
  await dialog(page).getByRole('radio', { name: /1:7/ }).check();
  await dialog(page).getByRole('button', { name: 'Choose a folder…' }).click();
  await expect(dialog(page).getByRole('button', { name: 'Choose a folder…' })).toBeEnabled();
  await expect(dialog(page).getByRole('radio', { name: /1:7/ })).toBeChecked();
  expect(await sent(page, 'project_create')).toEqual([]);
});

test('a place takes the component that is chosen, in one step', async ({ page }) => {
  const { errors } = await startCar(page);
  const battery = slot(page, 'battery');
  await expect(battery.getByRole('combobox')).toContainText('(proposed)');
  await battery.getByRole('button', { name: /Put in.*Battery/ }).click();
  await expect(battery).toHaveAttribute('data-filled', 'true');
  // The focus stays in the row, and a click selects the part in the view.
  await expect(battery.getByRole('button')).toBeFocused();
  await battery.getByRole('button').click();
  await expect(page.getByRole('complementary', { name: 'Inspector' }).or(page.getByRole('tabpanel')).first()).toBeVisible();
  await page.keyboard.press('Control+z');
  await expect(battery).toHaveAttribute('data-filled', 'false');
  expect(errors).toEqual([]);
});

test('what the core says to a new component stands in its row alone', async ({ page }) => {
  await startCar(page);
  await page.evaluate(() => {
    const mock = window.__acwMockCore!;
    const original = mock.invoke.bind(mock);
    mock.invoke = (async (command: string, args: unknown) => {
      const answer = (await original(command as never, args as never)) as { result: object };
      const warnings = [{ code: 'TEST', message: 'its shaft is not measured' }];
      return command === 'edit_call' ? { ...answer, result: { ...answer.result, warnings } } : answer;
    }) as typeof mock.invoke;
  });
  // The motor's place and the rule about it have the same id.
  await expect(rule(page, 'motor')).toBeVisible();
  await slot(page, 'motor').getByRole('button', { name: /Put in/ }).click();
  await expect(slot(page, 'motor')).toContainText('Its shaft is not measured');
  await expect(panel(page).getByText('Its shaft is not measured')).toHaveCount(1);
});

test('a size that breaks a rule goes through, and says so beside the rule', async ({ page }) => {
  const { errors } = await startCar(page);
  await page.evaluate(() => window.__acwMockCore!.invoke('edit_call', { tool: 'set_parameter', input: { name: 'rear_track', value: '260 mm' }, label: 'Wider', based_on: 1 }));
  await expect(rule(page, 'width')).toHaveAttribute('data-state', 'missed');
  await expect(rule(page, 'width')).toContainText('may be at most');
  await expect(rule(page, 'width').getByRole('img', { name: 'Does not hold' })).toBeVisible();

  // The checks of the assembly say so too, and lead there.
  const row = page.locator('[data-check="layout"]');
  await expect(row).toContainText('Does not hold: The wheels stay within the width of the car, 271 mm at most.');
  await expect(page.locator('[data-check="later"]')).toHaveCount(0);
  await page.getByRole('button', { name: 'Print prep', exact: true }).click();
  await page.getByRole('tab', { name: 'Checks' }).click();
  await row.getByRole('button', { name: 'Show…' }).click();
  await expect(rule(page, 'width')).toBeFocused();

  // Letting go of it asks why, and shows the reason.
  await rule(page, 'width').getByRole('button', { name: /Let go of the rule/ }).click();
  const form = rule(page, 'width').getByRole('form', { name: 'Let go of the rule' });
  await expect(form.getByRole('textbox')).toBeFocused();
  await expect(form.getByRole('button', { name: 'Let go of it' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);
  await expect(rule(page, 'width').getByRole('button', { name: /Let go of the rule/ })).toBeFocused();
  await page.keyboard.press('Enter');
  await form.getByRole('textbox').fill('Wide tyres');
  await page.keyboard.press('Enter');
  await expect(rule(page, 'width')).toHaveAttribute('data-state', 'left');
  await expect(rule(page, 'width')).toContainText('You let go of it: Wide tyres');
  await expect(rule(page, 'width').getByRole('button', { name: /Keep the rule again/ })).toBeFocused();

  // Kept again, it is checked again.
  await page.keyboard.press('Enter');
  await expect(rule(page, 'width')).toHaveAttribute('data-state', 'missed');
  expect(errors).toEqual([]);
});

test('the assistant asks before it lets go of a rule, and names the rule', async ({ page }) => {
  await startCar(page);
  await page.evaluate(() => {
    const mock = window.__acwMockCore!;
    mock.connectModel('claude-sonnet-5-5');
    const input = { rule: 'width', keep: false, why: 'Wide tyres' };
    mock.scriptReply({
      pieces: ['First the rule.'],
      calls: [{ id: 'c1', tool: 'set_layout_rule@1', input, state: 'ok' as const, code: null, detail: null }],
      confirm: { call: 'c1', why: 'risky' },
    });
  });
  // Assemble mode opens with the inspector before it.
  await page.getByRole('tab', { name: 'Assistant' }).click();
  const box = page.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Make the car wider.');
  await box.press('Enter');
  const card = page.getByRole('group', { name: 'A tool waits for your OK' });
  await expect(card).toContainText('The assistant wants to let go of a rule of the layout: “The wheels stay within the width of the car, 271 mm at most.”');
  await expect(card).toContainText('Wide tyres');
});

test.describe('on a German system', () => {
  test.use({ locale: 'de-DE' });

  test('the dialog and the section speak German', async ({ page }, info) => {
    await page.goto('/');
    await expect(page.getByRole('navigation', { name: 'Modus' })).toBeVisible();
    await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/my-car'));
    await page.locator('[data-action="project.new"]').first().click();
    const box = page.getByRole('dialog', { name: 'Neues Projekt' });
    await box.getByRole('radio', { name: /1:7/ }).check();
    await expect(offer(page)).toContainText('Von oben');
    await page.screenshot({ path: info.outputPath('offer-de.png') });
    await box.locator('[data-action="project.new.make"]').click();
    await expect(page.locator('[data-slot]')).toHaveCount(6);
    await expect(slot(page, 'battery').getByRole('button')).toHaveText(/^Einsetzen/);
    await page.screenshot({ path: info.outputPath('panel-de.png') });
  });
});
