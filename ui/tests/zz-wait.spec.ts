import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The assistant panel (F-200, F-309): the conversation the core keeps, the
// reply as it streams, images and the selection on a message. The mocked
// core's model repeats the message unless a test scripts its reply.

const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const conversation = (page: Page) => assistant(page).getByRole('list', { name: 'Conversation' });
const messages = (page: Page) => conversation(page).locator(':scope > li.message');

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

function longReply(): void {
  window.__acwMockCore?.scriptReply({
    pieces: Array.from({ length: 2000 }, (_, n) =>
      `Piece ${String(n).padStart(4, '0')} of the long reply. `.padEnd(79, '.') + (n % 8 === 7 ? '\n' : '.'),
    ),
    pieceMs: 4,
    end: 'hang',
  });
}
test('zz the picture of the project waits until a reply has ended (F-309, NF-05)', async ({ page }) => {
  const t0 = Date.now(); const at = (what: string) => console.log(`ZZ ${what} ${Date.now() - t0}`);
  const { errors } = await open(page);
  // Notes at each picture whether a reply streams.
  await page.evaluate(() => {
    const scene = window.__acwScene!;
    const draw = scene.picture.bind(scene);
    scene.picture = (bodies) => {
      const streams = document.querySelector('li.message[data-state="streaming"]') !== null;
      document.body.dataset.pictures = `${document.body.dataset.pictures ?? ''}${streams ? 'while it streams ' : 'after it '}`;
      return draw(bodies);
    };
  });
  // The model comes only once the reply streams, however slow the computer is.
  const built = await page.evaluateHandle(() => window.__acwMockCore!.buildOneByOne());
  await openGearbox(page);
  await page.evaluate(longReply);
  await box(page).fill('Explain the whole gearbox.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toContainText('Piece 0050');
  await built.evaluate((next) => {
    while (next());
  });
  const canvas = page.locator('canvas[data-bodies]');
  await expect(canvas).not.toHaveAttribute('data-bodies', '0');

  at('model');
  // Without the reply it would be drawn after a second.
  await page.waitForTimeout(1500);
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  await expect(page.locator('body')).not.toHaveAttribute('data-pictures');

  at('waited');
  await assistant(page).getByRole('button', { name: 'Stop' }).click();
  at('stop clicked');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'stopped');
  await expect(page.locator('body')).toHaveAttribute('data-pictures', 'after it ', { timeout: 20_000 });
  at('drawn');
  await expect
    .poll(() => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'project_picture').length), { timeout: 20_000 })
    .toBe(1);
  at('kept');
  expect(errors).toEqual([]);
});

