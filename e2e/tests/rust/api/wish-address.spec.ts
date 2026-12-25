import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP saves any address.
test.describe('@api-wish-address Address of a wish', () => {
  let client: ApiClient;
  let wishlist: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    wishlist = await create('/api/wishlists', { name: 'Birthday' });
  });

  async function create(path: string, data: object): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  test('addresses with an unsafe scheme are refused @api-wish-address', async () => {
    const url = 'https://example.com';
    const wish = await create('/api/wishes', { name: 'Dune', wishlist, url });
    for (const unsafe of [
      'javascript:alert(1)',
      'JavaScript:alert(1)',
      '  javascript:alert(1)',
      '\u0001javascript:alert(1)',
      'java\nscript:alert(1)',
      'javascript:1/alert(1)',
      'data:text/html,<script>alert(1)</script>',
      ' DATA:text/html,a',
    ]) {
      for (const res of [
        await client.post('/api/wishes', { name: 'Dune', wishlist, url: unsafe }),
        await client.put(wish, { name: 'Dune', wishlist, url: unsafe }),
        await client.patch(wish, { url: unsafe }),
      ]) {
        expect(res.status(), JSON.stringify(unsafe)).toBe(422);
        expect((await res.json()).violations).toMatchObject([{ propertyPath: 'url' }]);
      }
    }
    expect((await (await client.get(wish)).json()).url).toBe(url);
    expect((await getPool().query('SELECT id FROM koi_wish')).rowCount).toBe(1);
  });

  test('other addresses are saved as typed @api-wish-address', async () => {
    const wish = await create('/api/wishes', { name: 'Dune', wishlist });
    for (const url of [
      'http://example.com',
      'HTTPS://example.com/a?b=c:d#e',
      'www.example.com',
      'example.com:8080/x',
      'localhost:3000',
      '',
      null,
    ]) {
      const saved = url || null;
      const created = await create('/api/wishes', { name: 'Dune', wishlist, url });
      expect((await (await client.get(created)).json()).url ?? null).toBe(saved);
      const updated = await client.patch(wish, { url });
      expect(updated.status()).toBe(200);
      expect((await updated.json()).url ?? null).toBe(saved);
    }
  });

  test('a wish with a stored unsafe address can be edited @api-wish-address', async () => {
    const wish = await create('/api/wishes', { name: 'Dune', wishlist });
    const old = 'javascript:alert(1)';
    await getPool().query('UPDATE koi_wish SET url = $1', [old]);
    for (const data of [{ name: 'Sand' }, { name: 'Dune', url: old }]) {
      for (const method of ['put', 'patch'] as const) {
        const res = await client[method](wish, data);
        expect(res.status()).toBe(200);
        expect(await res.json()).toMatchObject({ ...data, url: old });
      }
    }
    expect((await client.patch(wish, { url: `${old};` })).status()).toBe(422);
  });
});
