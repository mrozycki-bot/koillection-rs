import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP renders its pages on the server, so it has no such web app.
test.describe('@api-direct-links Status codes of pages and missing files', () => {
  test.beforeEach(async () => {
    await resetDatabase();
    await seedUser({ username: 'alice', visibility: 'public' });
  });

  test('pages of the web app answer 200 @api-direct-links', async ({ request }) => {
    const start = await request.get('/');
    expect(start.status()).toBe(200);
    const app = await start.text();
    for (const path of ['/collections', '/user/alice', '/tools/github-pages', '/search?term=a.b']) {
      const res = await request.get(path);
      expect(res.status(), path).toBe(200);
      expect(res.headers()['content-type'], path).toContain('text/html');
      expect(await res.text(), path).toBe(app);
    }
  });

  test('missing files answer 404 @api-direct-links', async ({ request }) => {
    for (const path of ['/missing.js', '/assets/missing.js', '/favicon.ico', '/uploads/missing.png', '/uploads/missing']) {
      expect((await request.get(path)).status(), path).toBe(404);
    }
  });

  test('unknown API addresses keep their answers @api-direct-links', async ({ request }) => {
    const path = '/api/no-such-thing';
    expect((await request.get(path)).status()).toBe(401);

    const client = new ApiClient(request);
    await client.authenticate('alice', 'Password123!');
    const res = await client.get(path);
    expect(res.status()).toBe(404);
    expect(res.headers()['content-type']).toContain('json');
  });
});
