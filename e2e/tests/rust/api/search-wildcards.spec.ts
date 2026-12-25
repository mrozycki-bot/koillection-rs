import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

/** A search text, the name it has to find, and a similar one that it found as a wildcard. */
const NAMES: [string, string, string][] = [
  ['100%', 'Wool 100%', 'Wool 1000'],
  ['a_b', 'Part a_b', 'Part axb'],
  ['c\\d', 'Path c\\d', 'Path cd'],
];

// In Legacy PHP, `%`, `_` and `\` are wildcards.
test.describe('@api-search-wildcards Special characters in searches', () => {
  test('%, _ and \\ find only themselves @api-search-wildcards', async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    async function create(path: string, data: unknown): Promise<string> {
      const res = await client.post(path, { visibility: 'public', ...(data as object) });
      expect(res.status(), await res.text()).toBe(201);
      return (await res.json()).id;
    }

    const category = await create('/api/tag_categories', { label: 'Kind', color: '#009688' });
    const names = NAMES.flatMap(([, found, similar]) => [found, similar]);
    const tags: string[] = [];
    for (const label of names) {
      tags.push(await create('/api/tags', { label, category: `/api/tag_categories/${category}` }));
      await create('/api/collections', { title: label });
      await create('/api/albums', { title: label });
      await create('/api/wishlists', { name: label });
    }
    const collection = `/api/collections/${await create('/api/collections', { title: 'Shelf' })}`;
    const items: string[] = [];
    for (const name of names) {
      const item = await create('/api/items', {
        name,
        collection,
        tags: tags.map((tag) => `/api/tags/${tag}`),
        relatedItems: items.map((id) => `/api/items/${id}`),
      });
      items.push(item);
      for (const [type, value] of [
        ['text', name],
        ['list', JSON.stringify([name])],
      ]) {
        await create('/api/data', { item: `/api/items/${item}`, type, label: type, value });
      }
    }
    const main = await create('/api/items', {
      name: 'Main',
      collection,
      relatedItems: items.map((id) => `/api/items/${id}`),
    });

    for (const [text, found] of NAMES) {
      const query = encodeURIComponent(text);

      const lists: [string, 'name' | 'label'][] = [
        [`/api/items?name=${query}`, 'name'],
        [`/api/tags?label=${query}`, 'label'],
        [`/api/items/${items[0]}/tags?label=${query}`, 'label'],
        [`/api/tags/${tags[0]}/items?name=${query}`, 'name'],
        [`/api/tag_categories/${category}/tags?label=${query}`, 'label'],
        [`/api/items/${main}/related_items?name=${query}`, 'name'],
        [`/api/items/autocomplete?q=${query}`, 'name'],
        [`/api/tags/autocomplete?q=${query}`, 'label'],
      ];
      for (const [url, property] of lists) {
        const res = await client.get(url, 'application/json');
        expect(res.status(), `${url}: ${await res.text()}`).toBe(200);
        const entries: Record<string, string>[] = await res.json();
        expect.soft(entries.map((entry) => entry[property]), url).toEqual([found]);
      }

      const usage = await (await client.get(`/api/tags/usage?label=${query}`)).text();
      expect.soft(usage).toContain(JSON.stringify(found));
      expect.soft(JSON.parse(usage).total, 'usage').toBe(1);

      for (const base of ['/api', '/api/shared/alice']) {
        // The texts that are only in lists are found by the name of the same item
        for (const inData of [false, true]) {
          const url = `${base}/search?term=${query}&searchInData=${inData}`;
          const { totals } = await (await client.get(url, 'application/json')).json();
          expect
            .soft(totals, url)
            .toEqual({ collections: 1, items: 1, tags: 1, albums: 1, wishlists: 1 });
        }
        const url = `${base}/search/autocomplete?term=${query}`;
        const { totalResultsCounter } = await (await client.get(url, 'application/json')).json();
        expect.soft(totalResultsCounter, url).toBe(5);
      }

      for (const [filter, listItem] of [
        [{ type: 'name' }, false],
        [{ type: 'datum', datumLabel: 'text', datumType: 'text' }, false],
        [{ type: 'datum', datumLabel: 'list', datumType: 'list' }, true],
      ] as const) {
        // Entries of a list are compared as a whole
        const value = listItem ? found : text;
        for (const operator of ['contains', 'does-not-contain']) {
          const res = await client.post('/api/advanced-searches/execute', {
            blocks: [{ filters: [{ ...filter, operator, value }] }],
          });
          expect(res.status(), await res.text()).toBe(200);
          const results = (await res.json()).items.map((item: { name: string }) => item.name);
          if (operator === 'contains') {
            expect.soft(results, JSON.stringify(filter)).toEqual([found]);
          } else {
            expect.soft(results, JSON.stringify(filter)).not.toContain(found);
            expect.soft(results.length).toBeGreaterThanOrEqual(5);
          }
        }
      }
    }
  });
});
