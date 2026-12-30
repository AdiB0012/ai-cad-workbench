import { expect, test, type Page } from '@playwright/test';
import { frames, open } from './app';

// The window with a project as large as the app must handle (NF-07): 200
// parts with 5,000 features, 1,000 bought parts among them, 400 parameters
// and a finding on every part. The mocked project `whole-car` is that.
// How long a change of a car takes in the core and the geometry worker is
// measured by crates/acw-app/tests/assembly_time.rs.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main', { includeHidden: true }).locator('canvas');

async function openCar(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/whole-car'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1200');
  return opened;
}

/** What a test does in the page; it resolves to when the window had what it needs to answer. */
type Act = (time: number) => number | Promise<number>;

declare global {
  interface Window {
    __acwActs?: Record<string, Act>;
  }
}

/**
 * How long the page is busy with `act` until the frame after it, in ms: the
 * quickest of three times, since the computer may do something else meanwhile.
 */
function busy(page: Page, act: string): Promise<number> {
  return page.evaluate(async (act) => {
    const times: number[] = [];
    for (let i = 0; i < 3; i += 1) {
      await new Promise((done) => setTimeout(done, 300));
      const from = await window.__acwActs![act]!(i);
      await new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
      times.push(performance.now() - from);
    }
    return Math.min(...times);
  }, act);
}

test('the window answers within 100 ms (NF-05, NF-07)', async ({ page }) => {
  const { errors } = await openCar(page);
  await page.evaluate(async () => {
    /** Does `it`, and says when it began. */
    const act = (it: (time: number) => unknown): Act => (time) => {
      const from = performance.now();
      it(time);
      return from;
    };
    const press = (selector: string, at = 0) => document.querySelectorAll<HTMLElement>(selector)[at]!.click();
    const key = (key: string) => window.dispatchEvent(new KeyboardEvent('keydown', { key, ctrlKey: true, bubbles: true }));
    const box = document.querySelector('main canvas')!.getBoundingClientRect();
    // The mocked core takes a second for a car, the real one some 20 ms: the clock starts once its patch is there.
    let patched = (_at: number) => {};
    await window.__acwMockCore!.listen('state:patch', () => patched(performance.now()));
    window.__acwActs = {
      tab: act((i) => press('[role="tab"]', (i + 1) % 2)),
      fold: act(() => press('[aria-controls="tree-parameters"]')),
      // What a click in the view looks for before the core is asked.
      pick: act((i) => window.__acwScene!.pickEdgeOrFace(box.width * (0.4 + 0.1 * i), box.height / 2)),
      patch: (i) => {
        const at = new Promise<number>((done) => (patched = done));
        press('#tree-parts [data-action^="selection.part."]', 40 * i);
        return at;
      },
      palette: act(() => key('k')),
    };
  });
  for (const act of ['tab', 'fold', 'pick', 'patch', 'palette']) {
    const took = await busy(page, act);
    console.log(`NF-05 with a whole car: ${act} ${took.toFixed(1)} ms`);
    expect(took, act).toBeLessThan(100);
  }
  expect(errors).toEqual([]);
});

test('a click on a part works out nothing again that it does not change (NF-05, NF-07)', async ({ page }) => {
  const { errors } = await openCar(page);
  const signs = page.locator('.label.sign');
  await expect(signs).toHaveCount(200);
  const done = await page.evaluateHandle(async () => {
    const done = { hidden: 0, numbers: 0 };
    // The mocked core writes numbers too, all of them before its patch.
    await window.__acwMockCore!.listen('state:patch', () => (done.numbers = 0));
    const scene = window.__acwScene!;
    const setHidden = scene.setHidden.bind(scene);
    scene.setHidden = (...keys) => {
      done.hidden += 1;
      setHidden(...keys);
    };
    // The text of each sign has a number in it.
    const format = Object.getOwnPropertyDescriptor(Intl.NumberFormat.prototype, 'format')!;
    Object.defineProperty(Intl.NumberFormat.prototype, 'format', {
      ...format,
      get() {
        done.numbers += 1;
        return format.get!.call(this);
      },
    });
    return done;
  });
  const part = page.locator('[data-action="selection.part.part_41"]');
  await part.click();
  await expect(part).toHaveAttribute('aria-pressed', 'true');
  await frames(page);
  const { hidden, numbers } = await done.jsonValue();
  expect(hidden).toBe(0);
  expect(numbers).toBeLessThan(100);
  // A part that is hidden takes its sign with it.
  await page.locator('[data-action="part.eye.part_41"]').click();
  await expect(signs).toHaveCount(199);
  expect((await done.jsonValue()).hidden).toBe(1);
  expect(errors).toEqual([]);
});

test('a long list below the model is drawn bit by bit, down to its last row (NF-05, NF-07)', async ({ page }) => {
  const { errors } = await openCar(page);
  const tab = (name: string) => page.getByRole('tab', { name, exact: true });
  /** How many rows there are at the first frame after a click on the tab. */
  const atOnce = (name: string, rows: string) =>
    tab(name).evaluate(async (button: HTMLElement, rows) => {
      button.click();
      await new Promise((done) => requestAnimationFrame(done));
      return document.querySelectorAll(rows).length;
    }, rows);
  const printed = '[role="tabpanel"] tr[data-part]';
  const checked = '[role="tabpanel"] section[data-part]';
  expect(await atOnce('Shopping list', printed)).toBe(10);
  await expect(page.locator(printed)).toHaveCount(200);
  expect(await atOnce('Checks', checked)).toBe(10);
  await expect(page.locator(checked)).toHaveCount(200);
  // Who asks for the finding of the last part need not wait for its row (F-906).
  await page.locator('[data-action="selection.part.part_200"]').click();
  await tab('Shopping list').click();
  await page.locator('[data-action="next.finding.part_200.overhang"]').click();
  await expect(page.locator('section[data-part="part_200"] li[data-check="overhang"]')).toBeFocused();
  expect(errors).toEqual([]);
});

test('what a frame draws of a whole car is little more than its bodies (NF-01)', async ({ page }) => {
  const { errors } = await openCar(page);
  const calls = () => page.evaluate(() => window.__acwScene!.calls);
  // Seen whole, a screw is a few pixels large: its edges are left out.
  await expect.poll(calls).toBeGreaterThan(1200);
  expect(await calls()).toBeLessThan(1700);
  // Close by, screws show their edges, and what is out of the picture is not drawn.
  await canvas(page).hover();
  for (let i = 0; i < 20; i += 1) await page.mouse.wheel(0, -400);
  await expect.poll(calls).toBeLessThan(200);
  expect(errors).toEqual([]);
});

test('the palette draws the first rows, and more on the way down (NF-05, NF-20)', async ({ page }) => {
  const { errors } = await openCar(page);
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  const rows = palette.getByRole('option');
  await expect(rows).toHaveCount(200);
  const all = Number(await rows.first().getAttribute('aria-setsize'));
  expect(all).toBeGreaterThan(2000);
  // Down by the keys, past the last row drawn.
  for (let i = 0; i < 26; i += 1) await page.keyboard.press('PageDown');
  await expect(palette.locator('[aria-selected="true"]')).toHaveAttribute('aria-posinset', '209');
  await expect(palette.locator('[aria-selected="true"]')).toBeInViewport();
  // And by the wheel.
  const drawn = await rows.count();
  await palette.getByRole('listbox').evaluate((list) => (list.scrollTop = list.scrollHeight));
  await expect.poll(() => rows.count()).toBeGreaterThan(drawn);
  // A search starts from the top again.
  await page.keyboard.type('part 1');
  await expect.poll(() => rows.count()).toBeLessThanOrEqual(200);
  await expect(rows.first()).toHaveAttribute('aria-selected', 'true');
  expect(errors).toEqual([]);
});
