import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// A part that is the mirror image of another one and follows it (F-101,
// F-111, F-120; docs/architecture.md, "Mirrored parts"): made from the
// project tree or the right-click menu, changed through its original, and let
// go its own way. In the mocked project `racer` the rear wing stands beside
// the centre plane and has an engraved L. The real core is asked in
// crates/acw-app/tests/mirrored_parts.rs.

const panel = (page: Page, name = 'Project') => page.getByRole('complementary', { name, exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const row = (page: Page, id: string) => panel(page).locator(`li[data-part="${id}"]`);
const make = (page: Page) => page.getByRole('dialog', { name: 'Make a mirrored part' });
const image = (page: Page) => panel(page).getByRole('group', { name: /^Open Wing left: / });
const menu = (page: Page) => page.getByRole('menu');
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const extent = (page: Page, axis: 'x' | 'y' | 'z') => page.evaluate((a) => window.__acwScene?.extent(a)?.map(Math.round), axis);
const model = (page: Page) => page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices.parts.map(({ id, follows, features }) => ({ id, follows, features: features.map(({ id: feature, inputs }) => [feature, inputs.text ?? inputs.distance_mm]) })));
const sent = (page: Page) => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: unknown; label: string }).at(-1));

async function edit(page: Page, tool: string, input: object) {
  const error = await page.evaluate(async (call) => {
    const core = window.__acwMockCore!;
    const { project } = (await core.invoke('project_snapshot')).slices;
    const { result } = await core.invoke('edit_call', { ...call, label: call.tool, based_on: project!.revision } as never);
    return result.error;
  }, { tool, input });
  expect(error).toBeNull();
}

/** The racer with a wing that stands 100 mm to the left and says L. */
async function start(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '4');
  await edit(page, 'set_name', { part: 'rear_wing', name: 'Wing left' });
  await edit(page, 'place_part', { part: 'rear_wing', on: { skeleton: 'floor' }, offset_mm: [-200, 200, 80] });
  await edit(page, 'add_text', { part: 'rear_wing', id: 'side', intent: 'Tells the two apart', on: { face: 'body.end' }, text: 'L', style: 'engraved', height_mm: 8, depth_mm: 0.6, at_mm: [10, 5] });
  return opened;
}

const tree = (page: Page, name: string) => row(page, name === 'Wing left' ? 'rear_wing' : 'wing_right').getByRole('button', { name, exact: true });

/** Back to Design mode, whose panel has the project tree open. */
const design = (page: Page) => page.keyboard.press('Control+1');

async function command(page: Page, text: string) {
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill(text);
  await page.keyboard.press('Enter');
}

async function mirrored(page: Page) {
  const opened = await start(page);
  await tree(page, 'Wing left').click();
  await panel(page).locator('[data-action="mirror.open.rear_wing"]').click();
  await make(page).getByRole('button', { name: 'Add' }).click();
  await expect(make(page)).toHaveCount(0);
  await design(page);
  await expect(tree(page, 'Wing right')).toBeVisible();
  return opened;
}

test('the other side is made from the project tree, follows every change, and is one undo step (F-101)', async ({ page }) => {
  const { errors, outside } = await start(page);
  await tree(page, 'Wing left').click();
  await panel(page).locator('[data-action="mirror.open.rear_wing"]').click();
  const form = make(page);
  await expect(form.getByLabel('Name')).toBeFocused();
  await expect(form.getByLabel('Name')).toHaveValue('Wing right');
  await expect(form.getByLabel('Mirrored across')).toHaveValue('XZ');
  await expect(form.getByRole('textbox', { name: 'side' })).toHaveValue('R');
  await expect(form).toContainText('On Wing left: L');
  // It is seen before it is made, on the other side: Assemble mode shows both places.
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await form.getByLabel('Mirrored across').selectOption('centre_plane');
  await form.getByRole('button', { name: 'Add' }).click();
  await expect(form).toHaveCount(0);
  expect(await sent(page)).toMatchObject({ tool: 'mirror_part', input: { part: 'wing_right', of: 'rear_wing', across: 'centre_plane', name: 'Wing right', texts: [{ id: 'side', text: 'R' }] }, label: 'Mirror Wing left as Wing right' });

  // Both stand in Assemble mode, as far to the right as to the left.
  await expect(canvas(page)).toHaveAttribute('data-bodies', '8');
  const [right, left] = (await extent(page, 'y'))!;
  expect(right).toBe(-left!);
  await expect(panel(page).locator('[data-place="wing_right"]')).toContainText('mirrors Wing left');

  // The tree leads from each to the other, and shows no features to change on the image.
  await design(page);
  await expect(row(page, 'wing_right')).toContainText('Mirror image of Wing left');
  await expect(image(page)).toContainText('Wing right has the features of Wing left, mirrored.');
  await expect(image(page)).toContainText('Side: R (there L)');
  await expect(page.locator('[data-feature^="wing_right."]')).toHaveCount(0);
  await row(page, 'wing_right').getByRole('button', { name: /Mirror image of/ }).click();
  await expect(page.locator('[data-feature="rear_wing.body"]')).toBeVisible();
  await expect(row(page, 'rear_wing')).toContainText('Followed by Wing right');

  // One change of the left one is a change of both, and one step back.
  const thick = async () => (await model(page)).filter(({ id }) => /wing/.test(id)).map(({ features }) => features[1]![1]);
  const was = await thick();
  await edit(page, 'set_feature', { part: 'rear_wing', id: 'body', set: { distance_mm: 31 } });
  expect(await thick()).toEqual([31, 31]);
  await undo(page).click();
  await expect.poll(thick).toEqual(was);
  await undo(page).click();
  await expect(row(page, 'wing_right')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the right-click menu makes one too, and on the image it leads to the original (F-120)', async ({ page }) => {
  const { errors } = await start(page);
  await tree(page, 'Wing left').click();
  await tree(page, 'Wing left').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Make a mirrored part…' }).click();
  await make(page).getByLabel('Name').press('Enter');
  await expect(make(page)).toHaveCount(0);
  await design(page);
  await expect(image(page)).toBeVisible();

  // A face of the image: none of the tools, and the way to the same face of the original.
  await tree(page, 'Wing right').click({ button: 'right' });
  await expect(menu(page).getByRole('menuitem', { name: 'Mirror plane and texts…' })).toBeVisible();
  await menu(page).getByRole('menuitemcheckbox', { name: 'Show only this part' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  const [x, y] = await page.evaluate(() => {
    const [across, along] = (['x', 'y'] as const).map((axis) => window.__acwScene!.extent(axis)!);
    return window.__acwScene!.screenPoint([(across![0] + across![1]) / 2, along![0] + 10, window.__acwScene!.extent('z')![1]]);
  });
  await canvas(page).click({ position: { x: x!, y: y! } });
  await expect(image(page)).toContainText('Wing right: body.end');
  await canvas(page).click({ position: { x: x!, y: y! }, button: 'right' });
  await expect(menu(page).getByRole('menuitem', { name: 'Change it in Wing left' })).toBeVisible();
  await expect(menu(page).getByRole('menuitem', { name: /Fillet|hole|Extrude|joint|shape/i })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await image(page).getByRole('button', { name: 'Change it in Wing left' }).click();
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText(/Wing left/);
  await expect(page.locator('[data-feature="rear_wing.body"]')).toBeVisible();
  expect(errors).toEqual([]);
});

test('its plane and its texts change, and it goes its own way (F-101)', async ({ page }) => {
  const { errors } = await mirrored(page);
  await image(page).getByRole('button', { name: 'Mirror plane and texts…' }).click();
  const form = page.getByRole('dialog', { name: 'Mirror image Wing right' });
  // A form of the layout takes its place, and the other way round.
  await expect(form).toBeVisible();
  await page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name: 'Place', exact: true }).click();
  await expect(form).toHaveCount(0);
  await expect(panel(page).getByRole('group', { name: 'New place' })).toBeVisible();
  await command(page, 'Change where Wing right is mirrored');
  await expect(panel(page).getByRole('group', { name: 'New place' })).toHaveCount(0);
  await expect(form.getByLabel('Name')).toHaveCount(0);
  await expect(form.getByRole('button', { name: 'Apply' })).toBeDisabled();
  await form.getByRole('textbox', { name: 'side' }).fill('R2');
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(form).toHaveCount(0);
  await design(page);
  await expect(image(page)).toContainText('Side: R2 (there L)');
  expect(await sent(page)).toMatchObject({ input: { part: 'wing_right', of: 'rear_wing', texts: [{ id: 'side', text: 'R2' }] } });

  // What its image follows cannot go, and the refusal says why.
  await tree(page, 'Wing left').click();
  await tree(page, 'Wing left').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Delete part…' }).click();
  await page.getByRole('alertdialog').or(page.getByRole('dialog', { name: /Delete/ })).getByRole('button', { name: 'Delete' }).click();
  await expect(page.getByText(/Wing right mirrors it and would have nothing to follow/).first()).toBeVisible();
  await page.keyboard.press('Escape');

  await tree(page, 'Wing right').click();
  await image(page).getByRole('button', { name: 'Let it go its own way' }).click();
  await expect(image(page)).toHaveCount(0);
  await expect(row(page, 'wing_right')).not.toContainText('Mirror image of');
  await expect(page.locator('[data-feature="wing_right.side"]')).toBeVisible();
  expect((await model(page)).find(({ id }) => id === 'wing_right')).toMatchObject({ features: [['outline', undefined], ['body', 20], ['side', 'R2']] });
  expect((await model(page)).some(({ follows }) => follows)).toBe(false);
  await undo(page).click();
  await expect(image(page)).toBeVisible();
  expect(errors).toEqual([]);
});

test('it reads in German and fits the narrowest panel, in the widest font (NF-19)', async ({ page }) => {
  const { errors } = await mirrored(page);
  await command(page, 'Deutsch');
  await page.evaluate(() => document.body.style.setProperty('font-family', "'DejaVu Sans'"));
  await page.getByRole('separator').first().press('Home');
  const project = panel(page, 'Projekt');
  const block = project.getByRole('group', { name: /^Wing left öffnen|Wing left/ }).last();
  await expect(block).toContainText('gespiegelt');
  const cut = await project.locator('li[data-part="wing_right"], .mirrored').evaluateAll((all) => all.map((el) => el.scrollWidth - el.clientWidth));
  expect(Math.max(...cut)).toBeLessThanOrEqual(0);
  await project.locator('[data-action="mirror.settings.wing_right"]').click();
  const form = page.getByRole('dialog', { name: /Wing right/ });
  await expect(form).toBeVisible();
  expect(await form.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0);
  expect(errors).toEqual([]);
});
