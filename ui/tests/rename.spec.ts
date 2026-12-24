import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Names of parts and features, and giving them new ones (D-03, F-107): what
// the window calls a part, renaming by double-click, F2, the right-click
// menu and the palette, a name another part has, and undo.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const header = (page: Page) => page.getByRole('banner');
const part = (page: Page, name: string) => panel(page).getByRole('button', { name, exact: true });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);
const field = (page: Page, name: string) => panel(page).getByRole('textbox', { name: `New name of ${name}`, exact: true });
const palette = (page: Page) => page.getByRole('dialog', { name: 'Command palette' });
const undo = (page: Page) => header(page).getByRole('button', { name: 'Undo' });

async function openProject(page: Page, name = 'gearbox') {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText(name);
  return opened;
}

const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args) ?? []);

/** The part as the core has it. */
const inCore = (page: Page, id: string) =>
  page.evaluate(async (wanted) => (await window.__acwMockCore!.invoke('project_snapshot')).slices.parts.find((p) => p.id === wanted), id);

for (const colorScheme of ['light', 'dark'] as const) {
  test(`a double-click on a part's name renames it everywhere in one undo step, in the ${colorScheme} theme`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme });
    const { errors, outside } = await openProject(page);
    const before = await inCore(page, 'motor_mount');
    // The id is there for who needs it.
    await expect(part(page, 'Motor mount')).toHaveAttribute('title', /motor_mount/);

    await part(page, 'Motor mount').dblclick();
    await expect(field(page, 'Motor mount')).toBeFocused();
    await expect(field(page, 'Motor mount')).toHaveValue('Motor mount');
    // What is typed takes the place of the old name.
    await page.keyboard.type('Motorhalter vorn');
    await info.attach(`renaming, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });
    await page.keyboard.press('Enter');
    await expect(field(page, 'Motor mount')).toHaveCount(0);
    await expect(part(page, 'Motorhalter vorn')).toBeFocused();
    expect(await sent(page)).toEqual([
      { tool: 'set_name', input: { part: 'motor_mount', name: 'Motorhalter vorn' }, label: 'Rename Motor mount to Motorhalter vorn', based_on: 0 },
    ]);

    // The header, the checks, the export menu and the features' list follow.
    await expect(header(page).getByTestId('selected-part')).toContainText('Motorhalter vorn');
    await expect(page.getByRole('region', { name: 'Checks and history' }).getByRole('region', { name: 'Motorhalter vorn', exact: true })).toBeVisible();
    await expect(panel(page).getByRole('button', { name: 'Export Motorhalter vorn' })).toBeVisible();
    await expect(panel(page).getByRole('listbox', { name: 'Features of Motorhalter vorn' })).toBeVisible();
    await expect(page.getByText('Motor mount', { exact: true })).toHaveCount(0);
    // Only the name changed: the status, the prints and the shape stay (AD-14).
    expect(await inCore(page, 'motor_mount')).toEqual({ ...before, name: 'Motorhalter vorn' });

    await undo(page).click();
    await expect(part(page, 'Motor mount')).toBeVisible();
    expect(await inCore(page, 'motor_mount')).toEqual(before);
    expect(errors).toEqual([]);
    expect(outside).toEqual([]);
  });
}

test('a name another part has is refused beside the field, whatever its capitals', async ({ page }) => {
  const { errors } = await openProject(page);
  await part(page, 'Spur gear').click();
  await page.keyboard.press('F2');
  const name = field(page, 'Spur gear');
  await name.fill('motor  MOUNT');
  await expect(name).toHaveAttribute('aria-invalid', 'true');
  await expect(name).toHaveAccessibleDescription('Another part is called motor MOUNT. Pick another name.');
  // Neither Enter nor a click elsewhere sends it, and what was typed stays.
  await name.press('Enter');
  await expect(name).toBeFocused();
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(name).toHaveValue('motor  MOUNT');
  expect(await sent(page)).toEqual([]);
  // Mended, a click elsewhere takes it.
  await name.fill('Motor gear');
  await page.getByRole('tab', { name: 'Checks' }).click();
  await expect(part(page, 'Motor gear')).toBeVisible();
  expect(await sent(page)).toMatchObject([{ tool: 'set_name', input: { part: 'spur_gear', name: 'Motor gear' } }]);

  // The part's old name is free now, and a new part cannot take the new one.
  await panel(page).getByRole('button', { name: 'New part' }).click();
  const fresh = panel(page).getByRole('form', { name: 'New part' }).getByLabel('Name');
  await fresh.fill('Motor gear');
  await expect(panel(page)).toContainText('There is a part called Motor gear already.');
  await fresh.fill('Spur gear');
  // The first gear keeps its id, so the second one gets another.
  await expect(panel(page)).toContainText('Its id is spur_gear_2, which stays when you rename the part.');
  await fresh.press('Enter');
  await expect(part(page, 'Spur gear')).toBeVisible();
  expect((await sent(page)).at(-1)).toMatchObject({ tool: 'create_part', input: { part: 'spur_gear_2', name: 'Spur gear' } });
  expect(errors).toEqual([]);
});

test('Escape keeps the name, and an empty field gives back the one the id reads as', async ({ page }) => {
  await openProject(page);
  await part(page, 'Motor mount').click();
  await page.keyboard.press('F2');
  await page.keyboard.type('Something else');
  await page.keyboard.press('Escape');
  await expect(part(page, 'Motor mount')).toBeFocused();
  expect(await sent(page)).toEqual([]);
  // Enter on the old name changes nothing either.
  await page.keyboard.press('F2');
  await page.keyboard.press('Enter');
  await expect(part(page, 'Motor mount')).toBeFocused();
  expect(await sent(page)).toEqual([]);

  await page.keyboard.press('F2');
  await page.keyboard.type('Base');
  await page.keyboard.press('Enter');
  await expect(part(page, 'Base')).toBeFocused();
  await page.keyboard.press('F2');
  await field(page, 'Base').fill('');
  await expect(field(page, 'Base')).toHaveAccessibleDescription('Empty, it is called Motor mount again.');
  await page.keyboard.press('Enter');
  await expect(part(page, 'Motor mount')).toBeFocused();
  expect((await sent(page)).at(-1)).toMatchObject({ input: { part: 'motor_mount' }, label: 'Rename Base to Motor mount' });
  expect(((await sent(page)).at(-1) as { input: object }).input).not.toHaveProperty('name');
});

test('a feature is renamed from its menu, by F2 and by a double-click on its name', async ({ page }) => {
  const { errors } = await openProject(page);
  await feature(page, 'motor_mount.bolt_holes').click({ button: 'right' });
  await page.getByRole('menu').getByRole('menuitem', { name: /^Rename/ }).click();
  await expect(field(page, 'Bolt holes')).toBeFocused();
  // The row's own keys rest: the arrows move the cursor, not the selection.
  await page.keyboard.press('ArrowDown');
  await field(page, 'Bolt holes').fill('Schraubenlöcher');
  await page.keyboard.press('Enter');
  await expect(feature(page, 'motor_mount.bolt_holes')).toContainText('Schraubenlöcher');
  await expect(feature(page, 'motor_mount.bolt_holes')).toBeFocused();
  await expect(panel(page).getByRole('region', { name: 'Properties' })).toContainText('Motor mount · Schraubenlöcher');

  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('F2');
  await expect(field(page, 'Corners')).toBeFocused();
  // Two features may have one name.
  await page.keyboard.type('Schraubenlöcher');
  await page.keyboard.press('Enter');
  await expect(feature(page, 'motor_mount.corners')).toContainText('Schraubenlöcher');

  // F2 is about the row it is pressed on, also when a part was picked last.
  await part(page, 'Motor mount').click();
  await feature(page, 'motor_mount.corners').focus();
  await page.keyboard.press('F2');
  await expect(panel(page).getByRole('textbox', { name: /^New name of/ })).toHaveAccessibleName('New name of Schraubenlöcher');
  await page.keyboard.press('Escape');
  await expect(feature(page, 'motor_mount.corners')).toBeFocused();

  await feature(page, 'motor_mount.base').getByText('Base', { exact: true }).dblclick();
  await expect(field(page, 'Base')).toBeFocused();
  await page.keyboard.press('Escape');
  // Elsewhere in the row a double-click edits the feature, as before.
  await feature(page, 'motor_mount.base').getByText('extrude').dblclick();
  await expect(panel(page).getByRole('textbox', { name: 'profile of Motor mount · Base' })).toBeFocused();
  expect((await sent(page)).map((c) => (c as { input: unknown }).input)).toEqual([
    { part: 'motor_mount', id: 'bolt_holes', name: 'Schraubenlöcher' },
    { part: 'motor_mount', id: 'corners', name: 'Schraubenlöcher' },
  ]);
  expect(errors).toEqual([]);
});

test('a part is renamed from its menu in the view, and from the palette', async ({ page }) => {
  await openProject(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  const [x, y] = await page.evaluate(() => window.__acwScene!.screenPoint([90, 0, 8]));
  await part(page, 'Spur gear').click();
  await canvas(page).click({ button: 'right', position: { x: x!, y: y! } });
  await page.getByRole('menu').getByRole('menuitem', { name: /^Rename/ }).click();
  await expect(field(page, 'Spur gear')).toBeFocused();
  await page.keyboard.type('Ritzel');
  await page.keyboard.press('Enter');
  await expect(part(page, 'Ritzel')).toBeVisible();

  // The palette names what it renames, and opens a folded panel for it.
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('Rename Ritzel');
  await palette(page).getByRole('option', { name: /^Rename Ritzel/ }).click();
  await expect(field(page, 'Ritzel')).toBeFocused();
  await page.keyboard.type('Zahnrad');
  await page.keyboard.press('Enter');
  await expect(part(page, 'Zahnrad')).toBeVisible();
});

test('the search finds a part by its name and by its id', async ({ page }) => {
  await openProject(page);
  await part(page, 'Motor mount').dblclick();
  await page.keyboard.type('Halterung');
  await page.keyboard.press('Enter');
  await expect(part(page, 'Halterung')).toBeVisible();
  await part(page, 'Spur gear').click();
  for (const query of ['halter', 'motor_mount', 'motor mount']) {
    await page.keyboard.press('Control+K');
    await palette(page).getByRole('combobox').fill(query);
    await expect(palette(page).getByRole('option').first(), query).toHaveText(/^Halterung\s*Part · motor_mount\s*$/);
    await page.keyboard.press('Enter');
    await expect(header(page).getByTestId('selected-part'), query).toContainText('Halterung');
    await part(page, 'Spur gear').click();
  }
});

test('nothing is renamed while a change of the assistant waits, whose list says what it renames', async ({ page }) => {
  await openProject(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    core.connectModel('Mock model');
    const call = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = { steps: ['Call the gear Ritzel'], assertions: [{ id: 'a1', kind: 'checks_pass' }] };
    core.scriptReply({ pieces: ['A plan.'], calls: [call('submit_plan', plan)] });
    core.scriptReply({ pieces: ['Renaming.'], calls: [call('set_name', { part: 'spur_gear', name: 'Ritzel' })] });
    core.scriptReply({ pieces: ['Done.'] });
  });
  await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('Call the gear Ritzel');
  await page.keyboard.press('Enter');
  await assistant(page).getByRole('button', { name: 'Approve and build' }).click();
  await expect(assistant(page).getByRole('region', { name: 'Preview' })).toContainText(/Spur gear: name\s*Spur gear\s*→\s*to\s*Ritzel/);
  // A double-click still selects, and opens no field.
  await part(page, 'Spur gear').dblclick();
  await page.keyboard.press('F2');
  await expect(panel(page).getByRole('textbox', { name: /^New name of/ })).toHaveCount(0);
  await assistant(page).getByRole('group', { name: "The assistant's change" }).getByRole('button', { name: 'Accept' }).click();
  await expect(part(page, 'Ritzel')).toBeVisible();
  await undo(page).click();
  await expect(part(page, 'Spur gear')).toBeVisible();
});

test('a print record keeps the name the part had then', async ({ page }) => {
  await openProject(page);
  await part(page, 'Motor mount').click();
  await panel(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await panel(page).getByRole('group', { name: 'Record a print of Motor mount' }).getByRole('button', { name: /^Record/ }).click();
  const prints = panel(page).getByRole('region', { name: 'Prints' });
  await expect(prints.locator('li[data-print]')).toHaveCount(1);
  await expect(prints).not.toContainText('Called');
  await part(page, 'Motor mount').dblclick();
  await page.keyboard.type('Halterung');
  await page.keyboard.press('Enter');
  await expect(prints.getByRole('list', { name: 'Prints of Halterung, newest first' })).toContainText('Called Motor mount then');
  // The print is still the part's: a name is no new version.
  await expect(prints).not.toContainText('Outdated');
});

test('renaming speaks German, and a long name stays in its row', async ({ page }, info) => {
  const { errors } = await openProject(page);
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  const tree = page.getByRole('complementary', { name: 'Projekt', exact: true });
  await tree.getByRole('button', { name: 'Motor mount', exact: true }).dblclick();
  const name = tree.getByRole('textbox', { name: 'Neuer Name von Motor mount', exact: true });
  await name.fill('Spur gear');
  await expect(name).toHaveAccessibleDescription(/Spur gear/);
  await info.attach('taken, in German', { body: await page.screenshot(), contentType: 'image/png' });
  // The field takes 60 characters, as the tools do.
  const long = 'Halterung für den Motor vorn links mit Langlöchern und Rippen';
  await name.fill('');
  await page.keyboard.type(long);
  await expect(name).toHaveValue(long.slice(0, 60));
  await page.keyboard.press('Enter');
  const row = tree.getByRole('button', { name: long.slice(0, 60), exact: true });
  await expect(row).toBeVisible();
  const [shown, side] = [(await row.boundingBox())!, (await tree.boundingBox())!];
  expect(shown.x + shown.width).toBeLessThanOrEqual(side.x + side.width);
  await info.attach('long name', { body: await page.screenshot(), contentType: 'image/png' });
  expect(errors).toEqual([]);
});
