import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, setConfiguration, closePool } from '../../../fixtures/shared/db';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-design Fonts and colours', () => {
  test.beforeEach(async () => {
    await resetDatabase();
    await seedUser({ username: 'alice' });
  });

  async function login(page: Page) {
    const app = createAdapter(page);
    await app.login('alice', 'Password123!');
    await app.expectLoggedIn();
    return app;
  }

  const colour = (page: Page, testId: string, property: 'color' | 'backgroundColor') =>
    page.getByTestId(testId).evaluate((e, name) => getComputedStyle(e)[name], property);

  test('the fonts come from the app itself @ui-design', async ({ page, baseURL }) => {
    const hosts = new Set<string>();
    page.on('request', (r) => hosts.add(new URL(r.url()).host));
    await login(page);
    await page.getByRole('heading', { level: 1 }).first().waitFor();

    const loaded = await page.evaluate(async () => {
      await document.fonts.ready;
      return [...document.fonts].filter((f) => f.status === 'loaded').map((f) => f.family);
    });
    expect(loaded.map((name) => name.replaceAll('"', '')).sort()).toEqual([
      'Cooper Hewitt',
      'Figtree',
    ]);
    expect([...hosts]).toEqual([new URL(baseURL!).host]);
  });

  test('custom CSS can still set the variables of older versions @ui-design', async ({ page }) => {
    await setConfiguration('custom-light-theme-css', ':root { --primary: rgb(1, 2, 3); }');
    await setConfiguration('custom-dark-theme-css', ':root { --primary: rgb(4, 5, 6); }');
    const app = await login(page);

    for (const [theme, expected] of [
      ['light', 'rgb(1, 2, 3)'],
      ['dark', 'rgb(4, 5, 6)'],
    ] as const) {
      await app.updateSettings({ theme });
      // The button has another colour while the mouse is over it
      await page.mouse.move(0, 0);
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      await expect
        .poll(() => colour(page, 'settings-submit', 'backgroundColor'), theme)
        .toBe(expected);
    }
  });
});
