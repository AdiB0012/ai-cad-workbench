import { expect, test, type Locator, type Page } from '@playwright/test';
import { open } from './app';

// The car's steering in Assemble mode (F-412): a form that finds the king
// pins, the rear axle and the rack by itself, the picture from above at full
// lock, and the steering that stays in the panel. The project is the neutral
// car with suspension of the layouts (F-413).

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const joints = (page: Page) => project(page).getByRole('region', { name: 'Joints' });
const form = (page: Page, title: string) => joints(page).getByRole('group', { name: title, exact: true });
const picture = (page: Page) => joints(page).getByRole('img', { name: /^Seen from above at full lock/ });
const fact = (page: Page, id: string) => joints(page).locator(`[data-fact="${id}"] dd`);
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });

/** The car with suspension, in Assemble mode, with its form for a new steering open. */
async function openForm(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder('/projects/my-car');
  });
  await project(page).getByRole('button', { name: 'New project…' }).click();
  const dialog = page.getByRole('dialog', { name: 'New project' });
  await dialog.getByRole('radio', { name: /1:8/ }).check();
  await dialog.getByRole('button', { name: 'Choose a folder…' }).click();
  await expect(dialog).toHaveCount(0);
  await joints(page).getByRole('button', { name: 'Work out a steering…' }).click();
  await expect(form(page, 'New steering')).toBeVisible();
  return opened;
}

/** What of the panel is wider than its place. */
const cut = (page: Page) =>
  joints(page).evaluate((box) => [...box.querySelectorAll('p, span, label, dt, dd, summary, button, figcaption, h4')].filter((e) => e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent));

test('the form finds the car by itself, and the steering stays with its picture', async ({ page }, info) => {
  const { errors, outside } = await openForm(page);
  const card = form(page, 'New steering');
  await expect(card.getByLabel('Moved by', { exact: true })).toHaveValue('steering_line');
  await expect(card.getByLabel('Rods', { exact: true })).toHaveValue('kingpin_y - hinge_y');
  await expect(card.locator('summary').first()).toHaveText(/kingpin_front_left, kingpin_front_right, rear_axle/);
  // The core has answered before anything is made: the wheels, and the point they turn about.
  await expect(picture(page)).toHaveAccessibleName(/inner wheel turned by 30°, the outer one by 23\.67°/);
  await expect(card.locator('[data-turn] .centre')).toHaveCount(1);
  await page.screenshot({ path: info.outputPath('form.png') });
  // The picture and the lock are in view together.
  await expect(card.getByLabel('Lock', { exact: true })).toBeInViewport();
  await expect(picture(page)).toBeInViewport({ ratio: 1 });

  await card.getByLabel('Lock', { exact: true }).fill('20');
  await expect(picture(page)).toHaveAccessibleName(/inner wheel turned by 20°/);
  expect(await undo(page).isEnabled()).toBe(true);
  await card.getByRole('button', { name: 'Apply' }).click();
  await expect(card).toHaveCount(0);
  await expect(joints(page).locator('[data-steering="steering"] .value')).toHaveText('turns 20°');
  await expect(fact(page, 'lock')).toHaveText(/^20° inside, 16\.\d+° outside$/);
  await expect(picture(page)).toBeVisible();
  // Its lengths are parameters, and the ends of its rods stand in the skeleton.
  await expect(project(page).locator('[data-element="steering_rod_left"]')).toBeVisible();
  const names = await page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices.parameters.map((p) => p.name));
  expect(names).toEqual(expect.arrayContaining(['steering_arm', 'steering_lock', 'steering_travel']));
  await joints(page).locator('[data-steering]').scrollIntoViewIfNeeded();
  await page.screenshot({ path: info.outputPath('panel.png') });
  expect(await cut(page)).toEqual([]);

  await undo(page).click();
  await expect(joints(page).locator('[data-steering]')).toHaveCount(0);
  await expect(project(page).locator('[data-element="steering_rod_left"]')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a steering is changed and removed, and a lock that is too large is refused with the largest', async ({ page }) => {
  const { errors } = await openForm(page);
  await form(page, 'New steering').getByRole('button', { name: 'Apply' }).click();
  const row = joints(page).getByRole('button', { name: /^steering turns 30°/ });
  await row.click();
  const card = form(page, 'steering');
  // Its own picture is there once, and nothing is there to apply.
  await expect(picture(page)).toHaveCount(1);
  await expect(card.getByRole('button', { name: 'Apply' })).toBeDisabled();

  await card.getByLabel('Lock', { exact: true }).fill('58');
  await expect(card.getByText(/^Refused: Lock\./)).toHaveText(/The wheels cannot turn that far with this servo and these sizes\. The most is 52\.4°\./);
  await expect(picture(page)).toHaveCount(0);
  await card.getByLabel('Lock', { exact: true }).fill('30');
  await expect(picture(page)).toHaveCount(1);

  // A rocker has two holes in place of the rack's rods.
  await card.getByLabel('Moved by', { exact: true }).selectOption('kingpin_rear_left');
  await expect(card.getByLabel('Holes', { exact: true })).toHaveValue('20');
  await expect(card.getByLabel('Rods', { exact: true })).toHaveCount(0);
  await card.getByLabel('Moved by', { exact: true }).selectOption('steering_line');

  // The king pins lean about their two ball joints.
  await card.getByText('How the wheels stand').click();
  await card.getByLabel('Camber', { exact: true }).fill('-1.5');
  await expect(card.getByLabel('Lower ball', { exact: true })).toHaveCount(0);
  await card.getByLabel('Caster', { exact: true }).fill('8');
  await expect(card.getByLabel('Lower ball', { exact: true })).toHaveValue('lower_hinge_left');
  await card.getByRole('button', { name: 'Apply' }).click();
  await expect(card).toHaveCount(0);

  await row.click();
  await expect(form(page, 'steering').getByLabel('Caster', { exact: true })).toHaveValue('8');
  await form(page, 'steering').getByRole('button', { name: 'Remove' }).click();
  await expect(joints(page).locator('[data-steering]')).toHaveCount(0);
  await undo(page).click();
  await expect(joints(page).locator('[data-steering]')).toHaveCount(1);
  expect(errors).toEqual([]);
});

test('a steering that is opened again does not say that its servo is missing', async ({ page }) => {
  const { errors } = await openForm(page);
  await form(page, 'New steering').getByRole('button', { name: 'Cancel' }).click();
  await page.locator('[data-slot="servo"]').getByRole('button', { name: /^Put in/ }).click();
  await expect(page.locator('[data-slot="servo"]')).toHaveAttribute('data-filled', 'true');
  await joints(page).getByRole('button', { name: 'Work out a steering…' }).click();
  const servo = (card: string) => form(page, card).getByRole('combobox', { name: 'Servo', exact: true });
  await expect(servo('New steering').locator('option:checked')).toHaveText('Servo');
  await form(page, 'New steering').getByRole('button', { name: 'Apply' }).click();
  // With a steering in the list nobody has to be told what a joint is.
  await expect(joints(page).locator('[data-steering]')).toBeVisible();
  await expect(joints(page)).not.toContainText('No joints yet.');
  await joints(page).getByRole('button', { name: /^steering turns 30°/ }).click();
  await expect(servo('steering').locator('option:checked')).toHaveText('as before');
  const turn = form(page, 'steering').getByLabel('Turns by', { exact: true });
  const was = await turn.inputValue();
  await servo('steering').selectOption('servo');
  await expect(turn).toHaveValue('');
  await servo('steering').selectOption('');
  await expect(turn).toHaveValue(was);
  expect(errors).toEqual([]);
});

test('a ready-made front upright takes its arm from the steering (F-404)', async ({ page }, info) => {
  const { errors } = await openForm(page);
  await form(page, 'New steering').getByRole('button', { name: 'Apply' }).click();
  await expect(joints(page).locator('[data-steering]')).toBeVisible();
  await page.keyboard.press('ControlOrMeta+k');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('ready-made part: front upright');
  await page.keyboard.press('Enter');
  const card = page.getByRole('dialog', { name: 'Front upright', exact: true });
  const steering = card.getByRole('combobox', { name: 'Steering', exact: true });
  const [arm, angle] = ['Arm length', 'Arm leans in'].map((name) => card.getByRole('textbox', { name, exact: true })) as [Locator, Locator];
  const values = async () => (await arm.inputValue()) + ' ' + (await angle.inputValue());
  await expect(steering).toHaveText(/Steering/);
  await expect(card).toContainText('It is the left one.');
  for (const one of [arm, angle]) await expect(one).toHaveAccessibleDescription('From the steering');
  const given = await values();
  await page.screenshot({ path: info.outputPath('upright.png') });

  // An angle has its own unit, slider and bounds.
  await angle.fill('40');
  await expect(angle).toHaveAccessibleDescription('It can be -25° to 35°.');
  await angle.fill('12,5');
  await expect(card.getByRole('slider', { name: 'Arm leans in', exact: true })).toHaveAttribute('aria-valuetext', '12.5°');
  // Without the steering the part has its own arm, and with it that of the steering again.
  await steering.selectOption('none');
  await expect(arm).toHaveValue('28');
  await expect(angle).toHaveValue('0');
  await steering.selectOption('steering');
  await expect.poll(values).toBe(given);

  await card.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(card).toHaveCount(0);
  const kept = await page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices.parameters.map((p) => [p.name, p.expression]));
  expect(Object.fromEntries(kept)).toMatchObject({ front_upright_arm: 'steering_arm', front_upright_angle: 'steering_angle', front_upright_steer_z: 'steering_rise' });
  expect(errors).toEqual([]);
});

test('the form and what it says fit the panel in German too (NF-19)', async ({ page }, info) => {
  const { errors } = await openForm(page);
  await form(page, 'New steering').getByRole('button', { name: 'Apply' }).click();
  await expect(joints(page).locator('[data-steering]')).toBeVisible();
  await page.keyboard.press('Control+k');
  await page.getByRole('dialog').getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  const panel = page.getByRole('complementary', { name: 'Projekt', exact: true });
  const section = panel.getByRole('region', { name: 'Gelenke' });
  await expect(section.locator('[data-fact="lock"] dd')).toHaveText('30° innen, 23,67° außen');
  await section.locator('[data-steering] .name').click();
  await section.getByText('Wie die Räder stehen').click();
  await section.getByLabel('Einschlag', { exact: true }).fill('59');
  await expect(section.getByText(/Höchstens sind es 52,4°/)).toBeVisible();
  await page.screenshot({ path: info.outputPath('german.png') });
  const wide = await section.evaluate((box) => [...box.querySelectorAll('p, span, label, dt, dd, summary, button, figcaption, h4')].filter((e) => e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent));
  expect(wide).toEqual([]);
  expect(errors).toEqual([]);
});
