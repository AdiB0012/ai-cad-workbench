import { expect, test, type Locator, type Page } from '@playwright/test';
import { called, open } from './app';

// The next step of the part in view and what blocks it, in the bottom
// panel's bar (F-906). The mocked core derives both with the lifecycle,
// as crates/acw-core/src/lifecycle.rs does; a click on a blocker jumps to
// its cause: a check's row and its faces, the part's checks, its fixes,
// the target picker or a print record.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const bottom = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const next = (page: Page) => bottom(page).locator('[data-next-step]');
const blocker = (page: Page, name: string | RegExp) => next(page).getByRole('button', { name });
const checksOf = (page: Page, part: string) => bottom(page).getByRole('region', { name: called(part), exact: true });
const prints = (page: Page) => project(page).getByRole('region', { name: 'Prints' });

async function openProject(page: Page, name: string) {
  // A flash is over after 1.6 s, before a slow machine has looked at it: here each one stands still at its start.
  await page.addInitScript(() => {
    const animate = Element.prototype.animate;
    Element.prototype.animate = function (...how) {
      const flash = animate.apply(this, how);
      flash.pause();
      return flash;
    };
  });
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  return opened;
}

/** How many flashes `row` has: one after a jump to it, none when it is only drawn again. */
const flashes = (row: Locator) => row.evaluate((element) => element.getAnimations().length);

const select = (page: Page, part: string) => project(page).getByRole('button', { name: called(part), exact: true }).click();

test('a finding blocks the checks, and a click shows its row and selects its faces', async ({ page }) => {
  const { errors, outside } = await openProject(page, 'gearbox');
  // No part in view, no next step.
  await expect(next(page)).toHaveCount(0);
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['base.side[front]'] },
      { check: 'horizontal_hole', status: 'pass', limit_mm: 6.35, faces: [] },
      { check: 'bridge', status: 'pass', limit_mm: 10, faces: [] },
      { check: 'island', status: 'pass', count: 0, faces: [] },
      { check: 'trapped_volume', status: 'pass', count: 0, faces: [] },
      { check: 'min_wall', status: 'pass', value_mm: 4, limit_mm: 0.84, faces: [] },
      { check: 'smallest_feature', status: 'pass', value_mm: 4, limit_mm: 0.4, faces: [] },
      { check: 'build_volume', status: 'pass', size_mm: [60, 40, 3], usable_mm: [256, 256, 256], excess_mm: [0, 0, 0] },
    ]),
  );
  await select(page, 'motor_mount');
  await expect(next(page)).toHaveText('Next step: pass the print checks, blocked by Overhang 90°');
  await expect(next(page)).toHaveAttribute('data-next-step', 'checked');

  // The panel shows another tab and is minimized: the bar still names the step.
  await page.getByRole('tab', { name: 'History' }).click();
  await bottom(page).getByRole('button', { name: 'Minimize checks and history' }).click();
  await expect(next(page)).toHaveText('Next step: pass the print checks, blocked by Overhang 90°');

  // A click opens the Checks tab at the finding's row, and selects and
  // frames the faces it names, as its Show button does.
  await blocker(page, 'Overhang 90°').click();
  const row = checksOf(page, 'motor_mount').locator('li[data-check="overhang"]');
  await expect(row).toBeFocused();
  expect(await flashes(row)).toBe(1);
  await expect(page.getByRole('tab', { name: 'Checks' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText([
    'Motor mount: base.side[front]',
  ]);
  // The selected face is the motor mount's: its next step stays in view.
  await expect(next(page)).toHaveText('Next step: pass the print checks, blocked by Overhang 90°');

  // The palette lists the blocker too (NF-20).
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_clear'));
  await expect(next(page)).toHaveCount(0);
  await select(page, 'motor_mount');
  await expect(next(page)).toHaveText('Next step: pass the print checks, blocked by Overhang 90°');
  await page.keyboard.press('Control+K');
  await page
    .getByRole('dialog', { name: 'Command palette' })
    .getByRole('combobox')
    .fill('Go to the finding Overhang 90° of motor_mount');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText([
    'Motor mount: base.side[front]',
  ]);

  // Fixed, the checks pass: the next step is the slicer's file, with no blocker.
  await page.evaluate(() => window.__acwMockCore?.checkAs('motor_mount', null));
  await expect(next(page)).toHaveText('Next step: export it for the slicer');
  await expect(next(page).getByRole('button')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('checks without a result are one blocker that shows the part\'s checks', async ({ page }) => {
  await openProject(page, 'workshop');
  // The workshop's motor mount has one finding, and its other checks no result yet.
  await select(page, 'motor_mount');
  await expect(next(page)).toHaveText(
    'Next step: pass the print checks, blocked by Overhang 90°, 7 checks without a result',
  );
  await bottom(page).getByRole('button', { name: 'Minimize checks and history' }).click();
  await blocker(page, '7 checks without a result').click();
  await expect(checksOf(page, 'motor_mount')).toBeFocused();
  expect(await flashes(checksOf(page, 'motor_mount').locator('.head'))).toBe(1);
  // A part with no body is to be modeled; nothing blocks that.
  await select(page, 'cover');
  await expect(next(page)).toHaveText('Next step: model the part');
});

test('from the slicer file to the fit: a failed print and an open fit link to their records', async ({ page }) => {
  const { errors } = await openProject(page, 'gearbox');
  await select(page, 'motor_mount');
  await expect(next(page)).toHaveText('Next step: export it for the slicer');
  await project(page).getByRole('button', { name: 'Export Motor mount' }).click();
  await page.getByRole('menu', { name: 'Export Motor mount' }).getByRole('menuitem', { name: /^For the slicer/ }).click();
  await expect(next(page)).toHaveText('Next step: print it and mark it as printed');

  // A failed print is why it is not Printed.
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  const form = prints(page).getByRole('group', { name: 'Record a print of Motor mount' });
  await form.getByRole('radio', { name: 'Failed' }).check();
  await form.getByRole('button', { name: 'Record' }).click();
  await expect(next(page)).toHaveText('Next step: print it and mark it as printed, blocked by the failed print');

  // With the project panel hidden, a click opens it at the record.
  await page.getByRole('banner').getByRole('button', { name: 'Show or hide the project panel' }).click();
  await expect(project(page)).toHaveCount(0);
  await blocker(page, 'the failed print').click();
  const failed = prints(page).locator('li[data-result="failed"]');
  await expect(failed).toBeFocused();
  expect(await flashes(failed)).toBe(1);
  // Drawn again without a click, the record does not flash again.
  await select(page, 'spur_gear');
  await expect(failed).toHaveCount(0);
  await select(page, 'motor_mount');
  await expect(failed).toBeVisible();
  expect(await flashes(failed)).toBe(0);

  // Printed: the fit is what comes next, at the newest print (F-904).
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form.getByRole('button', { name: 'Record' }).click();
  await expect(next(page)).toHaveText('Next step: confirm the fit, blocked by the fit, not confirmed yet');
  await blocker(page, 'the fit, not confirmed yet').click();
  await expect(prints(page).locator('li[data-result="ok"]')).toBeFocused();

  // A geometry edit brings the checks back as the next step; undo, the fit.
  const base = project(page).getByRole('list', { name: 'Parameters' }).getByRole('textbox', { name: 'Expression of base_t' });
  await base.fill('5 mm');
  await base.press('Enter');
  await expect(next(page)).toHaveText('Next step: export it for the slicer');
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(next(page)).toHaveText('Next step: confirm the fit, blocked by the fit, not confirmed yet');
  expect(errors).toEqual([]);
});

test('a part that does not rebuild links to its fixes, and one without a target to the picker', async ({ page }) => {
  await openProject(page, 'broken');
  await select(page, 'motor_mount');
  await expect(next(page)).toHaveText('Next step: model the part, blocked by the failed rebuild');
  await blocker(page, 'the failed rebuild').click();
  await expect(page.getByRole('region', { name: 'Guided recovery' })).toContainText('Motor mount does not rebuild');

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/no-target'));
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Open project');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('banner')).toContainText('no-target');
  await select(page, 'spur_gear');
  await expect(next(page)).toHaveText('Next step: pass the print checks, blocked by no usable target');
  await blocker(page, 'no usable target').click();
  await expect(page.getByRole('dialog', { name: 'What Spur gear is made for' })).toBeVisible();
});

test('a rebuild that stopped is named as stopped, and links to the reason in the checks', async ({ page }) => {
  await openProject(page, 'gearbox');
  await select(page, 'motor_mount');
  await page.evaluate(() => window.__acwMockCore?.crashOn('motor_mount', 'the geometry worker crashed'));
  // Nothing runs until the part changes, so the bar does not ask to wait.
  await expect(next(page)).toHaveText('Next step: pass the print checks, blocked by the stopped rebuild');
  await blocker(page, 'the stopped rebuild').click();
  await expect(checksOf(page, 'motor_mount')).toBeFocused();
  await expect(checksOf(page, 'motor_mount')).toContainText(
    'Not checked: its rebuild stopped (the geometry worker crashed). It runs again once the part or its target changes.',
  );

  // A change to the part rebuilds it again.
  const base = project(page).getByRole('list', { name: 'Parameters' }).getByRole('textbox', { name: 'Expression of base_t' });
  await base.fill('5 mm');
  await base.press('Enter');
  await expect(next(page)).toHaveText('Next step: export it for the slicer');
});

test("words the next step in the window's language (NF-19)", async ({ page }) => {
  await openProject(page, 'workshop');
  await select(page, 'spur_gear');
  await expect(next(page)).toHaveText('Next step: confirm the fit, blocked by the fit, not confirmed yet');
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  await expect(page.locator('[data-next-step]')).toHaveText(
    'Nächster Schritt: die Passung bestätigen, blockiert durch die noch nicht bestätigte Passung',
  );
});
