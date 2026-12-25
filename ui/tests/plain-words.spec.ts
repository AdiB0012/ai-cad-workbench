import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Notes and statuses in plain words (ACW-216, F-900, F-107): what the window
// says about a feature, a part and a refusal holds no code, no JSON and no
// id in quotes, and only a refusal is red. The words themselves are in
// src/lib/edit/describe.test.ts, refusal.test.ts and warnings.test.ts.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const properties = (page: Page) => panel(page).getByRole('region', { name: 'Properties' });
const statuses = (page: Page) => panel(page).getByRole('region', { name: 'Parts' }).locator('.status');
const checks = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const REPORT = 'Save a problem report…';

async function openProject(page: Page, folder: string) {
  const opened = await open(page);
  await page.evaluate((f) => window.__acwMockCore?.pickFolder(f), folder);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(folder.split('/').pop() ?? '');
  return opened;
}

const colour = (page: Page, name: string) =>
  page.evaluate((token) => {
    const probe = document.body.appendChild(document.createElement('i'));
    probe.style.color = `var(${token})`;
    const seen = getComputedStyle(probe).color;
    probe.remove();
    return seen;
  }, name);

test('a feature shows its inputs by name, positions as X and Y, and a default fit as a note', async ({ page }) => {
  const { errors, outside } = await openProject(page, '/projects/enclosure');
  await panel(page).getByRole('option', { name: /^Inserts/ }).click();
  const props = properties(page);
  await expect(props).toContainText('Lid · Inserts Insert hole');
  const positions = props.getByRole('list', { name: 'Position of Lid · Inserts' });
  await expect(positions.getByRole('listitem')).toHaveText(['X -24 mm, Y -14 mm', 'X 24 mm, Y -14 mm', 'X 24 mm, Y 14 mm', 'X -24 mm, Y 14 mm']);
  await expect(props.getByRole('term').filter({ hasText: 'Position' })).toHaveAttribute('title', 'at');

  const size = props.getByRole('textbox', { name: 'Size of Lid · Inserts' });
  await size.fill('M4');
  await size.press('Enter');
  const said = props.getByRole('status');
  await expect(said).toContainText('Default fits.');
  await expect(said).toContainText('Volume');
  const note = said.locator('li').first();
  await expect(note).toHaveAttribute('title', '"inserts" is sized by a default fit table');
  await expect(note.locator('.badge')).toHaveClass(/note/);
  expect(await note.evaluate((li) => getComputedStyle(li).color)).not.toBe(await colour(page, '--bad'));
  const words = await props.innerText();
  expect(words).not.toMatch(/[A-Z]+_[A-Z]+|[{}"]|_mm\b/);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a refusal says where and why in the window’s language, in red', async ({ page }) => {
  await openProject(page, '/projects/gearbox');
  await panel(page).getByRole('option', { name: /^Base/ }).click();
  const distance = properties(page).getByRole('textbox', { name: 'Distance (mm) of Motor mount · Base' });
  await distance.fill('0');
  await distance.press('Enter');
  const refusal = properties(page).getByRole('status').locator('li');
  await expect(refusal).toHaveText('Refused: Motor mount · Base · Distance. It must be above zero, not 0 mm.');
  expect(await refusal.evaluate((li) => getComputedStyle(li).color)).toBe(await colour(page, '--bad'));
  await expect(refusal).toHaveAttribute('title', 'distance_mm must be more than 0 mm, not 0 mm');
  await expect(page.getByRole('button', { name: REPORT })).toHaveCount(0);
});

test('failures and warnings of a part are counted apart', async ({ page }) => {
  await openProject(page, '/projects/workshop');
  await expect(statuses(page).first()).toHaveText('Modeled · 1 warning');
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['base.side[front]'] },
      { check: 'island', status: 'fail', count: 1, faces: ['base.start'] },
    ]),
  );
  await expect(statuses(page).first()).toHaveText('Modeled · 1 failure, 1 warning');
});

test('a part without a shape says so, and offers no problem report', async ({ page }) => {
  await openProject(page, '/projects/workshop');
  await expect(statuses(page).nth(2)).toHaveText('Planned');
  await page.getByRole('tab', { name: 'Checks' }).click();
  await expect(checks(page)).toContainText('Not checked: it has no shape yet.');
  await expect(checks(page).getByRole('button', { name: REPORT })).toHaveCount(0);
});
