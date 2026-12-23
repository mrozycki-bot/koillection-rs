import fs from 'fs';
import path from 'path';
import { APIResponse, test, expect } from '@playwright/test';
import { resetDatabase, seedUser, getPool, closePool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';
import { createTestPng, createTestTextFile } from '../../fixtures/media';

const UPLOADS_DIR = process.env.UPLOADS_DIR ?? '';

test.afterAll(async () => {
  await closePool();
});

async function created(response: Promise<APIResponse>): Promise<{ id: string }> {
  const res = await response;
  expect(res.status(), await res.text()).toBe(201);
  return res.json();
}

async function uploadImage(
  client: ApiClient,
  resource: string,
  fieldName = 'file'
): Promise<void> {
  await created(
    client.uploadMultipart(
      `${resource}/image`,
      fieldName,
      'image.png',
      'image/png',
      createTestPng(400, 400)
    )
  );
}

function uploadedFiles(): string[] {
  expect(UPLOADS_DIR, 'UPLOADS_DIR must point at the uploads of the tested app').not.toBe('');
  return fs
    .readdirSync(UPLOADS_DIR, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name !== '.gitkeep')
    .map((entry) => path.join(entry.parentPath, entry.name))
    .sort();
}

async function countRows(table: string): Promise<number> {
  const res = await getPool().query(`SELECT COUNT(*)::int AS count FROM ${table}`);
  return res.rows[0].count;
}

async function expectRowCounts(expected: Record<string, number>): Promise<void> {
  const actual: Record<string, number> = {};
  for (const table of Object.keys(expected)) {
    actual[table] = await countRows(table);
  }
  expect(actual).toEqual(expected);
}

/** Root with an image > child with an item > grandchild with an item that has an image, data and a loan. */
async function seedCollectionTree(client: ApiClient): Promise<{ rootId: string; childId: string }> {
  const root = await created(client.post('/api/collections', { title: 'Root' }));
  const child = await created(
    client.post('/api/collections', { title: 'Child', parent: `/api/collections/${root.id}` })
  );
  const grandchild = await created(
    client.post('/api/collections', { title: 'Grandchild', parent: `/api/collections/${child.id}` })
  );
  await uploadImage(client, `/api/collections/${root.id}`);
  await uploadImage(client, `/api/collections/${grandchild.id}`);

  await created(
    client.post('/api/items', { name: 'Child item', collection: `/api/collections/${child.id}` })
  );
  const item = await created(
    client.post('/api/items', {
      name: 'Grandchild item',
      collection: `/api/collections/${grandchild.id}`,
    })
  );
  await uploadImage(client, `/api/items/${item.id}`);

  const imageDatum = await created(
    client.post('/api/data', { item: `/api/items/${item.id}`, label: 'Scan', type: 'image' })
  );
  await uploadImage(client, `/api/data/${imageDatum.id}`, 'fileImage');
  const fileDatum = await created(
    client.post('/api/data', {
      collection: `/api/collections/${grandchild.id}`,
      label: 'Notes',
      type: 'file',
    })
  );
  await created(
    client.uploadMultipart(
      `/api/data/${fileDatum.id}/file`,
      'fileFile',
      'notes.txt',
      'text/plain',
      createTestTextFile()
    )
  );
  await created(
    client.post('/api/loans', {
      item: `/api/items/${item.id}`,
      lentTo: 'Charlie',
      lentAt: '2026-01-15T10:00:00+00:00',
    })
  );
  return { rootId: root.id, childId: child.id };
}

async function seedWishlistTree(client: ApiClient): Promise<{ rootId: string }> {
  const root = await created(client.post('/api/wishlists', { name: 'Root' }));
  const child = await created(
    client.post('/api/wishlists', { name: 'Child', parent: `/api/wishlists/${root.id}` })
  );
  const grandchild = await created(
    client.post('/api/wishlists', { name: 'Grandchild', parent: `/api/wishlists/${child.id}` })
  );
  await uploadImage(client, `/api/wishlists/${child.id}`);
  for (const parent of [root, grandchild, grandchild]) {
    const wish = await created(
      client.post('/api/wishes', { name: 'Wish', wishlist: `/api/wishlists/${parent.id}` })
    );
    await uploadImage(client, `/api/wishes/${wish.id}`);
  }
  return { rootId: root.id };
}

async function seedAlbumTree(client: ApiClient): Promise<{ rootId: string }> {
  const root = await created(client.post('/api/albums', { title: 'Root' }));
  const child = await created(
    client.post('/api/albums', { title: 'Child', parent: `/api/albums/${root.id}` })
  );
  const grandchild = await created(
    client.post('/api/albums', { title: 'Grandchild', parent: `/api/albums/${child.id}` })
  );
  await uploadImage(client, `/api/albums/${child.id}`);
  for (const parent of [root, grandchild, grandchild]) {
    const photo = await created(
      client.post('/api/photos', { title: 'Photo', album: `/api/albums/${parent.id}` })
    );
    await uploadImage(client, `/api/photos/${photo.id}`);
  }
  return { rootId: root.id };
}

test.describe('@api-delete-nested Deleting a parent removes everything below it', () => {
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  test('collection with nested collections, items, data, loans and files @api-delete-nested', async () => {
    const kept = await created(client.post('/api/collections', { title: 'Kept' }));
    await created(
      client.post('/api/items', { name: 'Kept item', collection: `/api/collections/${kept.id}` })
    );
    await uploadImage(client, `/api/collections/${kept.id}`);
    const keptFiles = uploadedFiles();
    expect(keptFiles.length).toBeGreaterThan(0);

    const { rootId } = await seedCollectionTree(client);
    expect(uploadedFiles().length).toBeGreaterThan(keptFiles.length);

    expect((await client.delete(`/api/collections/${rootId}`)).status()).toBe(204);

    await expectRowCounts({ koi_collection: 1, koi_item: 1, koi_datum: 0, koi_loan: 0 });
    expect(uploadedFiles()).toEqual(keptFiles);
  });

  test('wishlist with nested wishlists, wishes and files @api-delete-nested', async () => {
    const kept = await created(client.post('/api/wishlists', { name: 'Kept' }));
    await uploadImage(client, `/api/wishlists/${kept.id}`);
    const keptFiles = uploadedFiles();

    const { rootId } = await seedWishlistTree(client);
    expect(uploadedFiles().length).toBeGreaterThan(keptFiles.length);

    expect((await client.delete(`/api/wishlists/${rootId}`)).status()).toBe(204);

    await expectRowCounts({ koi_wishlist: 1, koi_wish: 0 });
    expect(uploadedFiles()).toEqual(keptFiles);
  });

  test('album with nested albums, photos and files @api-delete-nested', async () => {
    const kept = await created(client.post('/api/albums', { title: 'Kept' }));
    await uploadImage(client, `/api/albums/${kept.id}`);
    const keptFiles = uploadedFiles();

    const { rootId } = await seedAlbumTree(client);
    expect(uploadedFiles().length).toBeGreaterThan(keptFiles.length);

    expect((await client.delete(`/api/albums/${rootId}`)).status()).toBe(204);

    await expectRowCounts({ koi_album: 1, koi_photo: 0 });
    expect(uploadedFiles()).toEqual(keptFiles);
  });
});

// The legacy PHP API has no endpoints that count what a deletion removes.
if (process.env.TARGET === 'rust-yew') {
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
}
