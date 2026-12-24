import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open } from './app';

// The project in the window: open and new, the project tree, history with
// undo and redo, crash recovery, failures and a busy core (spec section 7;
// F-115, F-205, NF-05). The state comes only from the mocked core's patches.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const header = (page: Page) => page.getByRole('banner');
const status = (page: Page) => page.getByRole('contentinfo', { name: 'Status' });
const recovery = (page: Page) => page.getByRole('dialog', { name: 'Restore unsaved edits?' });

function pickFolder(page: Page, folder: string | null) {
  return page.evaluate((f) => window.__acwMockCore?.pickFolder(f), folder);
}

function calls(page: Page, command: CommandName) {
  return page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).length, command);
}

async function openProject(page: Page, folder: string) {
  await pickFolder(page, folder);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
}

test('a project opens from the folder picker and fills the project panel', async ({ page }) => {
  const { errors } = await open(page);
  await expect(panel(page)).toContainText('No project is open.');
  await expect(header(page)).toContainText('No project open');

  // A cancelled picker leaves everything as it was.
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect.poll(() => calls(page, 'project_pick_folder')).toBe(1);
  expect(await calls(page, 'project_open')).toBe(0);

  await openProject(page, '/projects/gearbox');
  await expect(header(page)).toContainText('gearbox');
  await expect(status(page)).toContainText('Saved');

  const parts = panel(page).getByRole('region', { name: 'Parts' });
  await expect(parts.locator('.part')).toHaveText(['Motor mount Checked', 'Spur gear Checked']);
  const features = panel(page).getByRole('listbox', { name: 'Features of Motor mount' });
  await expect(features.getByRole('option', { name: 'Base Extrude 4 mm', exact: true })).toBeVisible();
  await expect(features.getByRole('option', { name: 'Bolt holes Hole Ø3.2 × 4', exact: true })).toBeVisible();

  const parameters = panel(page).getByRole('list', { name: 'Parameters' });
  await expect(parameters.getByRole('group')).toHaveCount(4);
  const plate = parameters.getByRole('group', { name: 'plate_h' });
  await expect(plate.getByRole('textbox', { name: 'Expression of plate_h' })).toHaveValue('base_t * 12');
  await expect(plate).toContainText('48.00 mm');
  // A plain number gets a slider; an expression does not.
  await expect(parameters.getByRole('slider', { name: 'Value of base_t' })).toHaveValue('4');
  await expect(plate.getByRole('slider')).toHaveCount(0);
  // A parameter that does not evaluate says so, and why in its tooltip.
  const broken = parameters.getByRole('group', { name: 'wall_t' }).getByText('Does not evaluate');
  await expect(broken).toHaveAttribute('title', 'unknown parameter shell_t');
  expect(errors).toEqual([]);
});

test('undo and redo go to the core and the history follows its patches', async ({ page }) => {
  await open(page);
  const undo = header(page).getByRole('button', { name: 'Undo' });
  const redo = header(page).getByRole('button', { name: 'Redo' });
  await expect(undo).toBeDisabled();

  await openProject(page, '/projects/gearbox');
  await expect(undo).toBeEnabled();
  await expect(redo).toBeDisabled();

  await page.getByRole('tab', { name: 'History' }).click();
  const history = page.getByRole('list', { name: 'Steps, newest first' });
  await expect(history.getByRole('listitem')).toHaveText(['Set plate_h', 'Set base_t']);
  await expect(history.getByRole('listitem').first()).toHaveAttribute('aria-current', 'step');

  await page.keyboard.press('Control+Z');
  await expect(history.getByRole('listitem')).toHaveText(['Set plate_h undone', 'Set base_t']);
  // The parameter comes back as the core sends it.
  await expect(panel(page).getByRole('textbox', { name: 'Expression of plate_h' })).toHaveValue('base_t * 10');
  await expect(header(page).getByRole('img', { name: 'Unsaved changes' })).toBeVisible();
  await expect(status(page)).toContainText('Unsaved changes');
  await expect(redo).toBeEnabled();

  await undo.click();
  await expect(undo).toBeDisabled();
  await page.keyboard.press('Control+Shift+Z');
  await expect(history.getByRole('listitem')).toHaveText(['Set plate_h undone', 'Set base_t']);

  // Each step was based on the model revision the window showed.
  const sent = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command.startsWith('edit_')).map((c) => [c.command, c.args]),
  );
  expect(sent).toEqual([
    ['edit_undo', { based_on: 0 }],
    ['edit_undo', { based_on: 1 }],
    ['edit_redo', { based_on: 2 }],
  ]);
});

test('a crash recovery waits for the user before anything else (F-115)', async ({ page }) => {
  await open(page);
  await openProject(page, '/projects/crashed');

  const dialog = recovery(page);
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('crashed closed before its last edits were saved');
  await expect(dialog.getByRole('list', { name: 'Edits that were not saved' }).getByRole('listitem')).toHaveText([
    'Set base_t',
    'Set plate_h',
  ]);

  // Escape does not dismiss it, and no shortcut reaches the window behind.
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+K');
  await expect(dialog).toBeVisible();
  await expect(page.getByRole('dialog', { name: 'Command palette' })).toHaveCount(0);

  await dialog.getByRole('button', { name: 'Restore edits' }).click();
  await expect(dialog).toBeHidden();
  await expect(header(page)).toContainText('crashed');
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(page.getByRole('list', { name: 'Steps, newest first' }).getByRole('listitem')).toHaveText([
    'Set plate_h',
    'Set base_t',
  ]);
});

test('after a cut-off save only restoring is offered', async ({ page }) => {
  await open(page);
  await openProject(page, '/projects/cut-off');
  const dialog = recovery(page);
  await expect(dialog).toContainText('Part of the journal was damaged');
  await expect(dialog).toContainText('Only restoring makes the files whole again');
  await expect(dialog.getByRole('button', { name: 'Discard edits' })).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Restore edits' })).toBeFocused();
});

test('a failed command shows why, in the UI language, until dismissed', async ({ page }) => {
  await open(page);
  await openProject(page, '/somewhere/else');
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('This folder holds no project.');
  await expect(alert).toContainText('/somewhere/else holds no project');
  await expect(header(page)).toContainText('No project open');

  await alert.getByRole('button', { name: 'Dismiss' }).click();
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('two quick undos both land, each based on the step before (F-205)', async ({ page }) => {
  await open(page);
  await openProject(page, '/projects/gearbox');
  await expect(header(page)).toContainText('gearbox');
  await page.getByRole('tab', { name: 'History' }).click();

  await page.keyboard.press('Control+Z');
  await page.keyboard.press('Control+Z');
  const history = page.getByRole('list', { name: 'Steps, newest first' });
  await expect(history.getByRole('listitem')).toHaveText(['Set plate_h undone', 'Set base_t undone']);
  await expect(page.getByRole('alert')).toHaveCount(0);
  const sent = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'edit_undo').map((c) => c.args),
  );
  expect(sent).toEqual([{ based_on: 0 }, { based_on: 1 }]);
});

test('a lost patch makes the window ask for a snapshot', async ({ page }) => {
  await open(page);
  await openProject(page, '/projects/gearbox');
  await expect(header(page)).toContainText('gearbox');
  expect(await calls(page, 'project_snapshot')).toBe(1);

  // The undo's patch is lost on the way. The undo's answer names the
  // revision it reached, so the window asks for the state instead.
  await page.evaluate(() => window.__acwMockCore?.dropPatches(1));
  await page.keyboard.press('Control+Z');
  await page.getByRole('tab', { name: 'History' }).click();
  const history = page.getByRole('list', { name: 'Steps, newest first' });
  await expect(history.getByRole('listitem')).toHaveText(['Set plate_h undone', 'Set base_t']);
  expect(await calls(page, 'project_snapshot')).toBe(2);
});

test('a failed save shows in the status bar until a save works (NF-10)', async ({ page }) => {
  await open(page);
  await openProject(page, '/projects/gearbox');
  await expect(status(page)).toContainText('Saved');

  await page.evaluate(() => window.__acwMockCore?.failSaves({ code: 'io', detail: 'disk full' }));
  const failed = status(page).getByText('Not saved: The files could not be read or written.');
  await expect(failed).toBeVisible();
  await expect(failed).toHaveAttribute('title', 'disk full');

  await page.evaluate(() => window.__acwMockCore?.failSaves(null));
  await expect(failed).toHaveCount(0);
});

test('the window answers within 100 ms while the core is busy (NF-05)', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.slow('project_open', 3000));
  await openProject(page, '/projects/gearbox');
  await expect(status(page).getByRole('status')).toHaveText('Working…');

  // Measured in the page, from the key event to the frame that shows the
  // palette, while the open is still under way.
  const elapsed = await page.evaluate(
    () =>
      new Promise<number>((resolve) => {
        const start = performance.now();
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));
        const check = () => {
          if (document.querySelector('dialog[open]')) {
            resolve(performance.now() - start);
          } else {
            requestAnimationFrame(check);
          }
        };
        requestAnimationFrame(check);
      }),
  );
  console.log(`NF-05 with a busy core: palette shown after ${elapsed.toFixed(1)} ms`);
  expect(elapsed).toBeLessThan(100);
  await expect(status(page).getByRole('status')).toHaveText('Working…');
  await page.keyboard.press('Escape');
  await expect(header(page)).toContainText('gearbox', { timeout: 5000 });
  await expect(status(page).getByRole('status')).toHaveText('');
});
