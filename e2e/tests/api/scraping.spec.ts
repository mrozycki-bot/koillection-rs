import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';

test.afterAll(async () => {
  await closePool();
});

// In Legacy PHP the source address can only be written with the web forms.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@api-scraping Source address of scraped entries', () => {
    const source = 'https://example.com/Dune?edition=1#cover';
    let client: ApiClient;
    /** Requests that create one entry of each kind, and a normal edit of it. */
    let entries: { path: string; data: object; edit: object }[];

    test.beforeEach(async ({ request }) => {
      await resetDatabase();
      const alice = await seedUser({ username: 'alice', visibility: 'public' });
      client = new ApiClient(request);
      await client.authenticate(alice.username, alice.password);
      const collection = await create('/api/collections', { title: 'Books' });
      const wishlist = await create('/api/wishlists', { name: 'Birthday' });
      entries = [
        { path: '/api/items', data: { name: 'Dune', collection }, edit: { quantity: 2 } },
        { path: '/api/collections', data: { title: 'Dune' }, edit: { title: 'Sand' } },
        { path: '/api/wishes', data: { name: 'Dune', wishlist }, edit: { comment: 'Soon' } },
      ];
    });

    async function create(path: string, data: object): Promise<string> {
      const res = await client.post(path, data);
      expect(res.status(), await res.text()).toBe(201);
      return `${path}/${(await res.json()).id}`;
    }

    test('it is saved as typed and survives a normal edit @api-scraping', async () => {
      for (const { path, data, edit } of entries) {
        const created = await create(path, { ...data, scrapedFromUrl: source });
        for (const method of ['put', 'patch'] as const) {
          const edited = await client[method](created, edit);
          expect(edited.status()).toBe(200);
          expect(await edited.json()).toMatchObject({ ...edit, scrapedFromUrl: source });
        }

        const later = await create(path, data);
        const updated = await client.patch(later, { scrapedFromUrl: source });
        expect((await updated.json()).scrapedFromUrl).toBe(source);
      }
    });

    test('only http and https addresses are accepted @api-scraping', async () => {
      for (const { path, data } of entries) {
        const saved = await create(path, { ...data, scrapedFromUrl: source });
        for (const scrapedFromUrl of [
          'javascript:alert(1)',
          'JavaScript://example.com/%0Aalert(1)',
          'data:text/html,<script>alert(1)</script>',
          'ftp://example.com',
          'example.com',
        ]) {
          for (const res of [
            await client.post(path, { ...data, scrapedFromUrl }),
            await client.patch(saved, { scrapedFromUrl }),
          ]) {
            expect(res.status(), `${path} ${scrapedFromUrl}`).toBe(422);
            expect(await res.text()).toContain('scrapedFromUrl');
          }
        }
        expect((await (await client.get(saved)).json()).scrapedFromUrl).toBe(source);
      }
    });

    test('an unusual address of the PHP version is kept @api-scraping', async () => {
      const [{ path, data }] = entries;
      const item = await create(path, data);
      const old = 'javascript:alert(1)';
      await getPool().query('UPDATE koi_item SET scraped_from_url = $1 WHERE id = $2', [
        old,
        item.split('/').pop(),
      ]);
      const res = await client.put(item, { name: 'Sand', scrapedFromUrl: old });
      expect(res.status()).toBe(200);
      expect(await res.json()).toMatchObject({ name: 'Sand', scrapedFromUrl: old });
    });

    test('shared pages do not show it @api-scraping', async () => {
      const [item, collection] = [entries[0], entries[1]];
      const parent = await create(collection.path, { ...collection.data, scrapedFromUrl: source });
      await create(collection.path, { title: 'Child', parent, scrapedFromUrl: source });
      await create(item.path, { name: 'Dune', collection: parent, scrapedFromUrl: source });
      const wishlist = await create('/api/wishlists', { name: 'Shared' });
      await create('/api/wishes', { name: 'Dune', wishlist, scrapedFromUrl: source });

      for (const path of [
        '/api/shared/alice',
        `/api/shared/alice/collections/${parent.split('/').pop()}`,
        `/api/shared/alice/wishlists/${wishlist.split('/').pop()}`,
      ]) {
        const res = await client.get(path, 'application/json');
        expect(res.status(), path).toBe(200);
        expect(await res.text()).not.toContain('example.com');
      }
    });
  });
}
