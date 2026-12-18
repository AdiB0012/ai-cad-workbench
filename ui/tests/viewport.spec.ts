import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The viewport draws each part's meshes as the core lists them (F-109,
// AD-05). The mocked core makes each part a box and serves its bytes the way
// the mesh:// scheme does.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const header = (page: Page) => page.getByRole('banner');

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText('gearbox');
}

/** Records each mesh the viewport asks the core for. */
async function recordLoads(page: Page) {
  await page.evaluate(() => {
    const mock = window.__acwMockCore;
    if (!mock) throw new Error('no mocked core');
    const loads: string[] = [];
    const original = mock.mesh.bind(mock);
    mock.mesh = (handle: string) => {
      loads.push(handle);
      return original(handle);
    };
    (window as unknown as { __loads: string[] }).__loads = loads;
  });
  return () => page.evaluate(() => [...(window as unknown as { __loads: string[] }).__loads]);
}

async function handles(page: Page) {
  const snapshot = await page.evaluate(() => window.__acwMockCore?.invoke('project_snapshot'));
  return snapshot?.slices.meshes.flatMap((m) => m.bodies.map((b) => b.handle)) ?? [];
}

test('an opened project shows its parts, and an edit and its undo replace their meshes', async ({ page }) => {
  const { errors, outside } = await open(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  const loads = await recordLoads(page);
  await openGearbox(page);
  // Two boxes of twelve triangles.
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await expect(canvas(page)).toHaveAttribute('data-triangles', '24');
  const first = await handles(page);
  expect((await loads()).sort()).toEqual([...first].sort());

  const expression = panel(page).getByRole('textbox', { name: 'Expression of base_t' });
  await expression.fill('6 mm');
  await expression.press('Enter');
  await expect.poll(() => handles(page)).not.toEqual(first);
  const edited = await handles(page);
  // Only the motor mount changed; the gear's mesh is the one already drawn.
  expect(edited[1]).toBe(first[1]);
  await expect.poll(loads).toContain(edited[0]);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');

  await header(page).getByRole('button', { name: 'Undo' }).click();
  await expect.poll(() => handles(page)).toEqual(first);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  // The mesh before the edit was kept: undo loads nothing again.
  expect((await loads()).filter((h) => h === first[0])).toHaveLength(1);
  await expect(page.getByRole('status', { name: 'View status' })).toHaveCount(0);

  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Close project');
  await page.keyboard.press('Enter');
  await expect(header(page)).toContainText('No project open');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a mesh that does not load is named with why, and the rest still shows', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const mock = window.__acwMockCore;
    if (!mock) throw new Error('no mocked core');
    const original = mock.mesh.bind(mock);
    let first = true;
    mock.mesh = (handle: string) => {
      if (first) {
        first = false;
        return Promise.reject(new Error('404 no such mesh'));
      }
      return original(handle);
    };
  });
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  await expect(page.getByRole('status', { name: 'View status' })).toHaveText(
    'Not shown, motor_mount: 404 no such mesh',
  );
});
