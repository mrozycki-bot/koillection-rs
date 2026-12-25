import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-stay-signed-in Stay signed in', () => {
  test('the box is ticked by default and decides how long the login lasts @ui-stay-signed-in', async ({
    page,
    context,
  }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    const app = createAdapter(page);
    const box = page.getByTestId('login-stay-signed-in');
    for (const [stay, seconds] of [
      [true, 2_628_000],
      [false, 86_400],
    ] as const) {
      await page.goto('/login');
      await expect(page.getByLabel('Stay signed in')).toBeChecked();
      await box.setChecked(stay);
      await page.getByTestId('login-identifier').fill(user.username);
      await page.getByTestId('login-password').fill(user.password);
      await expect(box).toBeChecked({ checked: stay });
      const response = page.waitForResponse((r) => r.url().endsWith('/api/auth/login'));
      await page.getByTestId('login-submit').click();
      expect((await response).request().postDataJSON().staySignedIn).toBe(stay);
      await app.expectLoggedIn();

      const cookie = (await context.cookies()).find((c) => c.name === 'koi_token');
      const remaining = cookie!.expires - Date.now() / 1000;
      expect(Math.abs(remaining - seconds)).toBeLessThan(600);
      await app.logout();
    }
  });
});
