import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../fixtures/db';
import { createAdapter } from '../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no limit, so this runs against koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test('the login page explains the limit for failed logins @ui-login-limit', async ({
    page,
    browser,
  }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    // An address of its own, because the failures count for a minute
    await page.setExtraHTTPHeaders({ 'X-Forwarded-For': '198.51.100.20' });
    const app = createAdapter(page);
    const error = page.getByTestId('login-error');
    for (let i = 0; i < 5; i++) {
      await app.login(user.username, 'WrongPassword1!');
      await expect(error).toHaveText('Invalid credentials.');
    }
    await app.login(user.username, user.password);
    await expect(error).toHaveText('Too many failed attempts. Wait a minute and try again.');

    const elsewhere = await browser.newContext();
    const otherApp = createAdapter(await elsewhere.newPage());
    await otherApp.login(user.username, user.password);
    await otherApp.expectLoggedIn();
    await elsewhere.close();
  });
}
