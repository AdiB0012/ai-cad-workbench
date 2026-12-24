import { expect, test } from '@playwright/test';
import { open } from './app';

// The UI language: English and German from day one (NF-19, ACW-73). The
// window starts in the system language and switches from the status bar or
// the palette.

test.describe('on a German system', () => {
  test.use({ locale: 'de-DE' });

  test('starts in German and switches to English from the status bar', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByRole('navigation', { name: 'Modus' })).toBeVisible();
    await expect(page.locator('html')).toHaveAttribute('lang', 'de');
    await expect(page.getByRole('banner')).toContainText('Kein Projekt geöffnet');
    await expect(page.getByRole('navigation', { name: 'Modus' }).getByRole('button')).toHaveText([
      'Konstruktion',
      'Baugruppe',
      'Druckvorbereitung',
      'Analyse',
    ]);

    const language = page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'DE' });
    // Screen readers get the title as the button's description.
    await expect(language).toHaveAccessibleDescription('Sprache auf Englisch umstellen');
    await language.click();

    await expect(page.locator('html')).toHaveAttribute('lang', 'en');
    await expect(page.getByRole('banner')).toContainText('No project open');
    await expect(
      page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }),
    ).toHaveAccessibleDescription('Switch the language to German');
  });
});

test('starts in English elsewhere, and the palette finds each language by its own name', async ({ page }) => {
  const { errors } = await open(page);
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');

  await page.keyboard.press('Control+K');
  await page.keyboard.type('deutsch');
  await page.keyboard.press('Enter');
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');
  await expect(page.getByRole('complementary', { name: 'Projekt', exact: true })).toContainText('Kein Projekt geöffnet.');

  await page.keyboard.press('Control+K');
  await page.keyboard.type('english');
  await page.keyboard.press('Enter');
  await expect(page.locator('html')).toHaveAttribute('lang', 'en');
  expect(errors).toEqual([]);
});

test('the general settings choose the language', async ({ page }) => {
  const { errors } = await open(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Settings' });
  await dialog.getByRole('button', { name: 'General' }).click();
  const language = dialog.getByRole('group', { name: 'Language' });
  await expect(language.getByRole('button')).toHaveText(['English', 'Deutsch']);
  await expect(language.getByRole('button', { name: 'English' })).toHaveAttribute('aria-pressed', 'true');

  await language.getByRole('button', { name: 'Deutsch' }).click();
  // The dialog stays open and speaks German at once.
  const einstellungen = page.getByRole('dialog', { name: 'Einstellungen' });
  await expect(einstellungen.getByRole('heading', { level: 3 })).toHaveText('Allgemein');
  const sprache = einstellungen.getByRole('group', { name: 'Sprache' });
  await expect(sprache.getByRole('button', { name: 'Deutsch' })).toHaveAttribute('aria-pressed', 'true');
  await expect(einstellungen.getByRole('group', { name: 'Design' }).getByRole('button')).toHaveText(['Hell', 'Dunkel']);
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');
  expect(errors).toEqual([]);
});
