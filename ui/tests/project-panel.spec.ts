import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// The project panel (spec section 7, "Layout"; ACW-117): one line per part
// with the details of the open one only, the project's bought parts, and
// the open part's features, in sections that fold. The mocked project
// `full-car` has thirty parts with what is bought for them. What the core
// counts and measures is tested in crates/acw-core/tests/gist.rs.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const section = (page: Page, name: string) => panel(page).getByRole('region', { name, exact: true });
/** The line that folds a section and says how much it holds. */
const head = (page: Page, name: string) => section(page, name).getByRole('heading').getByRole('button').first();
const rows = (page: Page) => section(page, 'Parts').locator('.part');
/** Each part's line: its height, the room its name has, and whether something runs past it. */
const lines = (page: Page) =>
  rows(page).evaluateAll((all) =>
    all.map((row) => ({
      height: Math.round(row.getBoundingClientRect().height),
      name: Math.round(row.querySelector('button')!.getBoundingClientRect().width),
      cut: [row, row.querySelector('.status')!].some((el) => el.scrollWidth > el.clientWidth),
    })),
  );
const part = (page: Page, id: string) => panel(page).getByRole('button', { name: called(id), exact: true });
const eye = (page: Page, id: string) => panel(page).getByRole('button', { name: new RegExp(`^(Hide|Show) ${called(id)}$`) });
const details = (page: Page) => section(page, 'Parts').getByRole('group', { name: /^Details of/ });
const bought = (page: Page, name: string) => section(page, 'Components').getByRole('button', { name });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);
const selection = (page: Page) => page.getByRole('region', { name: 'Selection' }).getByRole('listitem');
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const palette = (page: Page) => page.getByRole('dialog', { name: 'Command palette' });

async function openProject(page: Page, name = 'full-car') {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  return opened;
}

async function command(page: Page, text: string) {
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill(text);
  await page.keyboard.press('Enter');
  await expect(palette(page)).toHaveCount(0);
}

const kept = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'panel_set').map((c) => c.args) ?? []);

test('a car of thirty parts is one line each, and only the open part has its details', async ({ page }) => {
  const { errors, outside } = await openProject(page);
  await expect(rows(page)).toHaveCount(30);
  await expect(head(page, 'Parts')).toHaveText(/Parts\s*30/);
  // Every line is as high as the next, so none carries a part's details.
  expect([...new Set((await lines(page)).map((line) => line.height))]).toEqual([28]);
  await expect(rows(page).nth(6)).toHaveText('Nose cone Printed');
  await expect(rows(page).nth(17)).toHaveText('Battery tray Modeled · 1 warning');

  // The first part is open. A click on another one opens that instead.
  await expect(details(page)).toHaveCount(1);
  await expect(details(page)).toHaveAccessibleName('Details of Chassis front');
  await part(page, 'battery_tray').click();
  await expect(details(page)).toHaveCount(1);
  await expect(details(page)).toHaveAccessibleName('Details of Battery tray');
  await expect(details(page)).toContainText('Bambu Lab P1S · 0.4 mm nozzle · PLA');
  await expect(details(page)).toContainText(/≈ \d+\.\d g/);
  await expect(details(page).getByRole('button', { name: 'Export Battery tray' })).toBeVisible();
  await expect(panel(page).getByRole('listbox')).toHaveAccessibleName('Features of Battery tray');

  // The list scrolls by itself: the sections below it stay in the window, and so does the part that opens.
  await expect(head(page, 'Components')).toBeInViewport();
  await expect(head(page, 'Features')).toBeInViewport();
  await expect(part(page, 'halo')).not.toBeInViewport();
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_set', { target: { part: { part: 'halo' } }, add: false }));
  await expect(part(page, 'halo')).toBeInViewport({ ratio: 1 });
  await expect(details(page)).toHaveAccessibleName('Details of Halo');
  await expect(details(page)).toBeInViewport({ ratio: 1 });
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the status of a part is whole in any font, and its name keeps a few letters in the narrowest panel', async ({ page }) => {
  await openProject(page);
  await expect(rows(page).nth(17)).toHaveText('Battery tray Modeled · 1 warning');
  // Letters set apart until this status is 140 px wide stand for the widest
  // font, whatever the fonts of this computer are.
  const status = rows(page).nth(17).locator('.status');
  const spacing = await status.evaluate((el) => (140 - el.getBoundingClientRect().width) / el.textContent.length);
  await rows(page).evaluateAll((all, px) => all.forEach((row) => ((row as HTMLElement).style.letterSpacing = `${px}px`)), spacing);
  await expect.poll(() => status.evaluate((el) => Math.round(el.getBoundingClientRect().width))).toBe(140);
  const wide = await lines(page);
  expect([...new Set(wide.map((line) => line.height))]).toEqual([28]);
  expect(Math.min(...wide.map((line) => line.name))).toBeGreaterThan(50);

  await page.getByRole('separator', { name: 'Resize the project panel' }).press('Home');
  const narrow = await lines(page);
  expect(narrow[17]!.height).toBeGreaterThan(28);
  expect(Math.min(...narrow.map((line) => line.name))).toBeGreaterThan(50);
  expect(narrow.filter((line) => line.cut)).toEqual([]);
});

test('the features say what they are with their main size, and why in the tooltip', async ({ page }) => {
  await openProject(page);
  await part(page, 'motor_mount').click();
  await expect(head(page, 'Features')).toHaveText(/Features\s*6/);
  const lines = panel(page).getByRole('listbox', { name: 'Features of Motor mount' }).getByRole('option');
  await expect(lines).toHaveCount(6);
  await expect(feature(page, 'motor_mount.body').locator('.gist')).toHaveText('Extrude 8 mm');
  await expect(feature(page, 'motor_mount.bore').locator('.gist')).toHaveText('Hole Ø13');
  await expect(feature(page, 'motor_mount.edges').locator('.gist')).toHaveText('Fillet R2');
  await expect(feature(page, 'motor_mount.motor').locator('.gist')).toHaveText('Brushless motor');
  await expect(feature(page, 'motor_mount.bore')).toHaveAttribute('title', 'bore · Hole Ø13\nThe motor boss sits in it');
  await part(page, 'battery_tray').click();
  await expect(feature(page, 'battery_tray.strap_slots').locator('.gist')).toHaveText('Slot × 2');
});

test('what is bought is counted across the project, and a click selects it in the view (F-401, F-110)', async ({ page }) => {
  const { errors } = await openProject(page, 'full-car');
  await expect(canvas(page)).not.toHaveAttribute('data-bodies', '0');
  // Three chassis pieces with four inserts each, three floor pieces with four screws each.
  await expect(bought(page, 'M3 × 5.7 heat insert')).toHaveAccessibleName('M3 × 5.7 heat insert × 12');
  await expect(bought(page, 'M3 × 8 countersunk screw')).toHaveAccessibleName('M3 × 8 countersunk screw × 12');
  await expect(bought(page, '608 bearing')).toHaveAccessibleName('608 bearing × 4');
  const kinds = await section(page, 'Components').getByRole('listitem').count();
  await expect(head(page, 'Components')).toHaveText(new RegExp(`Components\\s*${kinds}$`));

  // The parts that hold it show again, and the first of them opens at the feature that places it.
  await eye(page, 'floor_rear').click();
  await expect(eye(page, 'floor_rear')).toHaveAccessibleName('Show Floor rear');
  await bought(page, 'M3 × 8 countersunk screw').click();
  await expect(selection(page)).toHaveCount(3);
  await expect(selection(page).filter({ hasText: 'Floor rear' })).toHaveText(/Floor rear: Screws/);
  await expect(bought(page, 'M3 × 8 countersunk screw')).toHaveAttribute('aria-pressed', 'true');
  await expect(eye(page, 'floor_rear')).toHaveAccessibleName('Hide Floor rear');
  await expect(details(page)).toHaveAccessibleName('Details of Floor front');
  await expect(feature(page, 'floor_front.screws')).toHaveAttribute('aria-selected', 'true');
  expect(Number(await canvas(page).getAttribute('data-marked'))).toBeGreaterThan(0);

  // A part that holds some stays open. The palette selects it too (NF-20).
  await part(page, 'floor_rear').click();
  await expect(bought(page, 'M3 × 8 countersunk screw')).toHaveAttribute('aria-pressed', 'false');
  await command(page, 'Select M3 × 8 countersunk');
  await expect(selection(page)).toHaveCount(3);
  await expect(details(page)).toHaveAccessibleName('Details of Floor rear');

  // The assistant gets each as a feature of its part, and Escape's button lets go of all.
  await page.getByRole('region', { name: 'Selection' }).getByRole('button', { name: 'Clear the selection' }).click();
  await expect(selection(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a pick goes when another part opens, so nothing works on a feature that does not show', async ({ page }) => {
  await openProject(page, 'gearbox');
  const suppress = palette(page).locator('[data-action-id="feature.suppress"]');
  await feature(page, 'motor_mount.bolt_holes').click();
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('Suppress');
  await expect(suppress).toHaveAttribute('aria-disabled', 'false');
  await page.keyboard.press('Escape');
  await part(page, 'spur_gear').click();
  await expect(details(page)).toHaveAccessibleName('Details of Spur gear');
  await expect(panel(page).getByRole('region', { name: 'Properties' })).toHaveCount(0);
  // The palette can do nothing to the holes either.
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('Suppress');
  await expect(suppress).toHaveAttribute('aria-disabled', 'true');
  await page.keyboard.press('Escape');

  // The part last in view stays open, with the form in it, when nothing is selected.
  await section(page, 'Prints').getByRole('button', { name: 'Mark as printed…' }).click();
  await section(page, 'Prints').getByRole('textbox', { name: /Note/ }).fill('Teeth are sharp');
  await page.getByRole('region', { name: 'Selection' }).getByRole('button', { name: 'Clear the selection' }).click();
  await expect(selection(page)).toHaveCount(0);
  await expect(details(page)).toHaveAccessibleName('Details of Spur gear');
  await expect(section(page, 'Prints').getByRole('textbox', { name: /Note/ })).toHaveValue('Teeth are sharp');
});

test('the prints have no section to fold in Print prep, where they stand beside the assistant', async ({ page }) => {
  await openProject(page, 'gearbox');
  const fold = palette(page).getByRole('option', { name: /^Fold or open: Prints/ });
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('Fold or open: Prints');
  await expect(fold).toHaveAttribute('aria-disabled', 'false');
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+3');
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('Fold or open: Prints');
  await expect(fold).toHaveAttribute('aria-disabled', 'true');
});

test('sections fold from the mouse, the keyboard and the palette, and the core keeps how they were left', async ({ page }) => {
  const { errors } = await openProject(page);
  for (const name of ['Parts', 'Components', 'Features', 'Prints', 'Parameters']) {
    await expect(head(page, name)).toHaveAttribute('aria-expanded', 'true');
  }
  await head(page, 'Components').click();
  await expect(head(page, 'Components')).toHaveAttribute('aria-expanded', 'false');
  await expect(section(page, 'Components').getByRole('listitem')).toHaveCount(0);
  await expect.poll(() => kept(page)).toEqual([{ closed: ['components'], sizes: {} }]);

  // With the parts folded, the lines below say which part they are about.
  await head(page, 'Parts').focus();
  await page.keyboard.press('Enter');
  await expect(rows(page).first()).toBeHidden();
  await expect(head(page, 'Features')).toHaveText(/Features\s*Chassis front\s*5/);
  await expect(head(page, 'Prints')).toHaveText(/Prints\s*Chassis front\s*0/);
  await expect.poll(async () => (await kept(page)).at(-1)).toEqual({ closed: ['parts', 'components'], sizes: {} });
  await page.keyboard.press('Space');
  await expect(head(page, 'Parts')).toHaveAttribute('aria-expanded', 'true');
  await expect(head(page, 'Parts')).toBeFocused();

  await command(page, 'Fold or open: Components');
  await expect(head(page, 'Components')).toHaveAttribute('aria-expanded', 'true');
  await expect.poll(async () => (await kept(page)).at(-1)).toEqual({ closed: [], sizes: {} });
  expect(errors).toEqual([]);
});

test('the window starts with the sections as they were left, and opens one it needs', async ({ page }) => {
  // What the core kept from the last start is there before the window asks.
  await page.addInitScript(() => {
    let mock: Window['__acwMockCore'];
    Object.defineProperty(window, '__acwMockCore', {
      get: () => mock,
      set: (made: NonNullable<Window['__acwMockCore']>) => {
        mock = made;
        void made.invoke('panel_set', { closed: ['features', 'parameters'], sizes: {} });
      },
    });
  });
  await openProject(page, 'gearbox');
  await expect(head(page, 'Features')).toHaveAttribute('aria-expanded', 'false');
  await expect(head(page, 'Parameters')).toHaveAttribute('aria-expanded', 'false');
  await expect(head(page, 'Parts')).toHaveAttribute('aria-expanded', 'true');
  await expect(feature(page, 'motor_mount.base')).toBeHidden();
  // What it took over is not sent back.
  expect(await kept(page)).toHaveLength(1);

  // The search opens the section of what it found (NF-20).
  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('bolt holes');
  await page.keyboard.press('Enter');
  await expect(feature(page, 'motor_mount.bolt_holes')).toBeFocused();
  await expect(head(page, 'Features')).toHaveAttribute('aria-expanded', 'true');
  await expect(head(page, 'Parameters')).toHaveAttribute('aria-expanded', 'false');
  await command(page, 'plate_h');
  await expect(page.locator('[data-parameter="plate_h"] :focus')).toHaveCount(1);
  await expect(head(page, 'Parameters')).toHaveAttribute('aria-expanded', 'true');
});

test('a feature that a waiting change alters is marked until the change is decided (F-205)', async ({ page }) => {
  await openProject(page, 'gearbox');
  await page.evaluate(() => {
    const call = (id: string, tool: string, input: unknown) => ({ id, tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = { summary: 'Wider holes', steps: ['Widen the holes'], assertions: [] };
    window.__acwMockCore?.scriptReply({ pieces: ['Plan.'], calls: [call('c1', 'submit_plan', plan)] });
    const wider = { part: 'motor_mount', id: 'bolt_holes', set: { diameter_mm: 5 } };
    window.__acwMockCore?.scriptReply({ pieces: ['Building.'], calls: [call('c2', 'set_feature', wider)] });
    window.__acwMockCore?.scriptReply({ pieces: ['Built.'] });
  });
  await page.getByRole('textbox', { name: 'Message to the assistant' }).fill('Wider holes, please.');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Approve and build' }).click();
  const holes = feature(page, 'motor_mount.bolt_holes');
  await expect(holes.locator('.gist')).toHaveText(/· changed$/);
  await expect(holes).toHaveAccessibleName(/^Bolt holes Hole Ø[\d.]+ × 4 · changed$/);
  await expect(panel(page).locator('[data-change]')).toHaveCount(1);
  await page.getByRole('list', { name: 'Conversation' }).getByRole('button', { name: 'Accept' }).click();
  await expect(panel(page).locator('[data-change]')).toHaveCount(0);
  await expect(holes.locator('.gist')).toHaveText('Hole Ø5 × 4');
});

test('the keyboard reaches each part, its details and its features in the order they stand', async ({ page }) => {
  await openProject(page, 'gearbox');
  await head(page, 'Parts').focus();
  const focused = () =>
    page.evaluate(() => {
      const at = document.activeElement as HTMLElement | null;
      return at?.dataset.action ?? at?.dataset.feature ?? at?.tagName ?? '';
    });
  const order: string[] = [];
  for (let i = 0; i < 24 && !order.includes('motor_mount.outline'); i++) {
    await page.keyboard.press('Tab');
    order.push(await focused());
  }
  const at = (id: string) => order.indexOf(id);
  const wanted = [
    'part.new',
    'part.eye.motor_mount',
    'selection.part.motor_mount',
    'target.choose.motor_mount',
    'part.eye.spur_gear',
    'selection.part.spur_gear',
    'tree.section.components',
    'tree.section.features',
    'motor_mount.outline',
  ];
  expect(wanted.map((id) => [id, at(id) >= 0])).toEqual(wanted.map((id) => [id, true]));
  expect(wanted.map(at)).toEqual(wanted.map(at).sort((a, b) => a - b));

  // Enter opens another part, and the focus stays on its line.
  await part(page, 'spur_gear').focus();
  await page.keyboard.press('Enter');
  await expect(details(page)).toHaveAccessibleName('Details of Spur gear');
  await expect(part(page, 'spur_gear')).toBeFocused();
  await expect(part(page, 'spur_gear')).toHaveAttribute('aria-pressed', 'true');
});

test('a part that is not open exports from the palette, and its line says how it went (F-702)', async ({ page }) => {
  await openProject(page, 'gearbox');
  await command(page, 'Export Spur gear STEP');
  const row = section(page, 'Parts').locator('li[data-part="spur_gear"]');
  await expect(row).toContainText(/Saved exports\/Spur gear-.*\.step/);
  await expect(details(page)).toHaveAccessibleName('Details of Motor mount');
});

test('the list of parts scrolls to what an export says (F-702)', async ({ page }) => {
  await openProject(page);
  const saved = (name: string) => section(page, 'Parts').getByText(new RegExp(`^Saved exports/${name}-`));
  // The last part of thirty, whose line is out of sight.
  await expect(part(page, 'halo')).not.toBeInViewport();
  await command(page, 'Export Halo STEP');
  await expect(saved('Halo')).toBeInViewport({ ratio: 1 });
  // And one that is open at the lower edge of the list.
  await part(page, 'halo').click();
  await details(page).getByRole('button', { name: 'Export Halo' }).click();
  await page.getByRole('menu', { name: 'Export Halo' }).getByRole('menuitem', { name: /^STL/ }).click();
  await expect(saved('Halo')).toContainText('.stl');
  await expect(saved('Halo')).toBeInViewport({ ratio: 1 });
});

test('the panel scrolls to what an export says, after the list of parts did (F-703)', async ({ page }) => {
  await openProject(page);
  const saved = (name: string) => section(page, 'Parts').getByText(new RegExp(`^Saved exports/${name}-`));
  // The list scrolls first and moves what the panel is to show.
  for (const [id, name] of [
    ['halo', 'Halo'],
    ['steering_rack', 'Steering rack'],
  ] as const) {
    await command(page, `Select ${name}`);
    await expect(part(page, id)).toHaveAttribute('aria-pressed', 'true');
    await panel(page).getByRole('slider').last().scrollIntoViewIfNeeded();
    await expect(part(page, id)).not.toBeInViewport();
    await command(page, `Export ${name} STEP`);
    await expect(saved(name)).toBeInViewport({ ratio: 1 });
  }
});

test('the panel speaks German (NF-19)', async ({ page }) => {
  await openProject(page, 'gearbox');
  await page.getByRole('button', { name: 'EN', exact: true }).click();
  const tree = page.getByRole('complementary', { name: 'Projekt', exact: true });
  await expect(tree.getByRole('region')).toHaveCount(6);
  await expect(tree.getByRole('region', { name: 'Entscheidungen' })).toContainText('etwa „immer M3“');
  await expect(tree.getByRole('region', { name: 'Komponenten' })).toContainText('Noch keine Schrauben');
  await expect(tree.getByRole('listbox', { name: 'Features von Motor mount' }).getByRole('option').nth(2)).toHaveAccessibleName(
    'Bolt holes Bohrung Ø3,2 × 4',
  );
});
