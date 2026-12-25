import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open, steps } from './app';

// Guided recovery (F-214, UC-11, AC-18): a change that fails says what
// failed and where, offers fixes that show first as a preview, and always
// leads back to the last good state. The fixes come from the mocked core;
// crates/acw-app/tests/recovery.rs runs the search on the real kernel.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const card = (page: Page) => page.getByRole('region', { name: 'Guided recovery' });
const fixes = (page: Page) => card(page).getByRole('list', { name: 'Fixes' }).getByRole('listitem');

async function openProject(page: Page, folder: string) {
  const opened = await open(page);
  await page.evaluate((at) => window.__acwMockCore?.pickFolder(at), folder);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(folder.split('/').pop() ?? '');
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

const radius = (page: Page) =>
  panel(page).getByRole('region', { name: 'Properties' }).getByRole('textbox', { name: 'Radius (mm) of Motor mount · Corners' });

/** Rounds the corners with 30 mm, which the kernel cannot do. */
async function breakCorners(page: Page) {
  await panel(page).getByRole('option', { name: /Corners/ }).click();
  await radius(page).fill('30');
  await radius(page).press('Enter');
  await expect(card(page)).toBeVisible();
}

test('a change that fails offers its fixes, and an accepted one is one undo step (AC-18)', async ({ page }) => {
  const { errors } = await openProject(page, '/projects/gearbox');
  await breakCorners(page);

  // What failed and where, in plain words, and what was not made.
  await expect(card(page).getByRole('alert')).toHaveText('The geometry kernel could not build Corners in Motor mount.');
  await expect(card(page)).toContainText(/Not made: .*Corners/);
  await expect(fixes(page)).toHaveCount(2);
  await expect(fixes(page).nth(0)).toContainText('Set the radius of Corners to 16 mm instead of 30 mm');
  await expect(fixes(page).nth(0)).toContainText('Your change, corrected');
  await expect(fixes(page).nth(1)).toContainText('Remove Corners');
  await expect(card(page).getByRole('status')).toContainText('The model is in its last good state.');
  // Nothing changed so far.
  await expect(await history(page)).toHaveText(['Set plate_h', 'Set base_t']);

  // A fix shows first as a preview, and another can take its place.
  await page.getByRole('button', { name: 'Preview fix' }).nth(1).click();
  await expect(card(page).getByRole('region', { name: 'Preview' })).toContainText('Corners');
  await page.getByRole('button', { name: 'Preview fix' }).click();
  await expect(fixes(page).nth(0)).toHaveAttribute('aria-current', 'true');
  const preview = card(page).getByRole('region', { name: 'Preview' });
  await expect(preview).toContainText('16');
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '1');
  await expect(steps(page)).toHaveCount(2);

  await card(page).getByRole('button', { name: 'Apply fix' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect(steps(page)).toHaveText([
    'Set the radius of Corners to 16 mm instead of 30 mm',
    'Set plate_h',
    'Set base_t',
  ]);
  expect(await sent(page, 'fix_accept')).toEqual([{ label: 'Set the radius of Corners to 16 mm instead of 30 mm' }]);
  await page.keyboard.press('Control+z');
  await expect(steps(page)).toHaveCount(3);
  await panel(page).getByRole('option', { name: /Corners/ }).click();
  await expect(radius(page)).toHaveValue('2');
  expect(errors).toEqual([]);
});

test('the last good state is always one click away', async ({ page }) => {
  await openProject(page, '/projects/gearbox');
  await breakCorners(page);
  await page.getByRole('button', { name: 'Preview fix' }).first().click();
  // From a preview, back to the last good state with the fixes still on offer.
  await card(page).getByRole('button', { name: 'Back to the last good state' }).click();
  await expect(card(page).getByRole('region', { name: 'Preview' })).toHaveCount(0);
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '0');
  await expect(fixes(page)).toHaveCount(2);

  await page.getByRole('button', { name: 'Preview fix' }).first().click();
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '1');
  // The preview holds the workspace, so the assistant waits for the decision.
  const message = page.getByRole('textbox', { name: 'Message to the assistant' });
  await expect(message).toBeDisabled();
  await expect(page.getByText('Locked while a fix is in the preview.')).toBeVisible();
  // Closing the card drops the preview too.
  await card(page).locator('header').getByRole('button', { name: 'Keep the last good state' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect(message).toBeEnabled();
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '0');
  await expect(await history(page)).toHaveText(['Set plate_h', 'Set base_t']);
});

test('with the last good state its values show again, and the same change can be tried again', async ({ page }) => {
  await openProject(page, '/projects/gearbox');
  await breakCorners(page);
  const why = panel(page).getByRole('region', { name: 'Properties' }).getByRole('status');
  await expect(radius(page)).toHaveValue('30');
  await expect(why).toContainText('Refused: ');
  await card(page).locator('header').getByRole('button', { name: 'Keep the last good state' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect(radius(page)).toHaveValue('2');
  await expect(why).toHaveCount(0);

  await radius(page).fill('30');
  await radius(page).press('Enter');
  await expect(card(page)).toBeVisible();
  await expect(radius(page)).toHaveValue('30');
  // And once more, with the card still open.
  await radius(page).press('Enter');
  await expect.poll(async () => (await sent(page, 'edit_call')).length).toBe(3);
  await expect(card(page)).toBeVisible();
  await expect(fixes(page)).toHaveCount(2);
});

test('the next change that works ends the failure', async ({ page }) => {
  await openProject(page, '/projects/gearbox');
  await breakCorners(page);
  await radius(page).fill('5');
  await radius(page).press('Enter');
  await expect(card(page)).toHaveCount(0);
  await expect(await history(page)).toHaveCount(3);
});

test('a part broken when its project opened gets fixes on request, in German too', async ({ page }) => {
  const { errors } = await openProject(page, '/projects/broken');
  const status = page.getByRole('status', { name: 'View status' });
  await expect(status).toContainText('Motor mount');
  await expect(card(page)).toHaveCount(0);
  await status.getByRole('button', { name: 'Show fixes' }).click();
  await expect(card(page)).toContainText('Motor mount does not rebuild');
  await expect(fixes(page)).toHaveCount(2);
  await expect(fixes(page).nth(0)).toContainText('Set the radius of Corners to 15 mm instead of 30 mm');
  // There was no change, so nothing becomes of one, and there is no last good state to go back to.
  await expect(card(page)).not.toContainText('Your change');
  await expect(card(page)).not.toContainText('last good state');
  // The core sends the fixes as data, so the language switches with the window (NF-19).
  const language = page.getByRole('contentinfo', { name: 'Status' });
  await language.getByRole('button', { name: 'EN', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Geführte Wiederherstellung' })).toContainText(
    'Radius von Corners auf 15 mm statt 30 mm setzen',
  );
  await language.getByRole('button', { name: 'DE' }).click();
  await page.getByRole('button', { name: 'Preview fix' }).first().click();
  await card(page).getByRole('button', { name: 'Apply fix' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Show fixes' })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a failed call of the assistant shows where it failed and the fixes it was offered (F-202)', async ({ page }) => {
  await openProject(page, '/projects/gearbox');
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel('Mock model');
    window.__acwMockCore?.scriptReply({
      pieces: ['The corners are too tight.'],
      calls: [
        {
          id: 'a',
          tool: 'set_feature',
          input: { part: 'motor_mount', id: 'corners', set: { radius_mm: 30 } },
          state: 'failed',
          code: 'KERNEL_FAILED',
          detail: 'the kernel could not round the edges with 30 mm',
          place: { part: 'motor_mount', feature: 'corners', reference: null },
          fixes: [
            {
              kind: 'smaller',
              sizes: [{ part: 'motor_mount', feature: 'corners', field: 'radius', was_mm: 30, value_mm: 16 }],
              change: 'corrected',
            },
            { kind: 'remove', features: [{ part: 'motor_mount', feature: 'corners' }], change: 'dropped' },
          ],
        },
      ],
    });
  });
  const box = page.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Round the corners with 30 mm');
  await box.press('Enter');
  const calls = page.getByRole('list', { name: 'Tools the assistant used' });
  await expect(calls).toContainText('Motor mount · Corners');
  await expect(calls.getByRole('list', { name: 'Fixes offered to the assistant' }).getByRole('listitem')).toHaveText([
    'Set the radius of Corners to 16 mm instead of 30 mm',
    'Remove Corners',
  ]);
  // The assistant's own failure opens no card: the model gets the fixes.
  await expect(card(page)).toHaveCount(0);
});
