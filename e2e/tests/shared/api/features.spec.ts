import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserFeatures,
  closePool,
  UserFeature,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

const ALL_FEATURES: UserFeature[] = [
  'wishlists',
  'tags',
  'signs',
  'albums',
  'loans',
  'templates',
  'history',
  'statistics',
  'scraping',
  'import',
];

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-features Switched-off features', () => {
  let alice: ApiClient;
  /** Paths of the entries created for alice, such as `/api/tags/…`. */
  let made: Record<'collection' | 'item' | 'tag' | 'wishlist' | 'wish' | 'album' | 'loan', string>;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice', visibility: 'public' });
    alice = new ApiClient(request);
    await alice.authenticate(user.username, user.password);

    const create = async (path: string, data: unknown): Promise<string> => {
      const res = await alice.post(path, data);
      expect(res.status(), await res.text()).toBe(201);
      return `${path}/${(await res.json()).id}`;
    };
    const visibility = 'public';
    const collection = await create('/api/collections', { title: 'Zebra Shelf', visibility });
    const tag = await create('/api/tags', { label: 'Zebra Tag', visibility });
    const item = await create('/api/items', {
      name: 'Zebra Book',
      collection,
      tags: [tag],
      visibility,
    });
    await create('/api/data', { item, type: 'sign', label: 'Zebra Author', visibility });
    const wishlist = await create('/api/wishlists', { name: 'Zebra Wishlist', visibility });
    made = {
      collection,
      item,
      tag,
      wishlist,
      wish: await create('/api/wishes', { name: 'Zebra Wish', wishlist, visibility }),
      album: await create('/api/albums', { title: 'Zebra Album', visibility }),
      loan: await create('/api/loans', { item, lentTo: 'Bob', lentAt: '2026-01-15T10:00:00+00:00' }),
    };
  });

  test('the REST endpoints stay open @api-features', async () => {
    await setUserFeatures('alice', ALL_FEATURES, false);

    for (const path of [
      '/api/tags',
      made.tag,
      `${made.tag}/items`,
      `${made.item}/tags`,
      '/api/tag_categories',
      '/api/wishlists',
      made.wishlist,
      `${made.wishlist}/wishes`,
      '/api/wishes',
      made.wish,
      '/api/albums',
      made.album,
      `${made.album}/photos`,
      '/api/photos',
      '/api/data',
      '/api/loans',
      made.loan,
      '/api/templates',
      '/api/choice_lists',
      '/api/logs',
    ]) {
      expect((await alice.get(path)).status(), path).toBe(200);
    }
    expect((await alice.patch(made.tag, { label: 'Renamed' })).status()).toBe(200);
    expect((await alice.post('/api/wishlists', { name: 'New' })).status()).toBe(201);
    expect((await alice.delete(made.album)).status()).toBe(204);
  });
});
