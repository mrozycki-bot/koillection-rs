import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { insertMany } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// The API of Legacy PHP has no filters for the history.
test.describe('@api-history Filters of the history', () => {
  test('text and several types and classes are combined @api-history', async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const logs = [
      ['create', 'Collection', 'Éclair'],
      ['create', 'Item', 'Wool 100%'],
      ['delete', 'Item', 'Wool 1000'],
      ['delete', 'TagCategory', 'Wool'],
    ];
    await insertMany('koi_log', alice.id, logs.length, (i) => ({
      object_id: '01950000-0000-7000-8000-000000000001',
      type: logs[i][0],
      object_class: `App\\Entity\\${logs[i][1]}`,
      object_label: logs[i][2],
      logged_at: `2026-01-15T12:00:0${i}`,
    }));

    const [collection, percent, thousand, category] = logs.map(([, , label]) => label);
    const searches: [string, string[]][] = [
      ['', [category, thousand, percent, collection]],
      // A single value, as before
      ['type=create', [percent, collection]],
      ['type=delete&objectClass=item', [thousand]],
      ['objectClass=App%5CEntity%5CTagCategory', [category]],
      ['type=&objectClass=', [category, thousand, percent, collection]],
      ['type=nonsense', []],
      ['type[]=create&type[]=delete', [category, thousand, percent, collection]],
      ['objectClass[]=collection&objectClass[]=tag_category', [category, collection]],
      ['type[]=delete&objectClass[]=collection&objectClass[]=item', [thousand]],
      ['objectLabel=wOOl', [category, thousand, percent]],
      ['objectLabel=%C3%A9CLAIR', [collection]],
      ['objectLabel=100%25', [percent]],
      ['objectLabel=wool&type=delete&objectClass[]=item&objectClass[]=collection', [thousand]],
    ];
    for (const [query, expected] of searches) {
      const res = await client.get(`/api/logs?${query}`);
      expect(res.status(), await res.text()).toBe(200);
      const { member, totalItems } = await res.json();
      const labels = member.map((log: { objectLabel: string }) => log.objectLabel);
      expect.soft(labels, query).toEqual(expected);
      expect.soft(totalItems, query).toBe(expected.length);
    }

    // The links to other pages keep the lists
    const res = await client.get('/api/logs?type[]=create&type[]=delete&itemsPerPage=1');
    const next = await client.get((await res.json()).view.next);
    const { member, totalItems } = await next.json();
    expect(member[0].objectLabel).toBe(thousand);
    expect(totalItems).toBe(4);
  });
});
