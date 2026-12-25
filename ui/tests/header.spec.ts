import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The header and the status bar (spec section 7): the part in view beside
// the project's name, the search field that finds parts, features and
// parameters (NF-20), and what the bar says about the last rebuild (NF-02),
// the model in use (UC-08) and the connections (F-304).

const header = (page: Page) => page.getByRole('banner');
const status = (page: Page) => page.getByRole('contentinfo', { name: 'Status' });
const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main', { includeHidden: true }).locator('canvas');
const selection = (page: Page) => page.getByRole('region', { name: 'Selection' });
const search = (page: Page) => header(page).getByRole('button', { name: 'Search', exact: true });
const palette = (page: Page) => page.getByRole('dialog', { name: 'Command palette' });
const options = (page: Page) => palette(page).getByRole('option');
const inView = (page: Page) => header(page).getByTestId('selected-part');
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });

async function openProject(page: Page, name: string) {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText(name);
  return opened;
}

/** Types `query` into the header's search field and waits until it lists something. */
async function find(page: Page, query: string) {
  await search(page).click();
  await palette(page).getByRole('combobox').fill(query);
  await expect(options(page).first()).toBeVisible();
}

/** How far the model's point `at` shows from the middle of the picture, in pixels. */
async function offCentre(page: Page, at: [number, number, number]): Promise<number> {
  const { width, height } = (await canvas(page).boundingBox())!;
  const [x, y] = await page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], at);
  return Math.hypot(x! - width / 2, y! - height / 2);
}

/** The middle of the mocked project `car`'s side pod and of its front wheel. */
const POD: [number, number, number] = [60, 40, 20];
const WHEEL: [number, number, number] = [60, 0, 12.5];

/** Makes `part` of the mocked project `car` `depth` mm deep by hand, so it rebuilds. */
const deepen = (page: Page, part: string, depth: number, based_on: number) =>
  page.evaluate(
    ([part, distance_mm, based_on]) =>
      window.__acwMockCore?.invoke('edit_call', {
        tool: 'set_feature',
        input: { part, id: 'body', set: { distance_mm } },
        label: 'Deeper',
        based_on,
      }),
    [part, depth, based_on] as const,
  );

test("typing a part's name in the search field selects it and turns the view to it", async ({ page }) => {
  const { errors, outside } = await openProject(page, 'car');
  await expect(inView(page)).toHaveCount(0);
  // Hidden, and with another part near the middle: the search brings it back.
  await project(page).getByRole('button', { name: 'Hide Side pod' }).click();
  await project(page).getByRole('button', { name: 'Wheel rear', exact: true }).click();
  await expect(inView(page)).toHaveText(/Selected part:\s*Wheel rear/);
  await page.keyboard.press('f');
  expect(await offCentre(page, POD)).toBeGreaterThan(20);

  await find(page, 'side pod');
  await expect(options(page).first()).toHaveText(/^Side pod\s*Part\s*$/);
  await expect(options(page).first()).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Enter');
  await expect(palette(page)).toBeHidden();
  await expect(selection(page).getByRole('listitem')).toHaveText(['Side pod (the whole part)']);
  await expect(inView(page)).toHaveText(/Side pod/);
  await expect(project(page).getByRole('button', { name: 'Hide Side pod' })).toBeVisible();
  await expect.poll(() => offCentre(page, POD)).toBeLessThan(2);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a part found before its first rebuild is framed once it is there', async ({ page }) => {
  await open(page);
  const next = await page.evaluateHandle(() => {
    window.__acwMockCore!.pickFolder('/projects/car');
    return window.__acwMockCore!.buildOneByOne();
  });
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  await find(page, 'side_pod');
  await page.keyboard.press('Enter');
  await expect(inView(page)).toHaveText(/Side pod/);
  // The nose cone comes first, then the side pod.
  await next.evaluate((build) => build());
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  expect(await offCentre(page, POD)).toBeGreaterThan(20);
  await next.evaluate((build) => build());
  await expect.poll(() => offCentre(page, POD)).toBeLessThan(2);
  // The parts after it leave the view there.
  await next.evaluate((build) => build());
  await expect(canvas(page)).toHaveAttribute('data-bodies', '3');
  expect(await offCentre(page, POD)).toBeLessThan(2);
});

test('the search finds features and parameters, and opens the project panel at them', async ({ page }) => {
  await openProject(page, 'gearbox');
  await page.keyboard.press('Control+B');
  await expect(project(page)).toBeHidden();
  await find(page, 'extrude spur');
  await options(page).filter({ hasText: 'extrude in Spur gear' }).click();
  await expect(project(page)).toBeVisible();
  const focused = page.locator('[data-feature^="spur_gear."]:focus');
  await expect(focused).toHaveAttribute('aria-selected', 'true');
  await expect(focused).toContainText('Extrude');
  await expect(inView(page)).toHaveText(/Spur gear/);

  await page.keyboard.press('Control+K');
  await palette(page).getByRole('combobox').fill('plate h');
  await expect(options(page).first()).toHaveText(/^plate_h\s*Parameter, 48\.00 mm\s*$/);
  await page.keyboard.press('Enter');
  await expect(page.locator('[data-parameter="plate_h"] :focus')).toHaveCount(1);
});

test('a feature of another part than the selected one brings its own part into view', async ({ page }) => {
  await openProject(page, 'car');
  await project(page).getByRole('button', { name: 'Nose cone', exact: true }).click();
  await expect(inView(page)).toHaveText(/Nose cone/);
  await find(page, 'extrude side_pod');
  await options(page).filter({ hasText: 'extrude in Side pod' }).click();
  await expect(inView(page)).toHaveText(/Side pod/);
  await expect(selection(page)).toHaveCount(0);
  await expect.poll(() => offCentre(page, POD)).toBeLessThan(2);
});

test('several selected parts are counted, and in Print prep the header names the part on the plate', async ({ page }) => {
  await openProject(page, 'car');
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_set', { target: { part: { part: 'nose_cone' } }, add: false }));
  await page.evaluate(() => window.__acwMockCore?.invoke('selection_set', { target: { part: { part: 'side_pod' } }, add: true }));
  await expect(inView(page)).toHaveText('2 parts selected');
  const before = await offCentre(page, WHEEL);
  expect(before).toBeGreaterThan(20);
  await page.keyboard.press('Control+3');
  await find(page, 'wheel_front');
  await page.keyboard.press('Enter');
  await expect(inView(page)).toHaveText(/Wheel front/);
  // Its plate stays as Print prep shows it.
  await expect(page.getByRole('button', { name: 'Print prep' })).toHaveAttribute('aria-pressed', 'true');

  // Back in Design, the view is where the user left it: the search is over.
  await page.keyboard.press('Control+1');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '3');
  expect(await offCentre(page, WHEEL)).toBeCloseTo(before, 0);
});

test('the status bar shows the revision and the time of the last rebuild (NF-02)', async ({ page }) => {
  await open(page);
  await expect(status(page)).not.toContainText('Rebuild');
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/car'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(status(page)).toContainText('Saved');
  await expect(status(page)).toContainText('Rev 0');
  // Opening rebuilds all four parts and starts the kernel.
  await expect(status(page)).toContainText('Rebuild 2.98 s with start-up');

  await deepen(page, 'side_pod', 45, 0);
  await expect(status(page)).toContainText('Rev 1');
  const rebuild = status(page).getByText('Rebuild 0.42 s', { exact: true });
  await expect(rebuild).toHaveAttribute('title', 'The last change rebuilt 1 part in 0.42 s.');
  // An undo goes back to what the kernel built before: nothing is rebuilt.
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(status(page)).toContainText('Rev 2');
  await expect(rebuild).toBeVisible();
});

test('the status bar follows a model switch, and each reply names the model that gave it (UC-08)', async ({ page }) => {
  await openProject(page, 'car');
  const say = async (text: string) => {
    await assistant(page).getByRole('textbox', { name: 'Message to the assistant' }).fill(text);
    await page.keyboard.press('Enter');
  };
  const replies = assistant(page).locator('li.message.assistant');
  await say('How long is the nose?');
  await expect(replies.nth(0)).toHaveAttribute('data-state', 'done');

  const command = async (name: string) => {
    await page.keyboard.press('Control+K');
    await palette(page).getByRole('combobox').fill(name);
    await page.keyboard.press('Enter');
  };
  await command('Talk to Opus 5.6 (Claude plan)');
  await expect(status(page)).toContainText(/Model:\s*Opus 5\.6\s*· in the cloud/);
  await say('And the side pod?');
  await expect(replies.nth(1)).toHaveAttribute('data-state', 'done');

  await page.evaluate(() =>
    window.__acwMockCore?.invoke('model_set', {
      provider: 'openai_compatible',
      model: 'qwen3-vl:8b',
      base_url: 'http://localhost:11434/v1',
    }),
  );
  await expect(status(page)).toContainText(/Model:\s*qwen3-vl:8b\s*· on this computer/);
  await say('And the wheels?');
  await expect(replies.nth(2)).toHaveAttribute('data-state', 'done');
  // The names of the earlier replies stay as they were.
  await expect(replies.locator('.from')).toHaveText([/Mock model/, /Opus 5\.6/, /qwen3-vl:8b/]);
});

test('the status bar follows local-only mode (F-304)', async ({ page }) => {
  await openProject(page, 'car');
  const localOnly = (on: boolean) => page.evaluate((o) => window.__acwMockCore?.invoke('privacy_set_local_only', { on: o }), on);
  const use = (provider: 'anthropic' | 'openai_compatible', model: string, base_url: string | null) =>
    page.evaluate((pick) => window.__acwMockCore?.invoke('model_set', pick), { provider, model, base_url });
  await use('openai_compatible', 'qwen3-vl:8b', 'http://localhost:11434/v1');
  await localOnly(true);
  // A model on this computer goes on.
  await expect(status(page).getByRole('button', { name: 'Local only' })).toBeVisible();
  await expect(status(page)).toContainText(/qwen3-vl:8b\s*· on this computer/);
  await localOnly(false);
  await expect(status(page).getByRole('button', { name: 'Local only' })).toHaveCount(0);

  await page.evaluate(() => window.__acwMockCore?.invoke('model_set', { provider: 'claude_code', model: 'claude-opus-5-6', base_url: null }));
  await expect(status(page)).toContainText(/Opus 5\.6\s*· in the cloud/);
  await localOnly(true);
  await expect(status(page)).toContainText(/Opus 5\.6\s*· off in local-only mode/);
  await localOnly(false);
  await expect(status(page)).toContainText(/Opus 5\.6\s*· in the cloud/);
});

test('the status bar counts the open connections and opens their log (F-304, NF-17)', async ({ page }) => {
  await openProject(page, 'car');
  const connections = status(page).getByRole('button', { name: /connections?$/ });
  await expect(connections).toHaveText('No open connections');
  await page.evaluate(() => {
    const to = { at: '2026-12-24T08:00:00Z', purpose: 'Anthropic', port: 443, allowed: true, local_only: false };
    window.__acwMockCore?.logConnection({ ...to, host: 'api.anthropic.com', open: true });
  });
  await expect(connections).toHaveText('1 open connection');
  await expect(connections).toHaveAttribute('title', 'Show the connection log. Open now: api.anthropic.com');
  await page.evaluate(() => {
    const to = { at: '2026-12-24T08:00:01Z', purpose: 'Claude Code', port: 443, allowed: true, local_only: false };
    window.__acwMockCore?.logConnection({ ...to, host: 'api.anthropic.com', open: true });
  });
  await expect(connections).toHaveText('2 open connections');

  await connections.click();
  const rows = settings(page).getByRole('table', { name: 'Connections in this session' }).getByRole('row');
  await expect(rows.nth(1)).toHaveText(/api\.anthropic\.com:443\s*Anthropic\s*Online\s*Open/);
  await page.evaluate(() => window.__acwMockCore?.endConnections());
  await expect(rows.nth(1)).toHaveText(/Online\s*Sent/);
  await page.keyboard.press('Escape');
  await expect(connections).toHaveText('No open connections');
});

test('in the smallest window the header keeps one row, and in a narrower one the search field is an icon', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  await openProject(page, 'car');
  await project(page).getByRole('button', { name: 'Wheel front', exact: true }).click();
  await expect(inView(page)).toHaveText(/Wheel front/);
  expect((await header(page).boundingBox())!.height).toBeLessThan(56);
  expect((await status(page).boundingBox())!.height).toBeLessThan(36);
  expect((await search(page).boundingBox())!.width).toBeGreaterThan(120);
  // German has the longer words.
  await status(page).getByRole('button', { name: 'EN', exact: true }).click();
  await expect(header(page)).toContainText('Druckvorbereitung');
  expect((await header(page).boundingBox())!.height).toBeLessThan(56);
  // Another computer may have a wider font. The names at the left give way to the modes, at every width.
  const spaced = (by: string) => header(page).evaluate((bar, by) => bar.querySelectorAll<HTMLElement>('*').forEach((part) => (part.style.letterSpacing = by)), by);
  await spaced('1px');
  for (const width of [1024, 1100, 1101, 1200, 1201, 1280]) {
    await page.setViewportSize({ width, height: 640 });
    expect((await header(page).boundingBox())!.height, `${width} px`).toBeLessThan(56);
    const [left, modes] = [await inView(page).boundingBox(), await header(page).getByRole('navigation').boundingBox()];
    expect(left!.x + left!.width, `${width} px`).toBeLessThanOrEqual(modes!.x);
  }
  await spaced('');
  await page.setViewportSize({ width: 1024, height: 640 });
  await status(page).getByRole('button', { name: 'DE', exact: true }).click();

  await page.setViewportSize({ width: 860, height: 640 });
  expect((await header(page).boundingBox())!.height).toBeLessThan(56);
  expect((await search(page).boundingBox())!.width).toBeLessThan(40);
  await expect(search(page).locator('kbd').first()).toBeHidden();
  await search(page).click();
  await expect(palette(page)).toBeVisible();
});

test('over the plan of a project the header and the status bar keep one row too (F-901)', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  await openProject(page, 'rc-f1');
  await status(page).getByRole('button', { name: 'EN', exact: true }).click();
  await expect(header(page).getByRole('navigation').getByRole('button')).toHaveText(['Plan', 'Arbeitsbereich']);
  await expect(status(page)).toContainText('Diesen Monat:');
  const spaced = (by: string) => header(page).evaluate((bar, by) => bar.querySelectorAll<HTMLElement>('*').forEach((part) => (part.style.letterSpacing = by)), by);
  for (const by of ['', '1px']) {
    await spaced(by);
    for (const width of [1024, 1280]) {
      await page.setViewportSize({ width, height: 640 });
      expect((await header(page).boundingBox())!.height, `${width} px ${by}`).toBeLessThan(56);
      expect((await status(page).boundingBox())!.height, `${width} px ${by}`).toBeLessThan(36);
    }
  }
  // The workspace has the plan's tab beside its modes, with the longest words of them.
  await page.setViewportSize({ width: 1024, height: 640 });
  await header(page).getByRole('button', { name: 'Arbeitsbereich' }).click();
  await expect(header(page).getByRole('navigation').getByRole('button')).toHaveCount(5);
  await spaced('1px');
  expect((await header(page).boundingBox())!.height).toBeLessThan(56);
});

test('the search and the status bar speak German', async ({ page }) => {
  await openProject(page, 'car');
  await status(page).getByRole('button', { name: 'EN', exact: true }).click();
  await expect(status(page)).toContainText('Neuaufbau 2,98 s mit Start');
  await expect(status(page)).toContainText('Keine offenen Verbindungen');
  await header(page).getByRole('button', { name: 'Suchen', exact: true }).click();
  await page.getByRole('combobox', { name: 'Befehlspalette' }).fill('nose');
  await expect(page.getByRole('dialog', { name: 'Befehlspalette' }).getByRole('option').first()).toHaveText(/^Nose cone\s*Teil\s*$/);
});
