import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../fixtures/db';
import { createAdapter } from '../../adapters';

test.afterAll(async () => {
  await closePool();
});

if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-request-security Web app behind a proxy', () => {
    test.beforeEach(async () => {
      await resetDatabase();
    });

    test('changes work when a plain http proxy replaces the Host header @ui-request-security', async ({
      page,
    }) => {
      const user = await seedUser({ username: 'alice' });
      const origin = new URL(process.env.BASE_URL ?? '').origin;
      let changes = 0;
      await page.route('**/api/**', async (route) => {
        const headers: Record<string, string> = {
          ...(await route.request().allHeaders()),
          host: 'backend.internal:8080',
        };
        if (route.request().method() !== 'GET') {
          headers.origin = origin;
          changes += 1;
        }
        await route.fulfill({ response: await route.fetch({ headers }) });
      });

      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
      const id = await app.createCollection({ title: 'Behind a proxy' });
      expect(id).toBeTruthy();
      expect(changes).toBeGreaterThanOrEqual(2);

      // Without the header of the web app, the replaced host looks like another origin
      const status = await page.evaluate(async () => {
        const res = await fetch('/api/tags', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ label: 'Refused' }),
        });
        return res.status;
      });
      expect(status).toBe(403);
      await app.logout();
    });
  });
}
