import { expect, test, type Locator, type Page } from '@playwright/test';
import { expectReason, open } from './app';

// The bars of the four modes (spec section 7, "Modes"; docs/architecture.md,
// "Tool bars"): each tool has an icon, and a card that says what it does for
// someone who never used it. These tests ask every button there is, so a new
// tool without an icon or a card fails here, however it got into its bar.

/** The four modes with the number of their tools. Print prep has the three of the part on the plate, too. */
const MODES = { design: 11, assemble: 7, print: 9, analyze: 6 };

const canvas = (page: Page) => page.getByRole('main').locator('canvas');
/** The bar of the mode in use. The view's own bar runs from top to bottom. */
const bar = (page: Page) => page.getByRole('main').locator('[role="toolbar"]:not([aria-orientation="vertical"])');
const tools = (page: Page) => bar(page).getByRole('button');
const tool = (page: Page, name: string) => bar(page).getByRole('button', { name, exact: true });
const card = (page: Page) => page.getByRole('tooltip');
const toMode = (page: Page, mode: string) => page.locator(`[data-action="mode.${mode}"]`).click();
const form = (page: Page, name: string) => page.getByRole('dialog', { name, exact: true });

async function openGearbox(page: Page, language: 'English' | 'Deutsch' = 'English') {
  const opened = await open(page);
  if (language === 'Deutsch') {
    await page.keyboard.press('Control+K');
    await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill(language);
    await page.keyboard.press('Enter');
    await expect(page.locator('html')).toHaveAttribute('lang', 'de');
  }
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('complementary').locator('[data-action="project.open"]').click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  return opened;
}

/** Goes through the bar of each mode with the keyboard, and calls `look` with each tool while its card shows. */
async function everyTool(page: Page, look: (button: Locator, name: string) => Promise<void>) {
  for (const [mode, count] of Object.entries(MODES)) {
    await toMode(page, mode);
    await expect(tools(page)).toHaveCount(count);
    await tools(page).first().focus();
    await page.keyboard.press('Shift+Tab');
    for (let i = 0; i < count; i += 1) {
      await page.keyboard.press('Tab');
      const button = tools(page).nth(i);
      await expect(button).toBeFocused();
      const name = (await button.textContent())!.trim();
      await expect(card(page), name).toHaveCount(1);
      await expect(card(page).locator('strong')).toHaveText(name);
      await look(button, name);
    }
  }
}

for (const language of ['English', 'Deutsch'] as const) {
  test.describe(`in ${language}`, () => {
    test('every tool of the four bars has an icon, and a card with a before, an after and a sentence', async ({ page }) => {
      const { errors, outside } = await openGearbox(page, language);
      const icons = new Set<string>();
      const sentences = new Set<string>();
      await everyTool(page, async (button, name) => {
        expect(name).not.toBe('');
        const icon = await button.locator('svg').evaluate((svg: SVGSVGElement) => {
          const paths = [...svg.querySelectorAll('path')];
          const line = parseFloat(getComputedStyle(svg).strokeWidth) / 2;
          return {
            d: paths.map((path) => path.getAttribute('d')).join(),
            whole: paths.every((path) => {
              const { x, y, width, height } = path.getBBox();
              return x >= line && y >= line && x + width <= 20 - line && y + height <= 20 - line;
            }),
          };
        });
        expect(icon.d, name).toMatch(/^M/);
        expect(icon.whole, `nothing of the icon of ${name} is cut off`).toBe(true);

        const sentence = (await card(page).locator('p').first().textContent())!;
        expect(sentence, name).toMatch(/^\p{Lu}.{15,}\.$/u);
        // A screen reader says what the card says, after the name of the tool.
        await expect(button).toHaveAccessibleDescription((await card(page).locator('p').allTextContents()).join(' '));
        const pictures = card(page).locator('.picture svg');
        await expect(pictures).toHaveCount(2);
        expect(await pictures.first().innerHTML(), name).not.toBe(await pictures.last().innerHTML());
        // A grey tool says what it needs, and one that works does not.
        const grey = (await button.getAttribute('aria-disabled')) === 'true';
        await expect(card(page).locator('.why'), name).toHaveCount(grey ? 1 : 0);
        icons.add(icon.d);
        sentences.add(sentence);
      });
      const all = Object.values(MODES).reduce((sum, count) => sum + count);
      expect(icons.size).toBe(all);
      expect(sentences.size).toBe(all);
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });

    test('in the smallest window every icon and name stays, clear of the view menu, and no card covers a tool', async ({ page }) => {
      const { errors } = await openGearbox(page, language);
      await page.setViewportSize({ width: 1024, height: 640 });
      // The font is the system's, and DejaVu Sans is the widest one it may be.
      await page.evaluate(() => document.body.style.setProperty('font-family', "'DejaVu Sans'"));
      await everyTool(page, async (button, name) => {
        const view = (await canvas(page).boundingBox())!;
        const menu = (await page.locator('[data-action="viewport.views"]').boundingBox())!;
        const all = (await bar(page).boundingBox())!;
        const strip = (await page.getByRole('main').locator('[role="toolbar"][aria-orientation="vertical"]').boundingBox())!;
        expect(all.x).toBeGreaterThanOrEqual(strip.x + strip.width);
        expect(all.height).toBeLessThan(view.height / 2);
        expect(all.x + all.width).toBeLessThanOrEqual(menu.x);
        // Nothing of the name is cut off, and what lies there is the tool itself.
        const shows = await button.evaluate((element) => {
          const box = element.getBoundingClientRect();
          const hit = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
          return element.scrollWidth <= element.clientWidth && element.contains(hit) && element.querySelector('svg')!.getBoundingClientRect().width === 18;
        });
        expect(shows, name).toBe(true);
        const box = (await card(page).boundingBox())!;
        expect(box.y, name).toBeGreaterThan(all.y + all.height);
        expect(box.x, name).toBeGreaterThanOrEqual(0);
        expect(box.x + box.width, name).toBeLessThanOrEqual(1024);
        expect(box.y + box.height, name).toBeLessThanOrEqual(640);
      });
      expect(errors).toEqual([]);
    });
  });
}

test('in the smallest window the form below three rows of tools still says what to pick', async ({ page }) => {
  const { errors } = await openGearbox(page, 'Deutsch');
  await page.setViewportSize({ width: 1024, height: 640 });
  await tool(page, 'Skizze').click();
  const sketch = form(page, 'Form hinzufügen');
  await sketch.getByLabel('Teil').selectOption('motor_mount');
  const says = sketch.getByText('Klicken Sie eine ebene Fläche in der Ansicht an.');
  // Its first line is in sight, and not under the buttons that stay at the form's foot.
  const reads = () =>
    says.evaluate((element) => {
      const { left, top } = element.getBoundingClientRect();
      return element.contains(document.elementFromPoint(left + 4, top + 12));
    });
  await expect.poll(reads).toBe(true);
  expect(errors).toEqual([]);
});

test('the tool whose form is open stays marked while the bar waits', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await tool(page, 'Fillet').click();
  await expect(tool(page, 'Fillet')).toHaveAttribute('aria-pressed', 'true');
  const marked = await tool(page, 'Fillet').evaluate((button) => getComputedStyle(button).backgroundColor);
  // The assistant's reply holds the bar.
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel('Mock model');
    window.__acwMockCore?.scriptReply({ pieces: ['Let me think'], end: 'hang' });
  });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('textbox', { name: 'Message to the assistant' }).fill('Make the base thicker.');
  await page.keyboard.press('Enter');
  await expect(tool(page, 'Fillet')).toBeDisabled();
  await expect(tool(page, 'Fillet')).toHaveCSS('background-color', marked);
  await expect(tool(page, 'Hole')).not.toHaveCSS('background-color', marked);

  // Enter brings back the card that Escape took, and the next Escape is for that card too.
  await tool(page, 'Fillet').focus();
  await page.keyboard.press('Tab');
  await expect(tool(page, 'Hole')).toBeFocused();
  await expect(card(page)).toHaveAttribute('data-tool', 'hole');
  await page.keyboard.press('Escape');
  await expect(card(page)).toHaveCount(0);
  await page.keyboard.press('Enter');
  await expect(card(page)).toHaveAttribute('data-tool', 'hole');
  await page.keyboard.press('Escape');
  await expect(card(page)).toHaveCount(0);
  await expect(form(page, 'Fillet')).toBeVisible();
  expect(errors).toEqual([]);
});

test('resting on a tool shows its card, which goes with the pointer and with the click', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await tool(page, 'Fillet').hover();
  await expect(card(page)).toContainText('Rounds sharp edges, or cuts them off at an angle.');
  // The next tool's card is there at once, in place of the first one's.
  await tool(page, 'Hole').hover();
  await expect(card(page)).toHaveCount(1);
  await expect(card(page)).toHaveAttribute('data-tool', 'hole');
  await expect(tool(page, 'Hole')).toHaveAccessibleDescription(/Makes a hole of the right size/);
  await expect(tool(page, 'Fillet')).not.toHaveAccessibleDescription(/./);
  // The pointer can go on to the card, to read it.
  await card(page).hover();
  await page.waitForTimeout(400);
  await expect(card(page)).toHaveAttribute('data-tool', 'hole');
  await page.mouse.move(0, 0);
  await expect(card(page)).toHaveCount(0);

  // The form takes its place, and the pointer still on the tool does not bring it back.
  await tool(page, 'Hole').hover();
  await expect(card(page)).toBeVisible();
  await tool(page, 'Hole').click();
  await expect(card(page)).toHaveCount(0);
  await expect(form(page, 'Hole')).toBeVisible();
  const box = (await tool(page, 'Hole').boundingBox())!;
  await page.mouse.move(box.x + 5, box.y + 5);
  await page.waitForTimeout(700);
  await expect(card(page)).toHaveCount(0);
  await page.mouse.move(0, 0);
  await tool(page, 'Hole').hover();
  await expect(card(page)).toBeVisible();

  // It leaves with its bar.
  await page.keyboard.press('Control+2');
  await expect(tool(page, 'Place')).toBeVisible();
  await expect(card(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('Escape takes only the card that the keyboard brought, and a grey tool can be reached and does nothing', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await tool(page, 'Hole').click();
  await expect(form(page, 'Hole')).toBeVisible();
  await tool(page, 'Gear').focus();
  await page.keyboard.press('Shift+Tab');
  await expect(tool(page, 'Mirror')).toBeFocused();
  await expect(card(page)).toHaveAttribute('data-tool', 'mirror');
  await page.keyboard.press('Escape');
  await expect(card(page)).toHaveCount(0);
  await expect(form(page, 'Hole')).toBeVisible();
  await expect(tool(page, 'Mirror')).toBeFocused();
  // The next one is for the form.
  await page.keyboard.press('Escape');
  await expect(form(page, 'Hole')).toHaveCount(0);

  // The gearbox places no part, so there is nothing yet for a joint to move.
  await page.keyboard.press('Control+2');
  await tool(page, 'Place').focus();
  await page.keyboard.press('Tab');
  const joint = tool(page, 'Joint');
  await expect(joint).toBeFocused();
  await expect(joint).toBeDisabled();
  await expect(joint).toHaveAccessibleDescription(/Place a part first/);
  const before = await page.evaluate(() => window.__acwMockCore!.calls.length);
  await page.keyboard.press('Enter');
  await expect(card(page).locator('.why')).toHaveText('A joint moves a part that stands in a place. Place a part first.');
  expect(await page.evaluate(() => window.__acwMockCore!.calls.length)).toBe(before);
  expect(errors).toEqual([]);
});

test('a dialog that closes gives the focus back to a tool without its card, so the next Escape is for the form', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await tool(page, 'Fillet').click();
  await expect(form(page, 'Fillet')).toBeVisible();
  await tool(page, 'Loft').focus();
  await page.keyboard.press('Tab');
  await expect(card(page)).toHaveAttribute('data-tool', 'fillet');
  await page.keyboard.press('Control+K');
  await expect(form(page, 'Command palette')).toBeVisible();
  await expect(card(page)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(form(page, 'Command palette')).toHaveCount(0);
  await expect(tool(page, 'Fillet')).toBeFocused();
  await expect(card(page)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(form(page, 'Fillet')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a click on a grey tool says at once what it needs, also before there is a project', async ({ page }) => {
  const { errors } = await open(page);
  await toMode(page, 'assemble');
  await expect(tools(page)).toHaveCount(7);
  await expectReason(tool(page, 'Place'), 'Open a project first.');
  await tool(page, 'Explode').click({ force: true });
  await expect(card(page).locator('.why')).toHaveText('Open a project first.');
  expect(errors).toEqual([]);
});
