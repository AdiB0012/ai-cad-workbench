import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open, steps } from './app';

// Hand edits (F-107, spec section 7, key interaction 4): a parameter's
// slider and expression, a feature's properties, suppressing and moving
// features. Each goes to the mocked core as a tool call through edit_call or
// edit_preview, and the window changes only by the patch that follows.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const properties = (page: Page) => panel(page).getByRole('region', { name: 'Properties' });

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  return opened;
}

function sent(page: Page, command: CommandName) {
  return page.evaluate(
    (c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [],
    command,
  );
}

async function history(page: Page) {
  await page.getByRole('tab', { name: 'History' }).click();
  return steps(page);
}

test('a slider drag previews the values and commits once on release', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const base = panel(page).getByRole('group', { name: 'base_t' });
  const slider = base.getByRole('slider', { name: 'Value of base_t' });
  // 0 to 8 mm on a 0.1 mm step.
  await expect(slider).toHaveAttribute('max', '8');
  await expect(slider).toHaveAttribute('step', '0.1');

  // The mouse reaches only what the panel shows: scroll the slider to it.
  await slider.scrollIntoViewIfNeeded();
  const box = await slider.boundingBox();
  if (!box) throw new Error('the slider has no box');
  const y = box.y + box.height / 2;
  const at = (value: number) => box.x + 8 + ((box.width - 16) * value) / 8;
  await page.mouse.move(at(4), y);
  await page.mouse.down();
  await page.mouse.move(at(5), y, { steps: 4 });
  // While the drag goes on, the core's answer for the newest value shows.
  await expect(base.getByText(/^Preview: \d/)).toBeVisible();
  await expect(base.getByRole('status')).toContainText('Used by Motor mount · Base');
  await page.mouse.move(at(6), y, { steps: 4 });
  await page.mouse.up();

  const expression = base.getByRole('textbox', { name: 'Expression of base_t' });
  await expect(expression).not.toHaveValue('4 mm');
  const committed = await expression.inputValue();
  expect(committed).toMatch(/^\d+(\.\d+)? mm$/);
  expect(Number.parseFloat(committed)).toBeGreaterThan(5);
  // Nothing changed while dragging; the release is one edit and one undo step.
  const calls = await sent(page, 'edit_call');
  expect(calls).toEqual([
    {
      tool: 'set_parameter',
      input: { name: 'base_t', value: committed },
      label: `Set base_t = ${committed}`,
      based_on: 0,
    },
  ]);
  expect((await sent(page, 'edit_preview')).length).toBeGreaterThan(0);
  await expect(await history(page)).toHaveText([`Set base_t = ${committed}`, 'Set plate_h', 'Set base_t']);
  // plate_h follows, as the core evaluates it.
  await expect(panel(page).getByRole('group', { name: 'plate_h' })).toContainText(
    `${(Number.parseFloat(committed) * 12).toFixed(2)} mm`,
  );
  await expect(base.getByText(/^Preview:/)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a slow core gets only the newest value of a drag (architecture, "Live edits")', async ({ page }) => {
  await openGearbox(page);
  const hold = () => page.evaluateHandle(() => window.__acwMockCore!.hold('edit_preview'));
  const previewed = async () =>
    (await sent(page, 'edit_preview')).map((args) => (args as { input: { value: string } }).input.value);
  const base = panel(page).getByRole('group', { name: 'base_t' });
  const slider = base.getByRole('slider', { name: 'Value of base_t' });
  const expression = base.getByRole('textbox', { name: 'Expression of base_t' });
  const set = (value: string) => expect.objectContaining({ input: { name: 'base_t', value } });
  // The mouse reaches only what the panel shows: scroll the slider to it.
  await slider.scrollIntoViewIfNeeded();
  const box = await slider.boundingBox();
  if (!box) throw new Error('the slider has no box');
  const y = box.y + box.height / 2;

  // The core works on the drag's first value until the mouse has come to its last.
  let answer = await hold();
  await page.mouse.move(box.x + box.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width - 10, y, { steps: 20 });
  const newest = `${await slider.inputValue()} mm`;
  await expect.poll(previewed).toEqual([expect.not.stringContaining(newest)]);

  // Then it gets the newest one, and none of those in between.
  await answer.evaluate((go) => go());
  await expect.poll(previewed).toEqual([expect.any(String), newest]);
  await page.mouse.up();
  await expect(expression).toHaveValue(newest);
  expect(await sent(page, 'edit_call')).toEqual([set(newest)]);

  // Let go while the core works on a value and a newer one waits: only the release goes in.
  answer = await hold();
  await page.mouse.move(box.x + box.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 4, y, { steps: 20 });
  const released = `${await slider.inputValue()} mm`;
  await expect.poll(previewed).toEqual([expect.any(String), newest, expect.not.stringContaining(released)]);
  await page.mouse.up();
  await answer.evaluate((go) => go());
  await expect(expression).toHaveValue(released);
  expect(await sent(page, 'edit_call')).toEqual([set(newest), set(released)]);
  expect(await previewed()).toHaveLength(3);
  await expect(base.getByText(/^Preview:/)).toHaveCount(0);
});

test('the keyboard moves a slider one step and commits it', async ({ page }) => {
  await openGearbox(page);
  const slider = panel(page).getByRole('slider', { name: 'Value of base_t' });
  await slider.focus();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('textbox', { name: 'Expression of base_t' })).toHaveValue('4.1 mm');
  expect(await sent(page, 'edit_call')).toEqual([expect.objectContaining({ input: { name: 'base_t', value: '4.1 mm' } })]);
  // The range follows the new value.
  await expect(slider).toHaveAttribute('max', '8.2');
});

test('an expression sets a parameter, and a refusal says why', async ({ page }) => {
  await openGearbox(page);
  const base = panel(page).getByRole('group', { name: 'base_t' });
  const expression = base.getByRole('textbox', { name: 'Expression of base_t' });

  await expression.fill('0 mm');
  await expression.press('Enter');
  await expect(base.getByRole('status')).toHaveText(
    'Refused: Motor mount · Base · Distance. It must be above zero, not 0 mm.',
  );
  await expect(base).toContainText('4.00 mm');

  await expression.fill('plate_h / 12 + 1 mm');
  await expression.press('Enter');
  await expect(base.getByRole('status')).toHaveText('Refused: These parameters depend on each other: base_t → base_t.');
  // A slip in typing is told where it was typed: no card offers to remove a feature, and none a problem report (F-107).
  await expect(page.getByRole('region', { name: 'Guided recovery' })).toHaveCount(0);

  await expression.fill('5 mm');
  await expression.press('Enter');
  await expect(base.getByRole('status')).toHaveCount(0);
  await expect(panel(page).getByRole('group', { name: 'plate_h' })).toContainText('60.00 mm');
  await expect(await history(page)).toHaveText(['Set base_t = 5 mm', 'Set plate_h', 'Set base_t']);
  expect((await sent(page, 'edit_call')).length).toBe(3);
});

test('a number without a unit is in the unit the parameter has, and one undo step', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const base = panel(page).getByRole('group', { name: 'base_t' });
  const expression = base.getByRole('textbox', { name: 'Expression of base_t' });
  await expression.fill('0.3');
  await expression.press('Enter');
  await expect(expression).toHaveValue('0.3 mm');
  await expect(base).toContainText('0.30 mm');
  await expect(await history(page)).toHaveText(['Set base_t = 0.3 mm', 'Set plate_h', 'Set base_t']);

  // Leaving the field sends it too, with a decimal comma, and nothing is sent twice.
  await expression.fill('2,5');
  await expression.press('Tab');
  await expect(expression).toHaveValue('2.5 mm');
  await expect(base).toContainText('2.50 mm');
  // The same number with its unit left out is the value it has.
  await expression.fill('2.5');
  await expression.press('Enter');
  await expect(expression).toHaveValue('2.5 mm');
  expect((await sent(page, 'edit_call')).map((call) => (call as { input: { value: string } }).input.value)).toEqual(['0.3 mm', '2.5 mm']);

  // In the field these keys edit its text, so they undo the model from outside it.
  await expression.blur();
  await page.keyboard.press('Control+z');
  await expect(expression).toHaveValue('0.3 mm');
  // Ctrl+Y makes it again, as Ctrl+Shift+Z does.
  await page.keyboard.press('Control+y');
  await expect(expression).toHaveValue('2.5 mm');
  await page.keyboard.press('Control+z');
  await expect(expression).toHaveValue('0.3 mm');
  await page.keyboard.press('Control+Shift+z');
  await expect(expression).toHaveValue('2.5 mm');
  expect(errors).toEqual([]);
});

test('a refused value stays to be mended, goes again with Enter, and goes away with its reason', async ({ page }) => {
  await openGearbox(page);
  const base = panel(page).getByRole('group', { name: 'base_t' });
  const expression = base.getByRole('textbox', { name: 'Expression of base_t' });
  const calls = async () => (await sent(page, 'edit_call')).length;
  await expression.fill('0');
  await expression.press('Enter');
  await expect(base.getByRole('status')).toContainText('Refused: ');
  await expect(expression).toHaveValue('0');
  await expect(expression).toHaveAttribute('aria-invalid', 'true');
  expect(await calls()).toBe(1);

  // The same value and Enter tries it again; leaving the field does not.
  await expression.press('Enter');
  await expect.poll(calls).toBe(2);
  await expect(expression).toHaveValue('0');
  await expression.press('Tab');
  await expect(expression).toHaveValue('0');
  expect(await calls()).toBe(2);

  // An empty field gets the value that holds back, and nothing is refused any more.
  await expression.fill('');
  await expression.press('Enter');
  await expect(expression).toHaveValue('4 mm');
  await expect(expression).toHaveAttribute('aria-invalid', 'false');
  await expect(base.getByRole('status')).toHaveCount(0);
  expect(await calls()).toBe(2);
});

test('each feature shows why it exists, and its properties say who wrote that and when', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const features = panel(page).getByRole('listbox', { name: 'Features of Motor mount' });
  // The line says what the feature is; the reason stands in its tooltip, under the id.
  const holes = features.getByRole('option', { name: /^Bolt holes/ });
  await expect(holes).toHaveAttribute('title', 'bolt_holes · Hole Ø3.2 × 4\nM3 clearance for the motor flange screws');
  // A screen reader hears the name and what the feature is, then the reason as the description.
  await expect(holes).toHaveAccessibleName('Bolt holes Hole Ø3.2 × 4');
  await expect(holes).toHaveAccessibleDescription('M3 clearance for the motor flange screws');

  await holes.click();
  const props = properties(page);
  await expect(props).toContainText('Why M3 clearance for the motor flange screws');
  await expect(props).toContainText(/Written by the AI · Dec 18, 2026/);
  await features.getByRole('option', { name: /^Outline/ }).click();
  await expect(props).toContainText('Why Footprint of the motor mount');
  await expect(props).toContainText(/Written by you · Dec 18, 2026/);
  expect(errors).toEqual([]);
});

test('a feature whose reason is lost says so', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/lost-reason'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  const features = panel(page).getByRole('listbox', { name: 'Features of Motor mount' });
  const corners = features.getByRole('option', { name: /^Corners/ });
  await expect(corners).toContainText('no reason');
  await expect(corners).toHaveAccessibleDescription('No reason recorded');
  await corners.click();
  await expect(properties(page)).toContainText('intent.jsonl has no record of why this feature exists');
  await expect(properties(page)).not.toContainText('Written by');
});

test('a picked feature shows its inputs and changes through set_feature', async ({ page }) => {
  await openGearbox(page);
  // Until a feature is picked, the list stands alone.
  await expect(properties(page)).toHaveCount(0);
  const features = panel(page).getByRole('listbox', { name: 'Features of Motor mount' });
  await features.getByRole('option', { name: /Bolt holes/ }).click();
  await expect(features.getByRole('option', { name: /Bolt holes/ })).toHaveAttribute('aria-selected', 'true');

  const props = properties(page);
  await expect(props).toContainText('Motor mount · Bolt holes');
  const diameter = props.getByRole('textbox', { name: 'Diameter (mm) of Motor mount · Bolt holes' });
  await expect(diameter).toHaveValue('3.2');
  await expect(props.getByRole('textbox', { name: 'Depth (mm) of Motor mount · Bolt holes' })).toHaveValue('through');
  // The hole positions are a list: shown, not edited here.
  await expect(props.getByRole('textbox', { name: /^Position of/ })).toHaveCount(0);
  await expect(props).toContainText('X -24 mm, Y -14 mm');

  await diameter.fill('4');
  await diameter.press('Enter');
  await expect(props.getByRole('status')).toContainText(/Volume [\d.]+ mm³, change -[\d.]+ mm³/);
  expect(await sent(page, 'edit_call')).toEqual([
    {
      tool: 'set_feature',
      input: { part: 'motor_mount', id: 'bolt_holes', set: { diameter_mm: 4 } },
      label: 'Change Motor mount · Bolt holes: Diameter = 4 mm',
      based_on: 0,
    },
  ]);

  // A parameter's name is sent as an expression, any other word as a word;
  // the tool checks both.
  await features.getByRole('option', { name: /^Base/ }).click();
  await expect(props.getByRole('status')).toHaveCount(0);
  const distance = props.getByRole('textbox', { name: 'Distance (mm) of Motor mount · Base' });
  await expect(distance).toHaveValue('base_t');
  await distance.fill('plate_h / 8');
  await distance.press('Enter');
  // 4 mm to 6 mm: the plate grows, and the holes through it get longer.
  await expect(props.getByRole('status')).toContainText('change 4699.5 mm³');
  await distance.fill('nope_t');
  await distance.press('Enter');
  await expect(props.getByRole('status')).toHaveText(
    'Refused: Motor mount · Base · Distance. There is no parameter nope_t.',
  );
  expect((await sent(page, 'edit_call')).map((c) => (c as { input: unknown }).input)).toEqual([
    { part: 'motor_mount', id: 'bolt_holes', set: { diameter_mm: 4 } },
    { part: 'motor_mount', id: 'base', set: { distance_mm: { expr: 'plate_h / 8' } } },
    { part: 'motor_mount', id: 'base', set: { distance_mm: 'nope_t' } },
  ]);
});

test('suppress and move are actions on the picked feature, also in the palette', async ({ page }) => {
  await openGearbox(page);
  const features = panel(page).getByRole('listbox', { name: 'Features of Motor mount' });
  const corners = features.getByRole('option', { name: /Corners/ });
  await corners.click();
  const props = properties(page);
  const suppress = props.getByRole('button', { name: 'Suppress' });
  await expect(suppress).toHaveAttribute('aria-pressed', 'false');
  await expect(props.getByRole('button', { name: 'Move down' })).toBeDisabled();

  await suppress.click();
  await expect(suppress).toHaveAttribute('aria-pressed', 'true');
  await expect(corners).toContainText('suppressed');

  await props.getByRole('button', { name: 'Move up' }).click();
  await expect(features.getByRole('option')).toHaveText([/^Outline/, /^Base/, /^Corners/, /^Bolt holes/]);
  // One step more would put the fillet before the base it rounds: refused.
  await props.getByRole('button', { name: 'Move up' }).click();
  await expect(props.getByRole('status')).toHaveText(
    'Refused: Motor mount · Corners. Corners uses base, which comes later.',
  );
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(features.getByRole('option')).toHaveText([/^Outline/, /^Base/, /^Corners/, /^Bolt holes/]);

  // The palette runs the same action (NF-20).
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('Suppress');
  await page.keyboard.press('Enter');
  await expect(corners).not.toContainText('suppressed');
  await expect(await history(page)).toHaveText([
    'Turn Motor mount · Corners back on',
    'Move Motor mount · Corners',
    'Suppress Motor mount · Corners',
    'Set plate_h',
    'Set base_t',
  ]);
  await page.keyboard.press('Control+Z');
  await expect(corners).toContainText('suppressed');
});

test('the feature list works from the keyboard, and double-click edits', async ({ page }) => {
  await openGearbox(page);
  const features = panel(page).getByRole('listbox', { name: 'Features of Motor mount' });
  await features.getByRole('option', { name: /^Outline/ }).focus();
  await page.keyboard.press('Space');
  await expect(properties(page)).toContainText('Motor mount · Outline');
  await page.keyboard.press('ArrowDown');
  await expect(features.getByRole('option', { name: /^Base/ })).toBeFocused();
  await expect(properties(page)).toContainText('Motor mount · Base');
  await page.keyboard.press('End');
  await expect(properties(page)).toContainText('Motor mount · Corners');
  await page.keyboard.press('Enter');
  await expect(properties(page).getByRole('textbox', { name: 'Radius (mm) of Motor mount · Corners' })).toBeFocused();

  await features.getByRole('option', { name: /^Bolt holes/ }).dblclick();
  await expect(properties(page).getByRole('textbox').first()).toBeFocused();
});

test('a feature its tool cannot change yet is read-only, but can be suppressed', async ({ page }) => {
  await openGearbox(page);
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click();
  await panel(page).getByRole('listbox', { name: 'Features of Spur gear' }).getByRole('option', { name: /^Hub/ }).click();
  const props = properties(page);
  await expect(props).toContainText('In this version this feature can only be suppressed or moved.');
  await expect(props.getByRole('textbox')).toHaveCount(0);
  await expect(props.getByRole('button', { name: 'Suppress' })).toBeEnabled();
});

test('a held arrow key keeps its drag going while the step before it commits', async ({ page }) => {
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.slow('edit_call', 1500));
  const made = await history(page);
  const base = panel(page).getByRole('group', { name: 'base_t' });
  await base.getByRole('slider').focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  // The first step has committed; the second is still on its way and shows.
  await expect(made.first()).toHaveText('Set base_t = 4.1 mm');
  await expect(base.getByText('Preview: 4.2 mm')).toBeVisible();
  await expect(base.getByRole('textbox', { name: 'Expression of base_t' })).toHaveValue('4.2 mm');
  await expect(base.getByText(/^Preview:/)).toHaveCount(0);
  expect((await sent(page, 'edit_call')).map((c) => (c as { input: { value: string } }).input.value)).toEqual([
    '4.1 mm',
    '4.2 mm',
  ]);
});

test('a count moves in whole steps', async ({ page }) => {
  await openGearbox(page);
  const count = panel(page).getByRole('group', { name: 'hole_n' });
  const slider = count.getByRole('slider', { name: 'Value of hole_n' });
  await expect(slider).toHaveAttribute('step', '1');
  await slider.focus();
  await page.keyboard.press('ArrowRight');
  await expect(count.getByRole('textbox', { name: 'Expression of hole_n' })).toHaveValue('7');
  expect(await sent(page, 'edit_call')).toEqual([expect.objectContaining({ input: { name: 'hole_n', value: '7' } })]);
});

test("a pattern's count is edited in its group, and lists say they are not edited here", async ({ page }) => {
  await openGearbox(page);
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click();
  await panel(page).getByRole('listbox', { name: 'Features of Spur gear' }).getByRole('option', { name: /^Ring/ }).click();
  const props = properties(page);
  await expect(props).toContainText('Lists, such as hole positions, are shown here but not edited yet.');
  await expect(props.getByRole('textbox', { name: /^polar\.axis/ })).toHaveCount(0);
  const count = props.getByRole('textbox', { name: 'Count of Spur gear · Ring' });
  await expect(count).toHaveValue('hole_n');
  await count.fill('8');
  await count.press('Enter');
  await expect(props.getByRole('status')).toContainText('Volume');
  expect(await sent(page, 'edit_call')).toEqual([
    {
      tool: 'set_feature',
      input: { part: 'spur_gear', id: 'ring', set: { polar: { axis: { axis: 'Z' }, count: 8, angle_deg: 360 } } },
      label: 'Change Spur gear · Ring: Count = 8',
      based_on: 0,
    },
  ]);
  await expect(count).toHaveValue('8');
});

test('another project starts with no pick and no answer', async ({ page }) => {
  await openGearbox(page);
  const features = panel(page).getByRole('listbox', { name: 'Features of Motor mount' });
  await features.getByRole('option', { name: /^Corners/ }).click();
  await properties(page).getByRole('button', { name: 'Move up' }).click();
  await properties(page).getByRole('button', { name: 'Move up' }).click();
  await expect(properties(page).getByRole('status')).toContainText('Refused');

  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Close project');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('banner')).toContainText('No project open');
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('main', { name: 'Your projects' }).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');

  await expect(properties(page)).toHaveCount(0);
  // With nothing picked, Tab reaches each list at its first feature.
  await expect(features.getByRole('option', { name: /^Outline/ })).toHaveAttribute('tabindex', '0');
  await expect(features.getByRole('option', { name: /^Corners/ })).toHaveAttribute('tabindex', '-1');
});

