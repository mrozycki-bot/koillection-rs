import fs from 'fs';
import path from 'path';
import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import {
  created,
  expectRowCounts,
  seedAlbumTree,
  seedCollectionTree,
  seedWishlistTree,
  uploadImage,
} from '../../../fixtures/shared/nested';

const UPLOADS_DIR = process.env.UPLOADS_DIR ?? '';

test.afterAll(async () => {
  await closePool();
});

function uploadedFiles(): string[] {
  expect(UPLOADS_DIR, 'UPLOADS_DIR must point at the uploads of the tested app').not.toBe('');
  return fs
    .readdirSync(UPLOADS_DIR, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name !== '.gitkeep')
    .map((entry) => path.join(entry.parentPath, entry.name))
    .sort();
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
