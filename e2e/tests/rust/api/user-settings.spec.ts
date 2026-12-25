import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has these settings only in its web forms.
test.describe('@api-user-settings Values of user settings', () => {
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  test('invalid and over-long values are refused @api-user-settings', async () => {
    const read = async () => (await client.get('/api/me')).json();
    await read(); // The first request of the day changes lastDateOfActivity
    const before = await read();
    const long = 'x'.repeat(300);
    const invalid: Record<string, unknown[]> = {
      currency: ['EURO', 'XYZ', 'E', long],
      locale: ['zh-Hans', 'english', '!?', long],
      timezone: ['x'.repeat(51), 'UTC\0', long],
      dateFormat: ['d.m.Y', long],
      visibility: ['secret', long],
      theme: ['pink', long],
      searchResultsDisplayMode: ['table', long],
      firstDayOfWeek: [-1, 7],
      username: ['a b', long],
    };
    for (const [property, values] of Object.entries(invalid)) {
      for (const value of values) {
        for (const method of ['put', 'patch'] as const) {
          const res = await client[method]('/api/me', { [property]: value });
          expect(res.status(), `${property} ${value}`).toBe(422);
          expect((await res.json()).violations).toMatchObject([{ propertyPath: property }]);
        }
      }
    }
    const email = await client.patch('/api/me', { email: `${long}@example.com` });
    expect(email.status()).toBe(422);
    expect(await email.text()).toContain('email');

    expect(await read()).toEqual(before);
  });

  test('valid values are saved @api-user-settings', async () => {
    for (const settings of [
      { currency: 'PLN', locale: 'pt-BR', timezone: 'America/Argentina/ComodRivadavia' },
      // As Legacy PHP writes it, and a former currency
      { currency: 'DEM', locale: 'pt_BR', timezone: 'Asia/Calcutta' },
      { locale: 'en-GB', timezone: 'x'.repeat(50) },
    ]) {
      const res = await client.patch('/api/me', settings);
      expect(res.status(), await res.text()).toBe(200);
      expect(await res.json()).toMatchObject(settings);
    }
    expect((await (await client.patch('/api/me', { currency: ' usd ' })).json()).currency).toBe('USD');
    const blank = await client.patch('/api/me', { currency: '', locale: ' ', timezone: '' });
    expect(await blank.json()).toMatchObject({
      currency: 'USD',
      locale: 'en-GB',
      timezone: 'x'.repeat(50),
    });
  });

  test('stored old values do not block other changes @api-user-settings', async () => {
    const old = { currency: 'abc', locale: '!?', timezone: 'UTC' };
    await getPool().query('UPDATE koi_user SET currency = $1, locale = $2, timezone = $3', [
      old.currency,
      old.locale,
      old.timezone,
    ]);
    for (const change of [{ theme: 'dark' }, { theme: 'light', ...old }]) {
      const res = await client.patch('/api/me', change);
      expect(res.status(), await res.text()).toBe(200);
      expect(await res.json()).toMatchObject({ ...old, ...change });
    }
  });
});
