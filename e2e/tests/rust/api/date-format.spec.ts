import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no API to change the settings of a user.
test.describe('@api-date-format The date format of a user', () => {
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  const stored = async () =>
    (await getPool().query('SELECT date_format FROM koi_user')).rows[0].date_format;

  test('only the formats of Legacy PHP are accepted @api-date-format', async () => {
    for (const dateFormat of ['d/m/Y', 'm/d/Y', 'Y/m/d', 'd-m-Y', 'm-d-Y', 'Y-m-d']) {
      const res = await client.patch('/api/me', { dateFormat });
      expect(res.status(), await res.text()).toBe(200);
      expect(await stored()).toBe(dateFormat);
    }
    for (const dateFormat of ['d.m.Y', 'j M Y', 'y-m-d', 'YYYY-MM-DD']) {
      const res = await client.patch('/api/me', { dateFormat });
      expect(res.status(), dateFormat).toBe(422);
      expect(await res.text()).toContain('dateFormat');
      expect(await stored()).toBe('Y-m-d');
    }
  });

  test('a stored old format does not block other changes @api-date-format', async () => {
    await getPool().query(`UPDATE koi_user SET date_format = 'Y.m.d'`);
    for (const change of [{ currency: 'USD' }, { currency: 'PLN', dateFormat: 'Y.m.d' }]) {
      const res = await client.patch('/api/me', change);
      expect(res.status(), await res.text()).toBe(200);
      expect(await res.json()).toMatchObject({ ...change, dateFormat: 'Y.m.d' });
    }
    expect((await client.patch('/api/me', { dateFormat: 'd.m.Y' })).status()).toBe(422);
  });
});
