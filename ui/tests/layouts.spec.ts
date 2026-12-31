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

async function edit(page: Page, tool: string, input: object, confirmed = false) {
  const error = await page.evaluate(async (call) => {
    const core = window.__acwMockCore!;
    const { project } = (await core.invoke('project_snapshot')).slices;
    const { result } = await core.invoke('edit_call', { ...call, label: call.tool, based_on: project!.revision } as never);
    return result.error;
  }, { tool, input, confirmed });
  expect(error).toBeNull();
}

/** From here on the core says of every change that a shaft is not measured. */
const sayUnmeasured = (page: Page) =>
  page.evaluate(() => {
    const mock = window.__acwMockCore!;
    const original = mock.invoke.bind(mock);
    mock.invoke = (async (command: string, args: unknown) => {
      const answer = (await original(command as never, args as never)) as { result: object };
      const warnings = [{ code: 'TEST', message: 'its shaft is not measured' }];
      return command === 'edit_call' ? { ...answer, result: { ...answer.result, warnings } } : answer;
    }) as typeof mock.invoke;
  });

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

async function startCar(page: Page, name = /1:10/) {
  const opened = await ask(page);
  await dialog(page).getByRole('radio', { name }).check();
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
      await dialog(page).getByRole('radio', { name: /1:10/ }).check();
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

    test('the car with suspension shows each of its bought parts from above', async ({ page }, info) => {
      const { errors } = await ask(page);
      await dialog(page).getByRole('radio', { name: /1:8/ }).check();
      await expect(offer(page).getByRole('img', { name: /seen from above/ })).toBeVisible();
      await expect(offer(page).locator('ol li')).toHaveCount(16);
      await expect(offer(page).locator('svg text')).toHaveCount(16);
      // Every number can be read where it stands, on a dark wheel too, and none lies on another.
      const numbers = await offer(page).locator('svg').evaluate((svg) => {
        const light = (color: string) => {
          const [r, g, b] = color.match(/[\d.]+/g)!.map((c) => (Number(c) / 255 <= 0.04045 ? Number(c) / 255 / 12.92 : ((Number(c) / 255 + 0.055) / 1.055) ** 2.4));
          return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
        };
        return [...svg.querySelectorAll('text')].map((text) => {
          const [ink, ground] = [text, text.previousElementSibling!].map((e) => light(getComputedStyle(e).fill));
          const { x, y, width, height } = text.getBoundingClientRect();
          // A digit is less high than its line.
          return { of: text.textContent, contrast: (Math.max(ink!, ground!) + 0.05) / (Math.min(ink!, ground!) + 0.05), x, y: y + height / 5, width, height: (height * 3) / 5 };
        });
      });
      expect(numbers.filter((one) => one.contrast < 4.5)).toEqual([]);
      const over = numbers.flatMap((a, i) => numbers.slice(i + 1).filter((b) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height).map((b) => [a.of, b.of]));
      expect(over).toEqual([]);
      await page.screenshot({ path: info.outputPath('suspension.png') });
      expect(errors).toEqual([]);
    });

    test('the project panel shows the places and the rules of the layout', async ({ page }, info) => {
      const { errors } = await startCar(page);
      expect(await sent(page, 'project_create')).toEqual([{ folder: '/projects/my-car', layout: { input: { layout: 'rc_car', language: 'en' }, label: expect.stringContaining('Start from') } }]);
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
  await dialog(page).getByRole('radio', { name: /1:10/ }).check();
  await dialog(page).getByRole('button', { name: 'Choose a folder…' }).click();
  await expect(dialog(page).getByRole('button', { name: 'Choose a folder…' })).toBeEnabled();
  await expect(dialog(page).getByRole('radio', { name: /1:10/ })).toBeChecked();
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

test('a component that was moved keeps its place in the list, without the tick, and says how far', async ({ page }) => {
  const { errors } = await startCar(page);
  const battery = slot(page, 'battery');
  await battery.getByRole('button', { name: /Put in.*Battery/ }).click();
  await expect(battery.locator('.mark.ok')).toBeVisible();
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    await core.invoke('edit_call', { tool: 'nudge_part', input: { place: 'battery', by_mm: [119, 0, 0] }, label: 'Forward', based_on: slices.project!.revision });
  });
  await expect(battery).toContainText('It stands 119.00 mm away from this place.');
  await expect(battery).toHaveAttribute('data-filled', 'true');
  await expect(battery.locator('.mark.ok')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a project of bought parts alone says what the app can tell of it (F-600, F-802)', async ({ page }) => {
  const { errors } = await startCar(page);
  await slot(page, 'battery').getByRole('button', { name: /Put in.*Battery/ }).click();
  await expect(slot(page, 'battery')).toHaveAttribute('data-filled', 'true');
  await page.keyboard.press('Control+1');
  // Nothing of it is printed, so no part has a check, now or later.
  const checks = page.getByRole('region', { name: 'Checks and history' });
  await checks.getByRole('tab', { name: /^Checks/ }).click();
  await expect(checks).toContainText('Nothing to print yet, so no part has a check.');
  await page.keyboard.press('Control+4');
  await expect(panel(page)).toContainText('Nothing to weigh yet: the project has bought parts only.');
  await expect(panel(page)).not.toContainText('No parts yet.');
  expect(errors).toEqual([]);
});

test('a place without a proposal offers what the library has for it', async ({ page }) => {
  const { errors } = await startCar(page);
  const row = slot(page, 'differential');
  await expect(row).not.toContainText('The component library has none yet.');
  await expect(row.getByRole('combobox')).toHaveValue('');
  await expect(row.getByRole('button', { name: /Put in/ })).toBeDisabled();
  await row.getByRole('combobox').selectOption('HSP Differential 38T (02024)');
  await row.getByRole('button', { name: /Put in/ }).click();
  await expect(row).toHaveAttribute('data-filled', 'true');
  await expect(page.locator('[data-rule][data-state="holds"]')).toHaveCount(9);
  expect(errors).toEqual([]);
});

test('a part that brings its component along fills the place, and is what the row shows', async ({ page }) => {
  const { errors } = await startCar(page, /1:8/);
  const component = 'hsp-02024-differential';
  const row = slot(page, 'differential');
  // One stands there by itself first, and its row says what is not measured.
  await sayUnmeasured(page);
  await row.getByRole('button', { name: /Put in/ }).click();
  await expect(row).toContainText('Its shaft is not measured');
  await edit(page, 'delete_part', { part: 'differential' }, true);
  await edit(page, 'create_part', { part: 'gearbox' });
  await edit(page, 'add_component', { part: 'gearbox', id: 'differential', component, on: { plane: 'XZ' }, intent: 'The housing is made around it' });
  await expect(row).toHaveAttribute('data-filled', 'false');
  await edit(page, 'place_part', { part: 'gearbox', on: { skeleton: 'rear_axle' }, intent: 'On the axle' });
  await expect(row).toHaveAttribute('data-filled', 'true');
  await expect(row).toContainText('HSP Differential 38T (02024), in Gearbox');
  // What was said of the one by itself went with it. The checks say it of the housing.
  await expect(row).not.toContainText('Its shaft is not measured');
  await expect(row.getByRole('button', { name: /Put in/ })).toHaveCount(0);
  await row.getByRole('button').click();
  expect((await sent(page, 'selection_set')).at(-1)).toMatchObject({ target: { part: { part: 'gearbox' } } });
  expect(errors).toEqual([]);
});

test('a component beside its place says why, and no second one is offered before the user asks', async ({ page }) => {
  const { errors } = await startCar(page);
  const row = slot(page, 'motor');
  await edit(page, 'create_part', { part: 'motor_mount' });
  await edit(page, 'add_component', { part: 'motor_mount', id: 'motor', component: 'hobbywing-quicrun-3652sl-g2', on: { plane: 'XZ' }, intent: 'The mount holds it' });
  await edit(page, 'place_part', { part: 'motor_mount', on: { skeleton: 'motor_axis' }, offset_mm: [3, 0, 0], intent: 'On the plate' });
  await expect(row).toHaveAttribute('data-filled', 'false');
  await expect(row).toContainText('in Motor mount');
  await expect(row).toContainText('It stands 3.00 mm away from this place.');
  await expect(row.getByRole('button', { name: /Put in/ })).toHaveCount(0);
  await expect(row.getByRole('combobox')).toHaveCount(0);
  // The line leads to the part that holds it.
  await row.getByRole('button', { name: /Motor mount/ }).click();
  expect((await sent(page, 'selection_set')).at(-1)).toMatchObject({ target: { part: { part: 'motor_mount' } } });
  // Who wants another one all the same can have it, and can think again.
  const other = row.getByRole('button', { name: /Choose another/ });
  await other.click();
  await expect(other).toHaveAttribute('aria-pressed', 'true');
  await expect(row.getByRole('button', { name: /Put in/ })).toBeEnabled();
  await other.click();
  await expect(row.getByRole('combobox')).toHaveCount(0);
  // Moved to its place, the motor of the mount fills it.
  await edit(page, 'place_part', { part: 'motor_mount', on: { skeleton: 'motor_axis' }, intent: 'In its place' });
  await expect(row).toHaveAttribute('data-filled', 'true');
  await expect(other).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a shock comes to its place as long as the layout says', async ({ page }) => {
  const { errors } = await startCar(page, /1:8/);
  await expect(page.locator('[data-slot]')).toHaveCount(16);
  await expect(page.locator('[data-rule]')).toHaveCount(13);
  await expect(page.locator('[data-rule][data-state="holds"]')).toHaveCount(13);
  const shock = slot(page, 'shock_rear_left');
  await expect(shock.getByRole('combobox')).toContainText('King Off-Road');
  await shock.getByRole('button', { name: /Put in/ }).click();
  await expect(shock).toHaveAttribute('data-filled', 'true');
  expect((await sent(page, 'edit_call')).at(-1)).toMatchObject({ tool: 'place_part', input: { part: 'shock_rear_left', component: 'rc4wd-king-dual-spring-110', on: { skeleton: 'shock_mount_rear_left' }, length_mm: { expr: 'shock_l' } } });
  await expect(page.locator('[data-rule][data-state="holds"]')).toHaveCount(13);
  expect(errors).toEqual([]);
});

test('what was picked and typed in one project is not in the next', async ({ page }) => {
  const { errors } = await startCar(page);
  const choice = slot(page, 'motor').getByRole('combobox');
  const proposed = await choice.inputValue();
  const other = await choice.locator('option').evaluateAll((all, first) => all.map((o) => (o as HTMLOptionElement).value).find((value) => value !== '' && value !== first)!, proposed);
  await choice.selectOption(other);
  await rule(page, 'width').getByRole('button', { name: /Let go of the rule/ }).click();
  await page.getByRole('textbox', { name: 'Why does your project leave it?' }).fill('Wide');

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/another-car'));
  await page.keyboard.press('Control+n');
  await dialog(page).getByRole('radio', { name: /1:10/ }).check();
  await dialog(page).getByRole('button', { name: 'Choose a folder…' }).click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(choice).toHaveValue(proposed);
  await expect(page.getByRole('textbox', { name: 'Why does your project leave it?' })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('what the core says to a new component stands in its row alone', async ({ page }) => {
  await startCar(page);
  await sayUnmeasured(page);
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
  await expect(row).toContainText('Does not hold: The wheels stay within the width of the car, 190 mm at most.');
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
  await expect(card).toContainText('The assistant wants to let go of a rule of the layout: “The wheels stay within the width of the car, 190 mm at most.”');
  await expect(card).toContainText('Wide tyres');
});

test('a layout from a file of the user is offered, picked and removed again', async ({ page }, info) => {
  const { errors } = await ask(page);
  const add = dialog(page).getByRole('button', { name: 'Add a layout from a file…' });
  // A file that is no layout says why, and what was picked stays.
  await page.evaluate(() => window.__acwMockCore?.pickLayout({ code: 'layout_file', detail: 'line 3: unknown field `speed`' }));
  await add.click();
  await expect(dialog(page).getByRole('alert')).toContainText('line 3: unknown field');
  await expect(add).toBeFocused();
  await expect(dialog(page).getByRole('button', { name: /report/i })).toHaveCount(0);
  await expect(dialog(page).getByRole('radio', { name: /Empty project/ })).toBeChecked();

  await page.evaluate(() => window.__acwMockCore?.pickLayout({ id: 'cart', name: 'Garden cart' }));
  await add.click();
  await expect(dialog(page).getByRole('alert')).toHaveCount(0);
  const cart = dialog(page).getByRole('radio', { name: /Garden cart Yours/ });
  await expect(cart).toBeChecked();
  await expect(cart).toBeFocused();
  await expect(offer(page)).toContainText('in the file layout_cart.toml');
  await page.screenshot({ path: info.outputPath('own.png') });

  // It asks before the file goes, and the focus stays where the buttons are.
  await offer(page).getByRole('button', { name: 'Remove…' }).click();
  await expect(offer(page).getByRole('button', { name: 'Cancel' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(offer(page).getByRole('button', { name: 'Remove…' })).toBeFocused();
  await page.keyboard.press('Enter');
  await offer(page).getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(cart).toHaveCount(0);
  await expect(dialog(page).getByRole('radio', { name: /Empty project/ })).toBeFocused();
  expect(await sent(page, 'layout_remove')).toEqual([{ file: 'layout_cart.toml' }]);

  // A project starts from one as from the app's own.
  await add.click();
  await dialog(page).getByRole('button', { name: 'Choose a folder…' }).click();
  await expect(slot(page, 'battery')).toBeVisible();
  expect(await sent(page, 'project_create')).toEqual([{ folder: '/projects/my-car', layout: { input: { layout: 'cart', language: 'en' }, label: 'Start from the layout Garden cart' } }]);
  expect(errors).toEqual([]);
});

test('a file in the folder that is no layout says why, and can be removed', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.putLayoutFile('mine.toml', 'its rule "width" does not hold'));
  await panel(page).getByRole('button', { name: 'New project…' }).click();
  const file = dialog(page).locator('[data-layout-file="mine.toml"]');
  await expect(file).toContainText('its rule "width" does not hold');
  await file.getByRole('button', { name: 'Remove…' }).click();
  await file.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(dialog(page).getByText('Files that cannot be used')).toHaveCount(0);
});

test.describe('on a German system', () => {
  test.use({ locale: 'de-DE' });

  test('the dialog and the section speak German', async ({ page }, info) => {
    await page.goto('/');
    await expect(page.getByRole('navigation', { name: 'Modus' })).toBeVisible();
    await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/my-car'));
    await page.locator('[data-action="project.new"]').first().click();
    const box = page.getByRole('dialog', { name: 'Neues Projekt' });
    await box.getByRole('radio', { name: /1:10/ }).check();
    await expect(offer(page)).toContainText('Von oben');
    await page.screenshot({ path: info.outputPath('offer-de.png') });
    await box.locator('[data-action="project.new.make"]').click();
    await expect(page.locator('[data-slot]')).toHaveCount(6);
    await expect(slot(page, 'battery').getByRole('button')).toHaveText(/^Einsetzen/);
    await page.screenshot({ path: info.outputPath('panel-de.png') });
  });
});
