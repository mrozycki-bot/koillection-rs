import { test, expect } from '@playwright/test';
import { resetDatabase, getPool, closePool, DEFAULT_PASSWORD } from '../../../fixtures/shared/db';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no API for the setup, and creates several admins here.
test.describe('@api-first-connection First-time setup', () => {
  test('simultaneous requests create one admin @api-first-connection', async ({ request }) => {
    for (let round = 0; round < 5; round++) {
      await resetDatabase();
      const responses = await Promise.all(
        ['anna', 'bert', 'carl', 'dora'].map((username) =>
          request.post('/api/auth/first-connection', {
            data: { username, email: `${username}@example.com`, password: DEFAULT_PASSWORD },
          })
        )
      );

      const statuses = responses.map((res) => res.status()).sort();
      expect(statuses, `round ${round}`).toEqual([201, 403, 403, 403]);
      const created = responses.find((res) => res.status() === 201)!;
      const users = await getPool().query('SELECT username FROM koi_user');
      expect(users.rows).toEqual([{ username: (await created.json()).user.username }]);
    }
  });
});
