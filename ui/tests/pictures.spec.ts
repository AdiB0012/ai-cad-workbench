import { expect, test, type Page } from '@playwright/test';
import type { MockReply } from '../src/lib/core/mock';
import { open } from './app';

// The assistant looks at pictures of what it built before it says done
// (F-206): the card of the waiting build shows the user the same ones, the
// conversation says which parts the assistant saw, and Settings turns the
// look off.

const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const card = (page: Page) => assistant(page).getByRole('region', { name: 'Plan from the assistant' }).last();
const pictures = (page: Page) => card(page).getByRole('region', { name: 'Pictures of the change' });

const call = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null });
const thicker = (to: string) => ({ pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: to })] });
const PROPOSING: MockReply = {
  pieces: ['Here is my plan.'],
  calls: [
    call('submit_plan', {
      summary: 'A thicker base plate',
      steps: ['Make the base 5 mm thick'],
      assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.1 }],
    }),
  ],
};

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

/** Asks for a thicker base and approves the plan; `replies` build it. */
async function build(page: Page, replies: MockReply[]) {
  await page.evaluate((scripts) => {
    for (const script of scripts) window.__acwMockCore?.scriptReply(script);
  }, [PROPOSING, ...replies]);
  await box(page).fill('Make the base 5 mm thick.');
  await box(page).press('Enter');
  await card(page).getByRole('button', { name: 'Approve and build' }).click();
  await expect(card(page)).toContainText('Waits for your decision');
}

test('the card of a build shows the pictures the assistant looked at (F-205, F-206)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  await build(page, [
    thicker('5 mm'),
    { pieces: ['Built.'], looks: ['motor_mount'] },
    { pieces: ['The base is 5 mm thick now.'] },
  ]);
  // The app says what it showed, below the app's own check of that reply.
  const shown = assistant(page).getByText('The app showed the assistant pictures of what it built: Motor mount.');
  await expect(shown).toHaveCount(1);
  await expect(assistant(page).getByText('The app checked the build: 1 of 1 hold.')).toHaveCount(1);

  const large = pictures(page).getByRole('figure').getByRole('img');
  await expect(large).toHaveAccessibleName('Motor mount: at an angle');
  await expect(pictures(page)).toContainText('The assistant looked at these pictures.');
  const strip = pictures(page).getByRole('group', { name: 'Motor mount' }).getByRole('button');
  await expect(strip).toHaveCount(5);
  await expect(strip.nth(3)).toHaveAttribute('aria-pressed', 'true');
  // Each is a real picture that loads.
  expect(
    await pictures(page).locator('img').evaluateAll((all) => all.map((img) => (img as HTMLImageElement).naturalWidth)),
  ).toEqual([560, 560, 560, 560, 560, 560]);
  await pictures(page).getByRole('button', { name: 'Motor mount: cut at Y = 0 mm' }).click();
  await expect(large).toHaveAccessibleName('Motor mount: cut at Y = 0 mm');
  await expect(strip.nth(3)).toHaveAttribute('aria-pressed', 'false');

  await card(page).getByRole('button', { name: 'Accept' }).click();
  await expect(card(page)).toContainText('Accepted');
  await expect(pictures(page)).toHaveCount(0);
  await expect(shown).toHaveCount(1);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a build it repaired after its look, and one whose pictures fail, say so (F-206)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() => {
    const picture = { view: 'top' as const, cut: null, png: '' };
    window.__acwMockCore?.drawPictures({
      parts: ['wing', 'nose'].map((part) => ({ part, pictures: [picture] })),
      others: ['floor'],
    });
  });
  await build(page, [
    thicker('6 mm'),
    { pieces: ['Built.'], looks: ['motor_mount'] },
    thicker('5 mm'),
    { pieces: ['It was too thick.'] },
  ]);
  await expect(pictures(page)).toContainText('so it has not seen these pictures');
  await expect(card(page)).toContainText('The app checked the build 2 times.');
  await expect(pictures(page).getByRole('group', { name: 'Nose' }).getByRole('button')).toHaveCount(1);
  await expect(pictures(page)).toContainText('Also changed, without pictures: Floor');
  await card(page).getByRole('button', { name: 'Reject' }).click();
  await expect(pictures(page)).toHaveCount(0);

  await page.evaluate(() => window.__acwMockCore?.drawPictures({ code: 'io', detail: 'the disk is gone' }));
  await build(page, [thicker('5 mm'), { pieces: ['Built.'] }]);
  await expect(card(page)).toContainText('The app could not draw pictures of this change.');
  await expect(card(page).getByRole('button', { name: 'Accept' })).toBeEnabled();
  await card(page).getByRole('button', { name: 'Reject' }).click();

  // The parts of which none could be drawn have names too.
  await page.evaluate(() => window.__acwMockCore?.drawPictures({ parts: [], others: ['wing', 'nose'] }));
  await build(page, [thicker('5 mm'), { pieces: ['Built.'] }]);
  await expect(card(page)).toContainText('The app could not draw pictures of this change.');
  await expect(card(page)).toContainText('Also changed, without pictures: Wing, Nose');
});

test('Settings turns the look off, and the card still shows the pictures (F-206)', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('button', { name: 'AI providers' }).click();
  const looks = settings.getByRole('group', { name: 'Pictures of the result' });
  const button = looks.getByRole('button', { name: 'Look at pictures' });
  await expect(button).toHaveAttribute('aria-pressed', 'true');
  await button.click();
  await expect(button).toHaveAttribute('aria-pressed', 'false');
  // It holds, also when the settings file could not keep it.
  await page.evaluate(() => window.__acwMockCore?.failSettings({ code: 'io', detail: 'the disk is full' }));
  await button.click();
  await button.click();
  await expect(settings.getByRole('alert')).toContainText('The settings file did not keep this choice.');
  await page.evaluate(() => window.__acwMockCore?.failSettings(null));
  await page.keyboard.press('Escape');

  await build(page, [thicker('5 mm'), { pieces: ['Built.'], looks: ['motor_mount'] }]);
  await expect(assistant(page)).not.toContainText('The app showed the assistant pictures');
  await expect(pictures(page)).toContainText('The assistant has not looked at these pictures.');
  expect(errors).toEqual([]);
});
