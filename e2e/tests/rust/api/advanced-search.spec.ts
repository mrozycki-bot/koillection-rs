import { test, expect, APIResponse } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

/** Each `[]` is a block. The counts of the mixed blocks were measured with PHP. */
const SEARCHES: [string, number][] = [
  ['[A] OR [B] AND [C]', 6],
  ['[A] AND [B] OR [C]', 10],
  ['[A and B] OR [C] AND [D]', 5],
  ['[A or B] OR [C] AND [D]', 7],
  ['[A] OR [B and C] AND [D]', 5],
  ['[A] OR [B or C] AND [D]', 7],
  ['[A] OR [B] AND [C and D]', 3],
  ['[A] OR [B] AND [C or D]', 9],
  ['[A] AND [B] OR [C] AND [D]', 5],
  ['[A] OR [B] AND [C] AND [D]', 3],
  ['[A] OR [B] AND [C] OR [D]', 11],
  ['[A] OR [B] OR [C] AND [D]', 7],
  // Inside a block "and" comes before "or"
  ['[A or B and C]', 10],
];

/** Turns `[A or B] AND [C]` into the blocks of a search for names with `hasA`, `hasB` and `hasC`. */
function blocksOf(search: string) {
  return [...search.matchAll(/(?:(AND|OR) )?\[(.+?)\]/g)].map(([, condition, filters]) => ({
    condition: condition?.toLowerCase(),
    filters: [...filters.matchAll(/(?:(and|or) )?([A-D])/g)].map(([, condition, letter]) => ({
      condition,
      type: 'name',
      operator: 'contains',
      value: `has${letter}`,
    })),
  }));
}

// PHP has no advanced search in its API.
test.describe('@api-advanced-search Advanced search', () => {
  test('combines blocks from left to right, like PHP @api-advanced-search', async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const res = await client.post('/api/collections', { title: 'Items' });
    expect(res.status(), await res.text()).toBe(201);
    const collection = `/api/collections/${(await res.json()).id}`;

    // One item for every combination of the four properties
    for (let bits = 0; bits < 16; bits++) {
      const properties = ['hasA', 'hasB', 'hasC', 'hasD'].filter((_, i) => bits & (1 << i));
      const name = ['Item', ...properties].join(' ');
      const item = await client.post('/api/items', { name, quantity: 1, collection });
      expect(item.status(), await item.text()).toBe(201);
    }

    for (const [search, count] of SEARCHES) {
      const result = await client.post('/api/advanced-searches/execute', {
        blocks: blocksOf(search),
      });
      expect(result.status(), await result.text()).toBe(200);
      expect.soft((await result.json()).totalItems, search).toBe(count);
    }
  });

  test('saved searches keep how their results are shown @api-advanced-search', async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const answer = async (response: Promise<APIResponse>, status = 200) => {
      const res = await response;
      expect(res.status(), await res.text()).toBe(status);
      return res.json();
    };
    const collection = await answer(client.post('/api/collections', { title: 'Items' }), 201);
    const item = await answer(
      client.post('/api/items', { name: 'Dune', collection: `/api/collections/${collection.id}` }),
      201
    );
    const field = { item: `/api/items/${item.id}`, type: 'number', label: 'Pages', value: '412' };
    await answer(client.post('/api/data', { ...field, visibility: 'private' }), 201);

    const path = '/api/advanced-searches';
    const blocks = [{ filters: [{ type: 'name', operator: 'contains', value: 'Dune' }] }];
    const values = async (id: string) =>
      (await answer(client.post(`${path}/${id}/execute`, {}))).items[0].columnValues ?? null;
    const configurations = async () =>
      (await getPool().query('SELECT COUNT(*)::int AS n FROM koi_display_configuration')).rows[0].n;
    const before = await configurations();

    // Without settings, as clients of older versions send it
    const search = await answer(client.post(path, { name: 'Saved', blocks }), 201);
    expect(search.displayConfiguration).toMatchObject({ displayMode: 'grid', columns: [] });
    expect(await configurations()).toBe(before + 1);
    expect(await values(search.id)).toBeNull();

    const settings = { displayMode: 'list', columns: ['Pages'], showActions: false };
    const shown = [{ label: 'Pages', type: 'number', value: '412' }];
    const saved = await answer(
      client.put(`${path}/${search.id}`, { displayConfiguration: settings })
    );
    expect(saved).toMatchObject({ name: 'Saved', displayConfiguration: settings });
    expect(saved.blocks).toHaveLength(1);
    expect(await values(search.id)).toMatchObject(shown);
    const renamed = await answer(client.put(`${path}/${search.id}`, { name: 'New', blocks }));
    expect(renamed).toMatchObject({ name: 'New', displayConfiguration: settings });
    expect((await answer(client.get(path)))[0].displayConfiguration).toMatchObject(settings);
    const invalid = { displayConfiguration: { displayMode: 'cube' } };
    await answer(client.put(`${path}/${search.id}`, invalid), 422);

    const found = await answer(client.post(`${path}/execute`, { blocks, columns: ['Pages'] }));
    expect(found.items[0].columnValues).toMatchObject(shown);

    expect((await client.delete(`${path}/${search.id}`)).status()).toBe(204);
    expect(await configurations()).toBe(before);
  });
});
