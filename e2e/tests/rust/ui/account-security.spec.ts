import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, setUserEnabled, closePool, DEFAULT_PASSWORD } from '../../../fixtures/shared/db';
import { createAdapter } from '../../../adapters';

const NEW_PASSWORD = 'NewPassword456!';

test.afterAll(async () => {
  await closePool();
});

/**
 * Logs in and waits for the last request of the start page. If the login ended while the page still
 * loads, that request would already send the user to the login page.
 */
async function loginAndLoadStartPage(page: Page, username: string, password: string) {
  const app = createAdapter(page);
  const loaded = page.waitForResponse((r) => new URL(r.url()).pathname === '/api/collections');
  await app.login(username, password);
  await app.expectLoggedIn();
  expect((await loaded).status()).toBe(200);
  return app;
}

// Legacy PHP keeps disabled users and old logins working, so these run against koillection-rs only.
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
    const otherApp = await loginAndLoadStartPage(otherPage, user.username, user.password);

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
    const app = await loginAndLoadStartPage(page, user.username, user.password);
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
    await page.getByTestId('account-menu').click();
    await page.getByTestId('logout-button').click();
    await expect(page.getByTestId('logout-error')).toBeVisible();
    await app.expectLoggedIn();

    await page.unroute('**/api/auth/logout');
    await app.logout();
    await app.expectOnLoginPage();
  });

  test('the admin role is locked only on your own account @ui-account-security', async ({
    page,
  }) => {
    const admin = await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    const other = await seedUser({ username: 'other', roles: ['ROLE_ADMIN'] });
    await loginAndLoadStartPage(page, admin.username, admin.password);
    const role = page.getByTestId('admin-user-is-admin');
    const help = page.getByTestId('admin-user-own-role-help');

    await page.goto(`/admin/users/${admin.id}/edit`);
    await expect(role).toBeChecked();
    await expect(role).toBeDisabled();
    await expect(help).toBeVisible();

    await page.goto(`/admin/users/${other.id}/edit`);
    await expect(role).toBeChecked();
    await expect(role).toBeEnabled();
    await expect(help).toHaveCount(0);

    await page.goto('/admin/users/add');
    await expect(role).toBeEnabled();
    await expect(help).toHaveCount(0);
  });
});
