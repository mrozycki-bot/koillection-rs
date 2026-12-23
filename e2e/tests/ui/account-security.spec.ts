import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, setUserEnabled, closePool, DEFAULT_PASSWORD } from '../../fixtures/db';
import { createAdapter } from '../../adapters';

const NEW_PASSWORD = 'NewPassword456!';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP keeps disabled users and old logins working, so these run against koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-account-security Sessions in the web app', () => {
    test.beforeEach(async () => {
      await resetDatabase();
    });

    test('a password change keeps this session and sends the other one to the login page @ui-account-security', async ({
      page,
      browser,
    }) => {
      const user = await seedUser({ username: 'alice' });
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
      const otherContext = await browser.newContext();
      const otherPage = await otherContext.newPage();
      const otherApp = createAdapter(otherPage);
      await otherApp.login(user.username, user.password);
      await otherApp.expectLoggedIn();

      await page.goto('/profile');
      await page.getByTestId('profile-password-input').fill(NEW_PASSWORD);
      await page.getByTestId('profile-submit').click();
      await expect(page.getByTestId('profile-error')).toContainText('current password');

      await page.getByTestId('profile-current-password-input').fill(DEFAULT_PASSWORD);
      await page.getByTestId('profile-submit').click();
      await expect(page.getByTestId('profile-success')).toBeVisible();
      await expect(page.getByTestId('profile-current-password-input')).toHaveValue('');

      await page.goto('/collections');
      await app.expectLoggedIn();

      // Move inside the running app, without a page load that would check the login again
      await otherPage.locator('a[href="/tags"]').first().click();
      await otherApp.expectOnLoginPage();
      await expect(otherPage).toHaveURL(/\/login/);
      await otherApp.login(user.username, NEW_PASSWORD);
      await otherApp.expectLoggedIn();
      await otherContext.close();
    });

    test('a disabled user is sent to the login page @ui-account-security', async ({ page }) => {
      const user = await seedUser({ username: 'alice' });
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
      await setUserEnabled(user.username, false);
      await page.locator('a[href="/tags"]').first().click();
      await app.expectOnLoginPage();
    });

    test('the token is not kept in localStorage and a stored one is removed @ui-account-security', async ({
      page,
    }) => {
      const user = await seedUser({ username: 'alice' });
      await page.goto('/login');
      await page.evaluate(() => localStorage.setItem('koillection_jwt_token', '"old-token"'));
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();

      const stored = await page.evaluate(() => JSON.stringify(localStorage));
      expect(stored).not.toContain('koillection_jwt_token');
      expect(stored).not.toContain('eyJ');
      await page.reload();
      await app.expectLoggedIn();
    });

    test('a failed logout is reported and keeps the user signed in @ui-account-security', async ({
      page,
    }) => {
      const user = await seedUser({ username: 'alice' });
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();

      await page.route('**/api/auth/logout', (route) => route.abort());
      await page.getByTestId('logout-button').click();
      await expect(page.getByTestId('logout-error')).toBeVisible();
      await app.expectLoggedIn();

      await page.unroute('**/api/auth/logout');
      await app.logout();
      await app.expectOnLoginPage();
    });
  });
}
