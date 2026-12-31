import { expect, test, type Page } from '@playwright/test';
import { historyRows, open, steps } from './app';

// Exporting a part (F-702): the menu in the part's row of the project tree,
// or the palette, asks the core for a format. The core names the file.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const menu = (page: Page) => page.getByRole('menu', { name: 'Export Motor mount' });
const trigger = (page: Page) => panel(page).getByRole('button', { name: 'Export Motor mount' });

async function openGearbox(page: Page, folder = '/projects/gearbox') {
  const opened = await open(page);
  await page.evaluate((path) => window.__acwMockCore?.pickFolder(path), folder);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(folder.split('/').pop() ?? '');
  return opened;
}

function exports(page: Page) {
  return page.evaluate(
    () => window.__acwMockCore?.calls.filter((call) => call.command === 'export_call').map((call) => call.args) ?? [],
  );
}

test('the menu exports the part and the row names the file', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page)).toHaveText(['Set plate_h', 'Set base_t']);
  await trigger(page).click();
  await expect(menu(page).getByRole('menuitem')).toHaveText([
    /^Open in Bambu Studio/,
    /^For the slicer/,
    /^3MF/,
    /^STEP/,
    /^STL/,
    /^glTF/,
    /^DXF/,
    /^SVG/,
  ]);
  // The whole menu is in the window, over the panel's edge if need be.
  const box = await menu(page).boundingBox();
  const size = page.viewportSize();
  if (!box || !size) throw new Error('the menu has no box');
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(size.width);
  await menu(page).getByRole('menuitem', { name: 'STEP' }).click();
  await expect(menu(page)).toBeHidden();
  const said = panel(page).getByText(/^Saved exports\/Motor mount-[0-9a-f]{8}\.step \(48 kB\)$/);
  await expect(said).toBeVisible();
  expect(await exports(page)).toEqual([
    { tool: 'export', input: { part: 'motor_mount', format: 'step' }, label: 'Export Motor mount as STEP' },
  ]);
  // The history has it at its time (F-213), and undo goes on with the step before: exporting is no edit.
  await expect(steps(page)).toHaveText(['Exported as STEP', 'Set plate_h', 'Set base_t']);
  await expect(historyRows(page).nth(1)).toHaveAttribute('aria-current', 'step');
  // Once the model changes, the file is an earlier version: the line goes.
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(said).toBeHidden();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the keyboard works the menu, and Escape gives the focus back', async ({ page }) => {
  await openGearbox(page);
  await trigger(page).focus();
  await page.keyboard.press('Enter');
  await expect(menu(page).getByRole('menuitem', { name: /^Open in Bambu Studio/ })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(menu(page).getByRole('menuitem', { name: /^For the slicer/ })).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowUp');
  // DXF and SVG wait for a flat face, so the keys pass them by.
  await expect(menu(page).getByRole('menuitem', { name: 'glTF' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toBeFocused();
  await expect(trigger(page)).toHaveAttribute('aria-expanded', 'false');
  expect(await exports(page)).toEqual([]);
  // A click elsewhere closes it too.
  await trigger(page).click();
  await page.getByRole('banner').click({ position: { x: 5, y: 5 } });
  await expect(menu(page)).toBeHidden();
});

test('the palette exports without the menu', async ({ page }) => {
  await openGearbox(page);
  await page.keyboard.press('Control+k');
  await page.keyboard.type('motor_mount as 3MF');
  await page.keyboard.press('Enter');
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-[0-9a-f]{8}\.3mf/)).toBeVisible();
});

test('the file for the slicer says what to pick in the slicer', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^For the slicer/ }).click();
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-[0-9a-f]{8}-print\.3mf \(48 kB\)$/)).toBeVisible();
  // F-509: the file is no slicer project, so the row names what it is made
  // for and the settings it suggests.
  await expect(
    panel(page).getByText(
      'In the slicer, pick the printer, filament and plate it is made for: Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate.',
    ),
  ).toBeVisible();
  await expect(
    panel(page).getByText(
      'Suggested settings: 0.2 mm layers, 0.42 mm lines, 2 walls, 5 top and 3 bottom layers, 15 % infill.',
    ),
  ).toBeVisible();
  await expect(panel(page).getByText(/does not fit the plate/)).toBeHidden();
  expect(await exports(page)).toEqual([
    { tool: 'export_slicer_3mf', input: { part: 'motor_mount' }, label: 'Export Motor mount for the slicer' },
  ]);
  // The palette finds it by what it is for.
  await page.keyboard.press('Control+k');
  await page.keyboard.type('motor_mount for the slicer');
  await expect(
    page.getByRole('dialog', { name: 'Command palette' }).locator('[data-action-id="export.slicer.motor_mount"]'),
  ).toBeVisible();
  await page.keyboard.press('Escape');
  // A plain export says nothing of the slicer.
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^STL/ }).click();
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-.*\.stl/)).toBeVisible();
  await expect(panel(page).getByText(/^In the slicer/)).toBeHidden();
  await expect(panel(page).getByText(/^Suggested settings/)).toBeHidden();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a part that does not fit the plate still gets its file, and the row says so', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const reason = 'on the Bambu Lab P1S, its box of 300 x 20 x 10 mm reaches past the usable 256 x 256 x 250 mm by 44 mm along X';
  await page.evaluate((why) => window.__acwMockCore?.misfit(why), reason);
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^For the slicer/ }).click();
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-.*-print\.3mf/)).toBeVisible();
  const said = panel(page).getByText('It does not fit the plate as it lies. Lay it another way in Checks, or turn, scale or split it in the slicer.');
  await expect(said).toBeVisible();
  // The core's reason, in English, is its tooltip.
  await expect(said).toHaveAttribute('title', reason);
  // A plain export says nothing of the plate.
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^STEP/ }).click();
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-.*\.step/)).toBeVisible();
  await expect(said).toBeHidden();
  expect(errors).toEqual([]);
});

test('a part the slicer moves to where the printer cannot print says how to move it back (F-509)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.slicerMoves([0, -11]));
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^For the slicer/ }).click();
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-.*-print\.3mf/)).toBeVisible();
  await expect(panel(page).locator('[data-slicer-moves]')).toHaveText(
    'The slicer moves it to the middle of the plate, where the printer cannot print all of it. Before you slice, move it 11 mm to the back there.',
  );
  expect(errors).toEqual([]);
});

test('a part made for no printer gets no file for the slicer, and the row says why', async ({ page }) => {
  const { errors } = await openGearbox(page, '/projects/no-target');
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^For the slicer/ }).click();
  await expect(panel(page).getByText(/Motor mount is made for no printer, so the file has no plate to go on/)).toBeVisible();
  await expect(panel(page).getByText(/^Saved /)).toBeHidden();
  expect(errors).toEqual([]);
});

test('the palette opens the menu with the focus in it', async ({ page }) => {
  await openGearbox(page);
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Export motor_mount');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.locator('[data-action-id="export.menu.motor_mount"]').click();
  await expect(menu(page).getByRole('menuitem', { name: /^Open in Bambu Studio/ })).toBeFocused();
});

test('the menu closes when its panel scrolls, not when another list does', async ({ page }) => {
  await openGearbox(page);
  await trigger(page).click();
  // The chat scrolls by itself while a reply comes in.
  await page.getByRole('list', { name: 'Conversation' }).dispatchEvent('scroll');
  await expect(menu(page).getByRole('menuitem', { name: /^Open in Bambu Studio/ })).toBeFocused();
  await panel(page).locator('.content').dispatchEvent('scroll');
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toBeFocused();
});

test('the palette exports while the project panel is closed, and opens it for the answer', async ({ page }) => {
  await openGearbox(page);
  await panel(page).getByRole('button', { name: 'Minimize the project panel' }).click();
  await expect(panel(page)).toBeHidden();
  await page.keyboard.press('Control+k');
  await page.keyboard.type('motor_mount as STL');
  await page.keyboard.press('Enter');
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-.*\.stl/)).toBeVisible();
});

test('any export can be shown in its folder', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await expect(panel(page).getByRole('button', { name: 'Show in folder' })).toHaveCount(0);
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^STL/ }).click();
  await panel(page).getByRole('button', { name: 'Show in folder' }).click();
  const shown = () =>
    page.evaluate(
      () => window.__acwMockCore?.calls.filter((call) => call.command === 'export_show').map((call) => call.args) ?? [],
    );
  await expect.poll(shown).toEqual([{ file: expect.stringMatching(/^exports\/Motor mount-[0-9a-f]{8}\.stl$/) }]);
  // The palette has it too, for the part it is about.
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Show the exported file of motor_mount');
  await page.keyboard.press('Enter');
  await expect.poll(async () => (await shown()).length).toBe(2);
  expect(errors).toEqual([]);
});

/** Clicks the canvas where the model's point `at` shows. The motor mount is 60 × 40 × 4 mm, at x 0 to 60 and y -20 to 20. */
async function clickAt(page: Page, at: [number, number, number], button: 'left' | 'right' = 'left') {
  const point = await page.evaluate((p) => window.__acwScene?.screenPoint(p), at);
  if (!point) throw new Error('no scene');
  await page.getByRole('main').locator('canvas').click({ position: { x: point[0], y: point[1] }, button });
}
const TOP: [number, number, number] = [55, 0, 4];

test('a picked flat face goes out as its outline, and the row says what it measures (F-703)', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await expect(page.getByRole('main').locator('canvas')).toHaveAttribute('data-bodies', '2');
  const dxf = menu(page).getByRole('menuitem', { name: /^DXF/ });
  await trigger(page).click();
  await expect(dxf).toBeDisabled();
  await expect(dxf).toHaveText(/click a flat face first/);
  await expect(dxf).toHaveAttribute('title', 'Click a flat face of this part in the view first. The file holds its outline.');
  await page.keyboard.press('Escape');

  await clickAt(page, TOP);
  await trigger(page).click();
  await expect(dxf).toHaveText(/outline of the picked face/);
  await dxf.click();
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-[0-9a-f]{8}-base-end\.dxf/)).toBeVisible();
  await expect(panel(page).getByText('Outline: 60 × 40 mm, holes: 1. The part is 4 mm thick.')).toBeVisible();

  // The face's own menu has it too. The answer comes into view where the
  // panel stands somewhere else.
  const saved = panel(page).getByText(/^Saved exports\/Motor mount-[0-9a-f]{8}-base-end\.dxf/);
  await panel(page).getByRole('slider').last().scrollIntoViewIfNeeded();
  await expect(saved).not.toBeInViewport();
  await clickAt(page, TOP, 'right');
  await page.getByRole('menuitem', { name: 'Export its outline as DXF' }).click();
  await expect.poll(async () => (await exports(page)).length).toBe(2);
  await expect(saved).toBeInViewport({ ratio: 1 });

  // A side is no plate's, and that is said.
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { meshes } = (await core.invoke('project_snapshot')).slices;
    const { handle, faces } = meshes.find((m) => m.part === 'motor_mount')!.bodies[0]!;
    await core.invoke('selection_set', { target: { face: { handle, face: faces.findIndex((names) => names.includes('base.side[front]')) } }, add: false });
  });
  // A panel that scrolls closes the menu, so the row comes into view first.
  await trigger(page).scrollIntoViewIfNeeded();
  await expect(trigger(page)).toBeInViewport({ ratio: 1 });
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^SVG/ }).click();
  await expect(panel(page).getByText('Outline: 60 × 4 mm, holes: 0.')).toBeVisible();
  await expect(panel(page).getByText('The part is not the same all the way through, so a sheet cut along this outline is not this part.')).toBeVisible();
  const top = { tool: 'export', input: { part: 'motor_mount', format: 'dxf', face: 'base.end' }, label: 'Export the picked flat face of Motor mount as DXF' };
  expect(await exports(page)).toEqual([
    top,
    top,
    { tool: 'export', input: { part: 'motor_mount', format: 'svg', face: 'base.side[front]' }, label: 'Export the picked flat face of Motor mount as SVG' },
  ]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a part goes out as glTF, and the history calls it that (F-703)', async ({ page }) => {
  await openGearbox(page);
  await page.getByRole('tab', { name: 'History' }).click();
  await trigger(page).click();
  await menu(page).getByRole('menuitem', { name: /^glTF/ }).click();
  await expect(panel(page).getByText(/^Saved exports\/Motor mount-[0-9a-f]{8}\.glb/)).toBeVisible();
  await expect(steps(page).first()).toHaveText('Exported as glTF');
});
