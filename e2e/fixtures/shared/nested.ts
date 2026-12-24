import { APIResponse, expect } from '@playwright/test';
import { getPool } from './db';
import { ApiClient } from './api-client';
import { createTestPng, createTestTextFile } from './media';

export async function created(response: Promise<APIResponse>): Promise<{ id: string }> {
  const res = await response;
  expect(res.status(), await res.text()).toBe(201);
  return res.json();
}

export async function uploadImage(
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

export async function countRows(table: string): Promise<number> {
  const res = await getPool().query(`SELECT COUNT(*)::int AS count FROM ${table}`);
  return res.rows[0].count;
}

export async function expectRowCounts(expected: Record<string, number>): Promise<void> {
  const actual: Record<string, number> = {};
  for (const table of Object.keys(expected)) {
    actual[table] = await countRows(table);
  }
  expect(actual).toEqual(expected);
}

/** Root with an image > child with an item > grandchild with an item that has an image, data and a loan. */
export async function seedCollectionTree(client: ApiClient): Promise<{ rootId: string; childId: string }> {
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

export async function seedWishlistTree(client: ApiClient): Promise<{ rootId: string }> {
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

export async function seedAlbumTree(client: ApiClient): Promise<{ rootId: string }> {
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
