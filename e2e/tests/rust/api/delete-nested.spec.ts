import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import {
  countRows,
  created,
  expectRowCounts,
  seedAlbumTree,
  seedCollectionTree,
  seedWishlistTree,
} from '../../../fixtures/shared/nested';

test.afterAll(async () => {
  await closePool();
});

// The legacy PHP API has no endpoints that count what a deletion removes.
test.describe('@api-delete-impact Counting what a deletion removes', () => {
  let client: ApiClient;
  let stranger: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    const bob = await seedUser({ username: 'bob' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    stranger = new ApiClient(request);
    await stranger.authenticate(bob.username, bob.password);
  });

  async function expectOwnerOnly(url: string): Promise<void> {
    expect((await stranger.get(url)).status()).toBe(404);
    stranger.setToken(null);
    expect((await stranger.get(url)).status()).toBe(401);
  }

  test('collections: counts equal the rows the deletion removes @api-delete-impact', async () => {
    await created(client.post('/api/collections', { title: 'Kept' }));
    const { rootId, childId } = await seedCollectionTree(client);
    const url = `/api/collections/${rootId}/delete-impact`;

    const childImpact = await client.get(`/api/collections/${childId}/delete-impact`);
    expect(await childImpact.json()).toEqual({ subcollections: 1, items: 2 });
    const impact = await client.get(url);
    expect(impact.status()).toBe(200);
    expect(await impact.json()).toEqual({ subcollections: 2, items: 2 });
    await expectOwnerOnly(url);

    const collectionsBefore = await countRows('koi_collection');
    const itemsBefore = await countRows('koi_item');
    expect((await client.delete(`/api/collections/${rootId}`)).status()).toBe(204);
    await expectRowCounts({
      koi_collection: collectionsBefore - 3,
      koi_item: itemsBefore - 2,
    });
    expect((await client.get(url)).status()).toBe(404);
  });

  test('wishlists: counts equal the rows the deletion removes @api-delete-impact', async () => {
    const { rootId } = await seedWishlistTree(client);
    const url = `/api/wishlists/${rootId}/delete-impact`;
    expect(await (await client.get(url)).json()).toEqual({ subwishlists: 2, wishes: 3 });
    await expectOwnerOnly(url);

    expect((await client.delete(`/api/wishlists/${rootId}`)).status()).toBe(204);
    await expectRowCounts({ koi_wishlist: 0, koi_wish: 0 });
  });

  test('albums: counts equal the rows the deletion removes @api-delete-impact', async () => {
    const { rootId } = await seedAlbumTree(client);
    const url = `/api/albums/${rootId}/delete-impact`;
    expect(await (await client.get(url)).json()).toEqual({ subalbums: 2, photos: 3 });
    await expectOwnerOnly(url);

    expect((await client.delete(`/api/albums/${rootId}`)).status()).toBe(204);
    await expectRowCounts({ koi_album: 0, koi_photo: 0 });
  });

  test('unused tags: counts only own tags without items @api-delete-impact', async () => {
    const col = await created(client.post('/api/collections', { title: 'Books' }));
    const used = await created(client.post('/api/tags', { label: 'used' }));
    await created(client.post('/api/tags', { label: 'unused 1' }));
    await created(client.post('/api/tags', { label: 'unused 2' }));
    await created(stranger.post('/api/tags', { label: 'not mine' }));
    await created(
      client.post('/api/items', {
        name: 'Dune',
        collection: `/api/collections/${col.id}`,
        tags: [`/api/tags/${used.id}`],
      })
    );

    const unused = await client.get('/api/tags/unused');
    expect(unused.status()).toBe(200);
    expect(await unused.json()).toEqual({ count: 2 });
    expect(await (await stranger.get('/api/tags/unused')).json()).toEqual({ count: 1 });

    const deleted = await client.delete('/api/tags/unused');
    expect(await deleted.json()).toEqual({ deleted: 2 });
    expect(await (await client.get('/api/tags/unused')).json()).toEqual({ count: 0 });
    await expectRowCounts({ koi_tag: 2 });

    stranger.setToken(null);
    expect((await stranger.get('/api/tags/unused')).status()).toBe(401);
  });
});
