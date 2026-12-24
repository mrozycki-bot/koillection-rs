import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-long-lists Lists with more entries than one page', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function read(path: string, accept?: string) {
    const res = await client.get(path, accept);
    expect(res.status(), await res.text()).toBe(200);
    return res.json();
  }

  test('paging links keep the filters and all other parameters @api-long-lists', async () => {
    await insertMany('koi_tag', alice.id, 65, (i) => ({ label: numbered('Sci fi', i) }));

    // PHP sorts the parameters by name
    const link = (page: number) => `/api/tags?extra=a%26b&label=sci%20fi&page=${page}`;
    const first = await read('/api/tags?label=sci+fi&extra=a%26b');
    expect(first.totalItems).toBe(65);
    expect(first.member).toHaveLength(30);
    expect(first.view).toEqual({
      '@id': link(1),
      '@type': 'PartialCollectionView',
      first: link(1),
      last: link(3),
      next: link(2),
    });

    const second = await read(first.view.next);
    expect(second.view).toEqual({
      '@id': link(2),
      '@type': 'PartialCollectionView',
      first: link(1),
      last: link(3),
      previous: link(1),
      next: link(3),
    });
    const third = await read(second.view.next);
    expect(third.view.next).toBeUndefined();
    const ids = [first, second, third].flatMap((p) => p.member.map((t: { id: string }) => t.id));
    expect(new Set(ids).size).toBe(65);
  });

  test('a list of one page has no paging links @api-long-lists', async () => {
    await insertMany('koi_tag', alice.id, 2, (i) => ({ label: numbered('Tag', i) }));

    expect((await read('/api/tags')).view).toBeUndefined();
    expect((await read('/api/tags?page=1')).view).toBeUndefined();
    expect((await read('/api/tags?label=tag&page=1')).view).toEqual({
      '@id': '/api/tags?label=tag',
      '@type': 'PartialCollectionView',
    });
  });

  test('lists of entries inside others have the same links @api-long-lists', async () => {
    const [collection] = await insertMany('koi_collection', alice.id, 1, () => ({ title: 'Books' }));
    await insertMany('koi_item', alice.id, 31, (i) => ({
      name: numbered('Book', i),
      collection_id: collection,
    }));

    const body = await read(`/api/collections/${collection}/items?name=book`);
    expect(body.totalItems).toBe(31);
    expect(body.view.next).toBe(`/api/collections/${collection}/items?name=book&page=2`);
  });
});
