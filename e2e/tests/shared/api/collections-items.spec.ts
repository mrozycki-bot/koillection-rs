import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-collections Collections API', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('CRUD, inline DisplayConfiguration, normalized search, nesting, visibility cascade, cycles, PUT/PATCH, image upload & delete @api-collections', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const bob = await seedUser({ username: 'bob' });

    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    // Create parent collection
    const createParent = await client.post('/api/collections', {
      title: 'Frieren Édition collector',
      visibility: 'private',
    });
    expect(createParent.status()).toBe(201);
    const parent = await createParent.json();
    expect(parent.id).toMatch(/^[0-9a-f-]{36}$/);
    expect(parent.title).toBe('Frieren Édition collector');
    expect(parent.visibility).toBe('private');
    expect(parent.finalVisibility).toBe('private');
    // skip_null_values: false & inline DisplayConfiguration
    expect('itemsDefaultTemplate' in parent).toBe(true);
    expect(parent.itemsDefaultTemplate).toBeNull();
    expect(parent.childrenDisplayConfiguration).toBeTruthy();
    expect(parent.itemsDisplayConfiguration).toBeTruthy();
    expect(typeof parent.color).toBe('string');
    expect(parent.color.length).toBe(6);

    // Create child collection with public visibility -> inherits private finalVisibility
    const createChild = await client.post('/api/collections', {
      title: 'Sub Collection',
      parent: `/api/collections/${parent.id}`,
      visibility: 'public',
    });
    expect(createChild.status()).toBe(201);
    const child = await createChild.json();
    expect(child.parent).toBe(`/api/collections/${parent.id}`);
    expect(child.parentVisibility).toBe('private');
    expect(child.finalVisibility).toBe('private');

    // Subresources: /children and /parent
    const childrenRes = await client.get(`/api/collections/${parent.id}/children`);
    expect(childrenRes.status()).toBe(200);
    const childrenBody = await childrenRes.json();
    expect(childrenBody.totalItems).toBe(1);
    expect(childrenBody.member[0].id).toBe(child.id);

    const parentRes = await client.get(`/api/collections/${child.id}/parent`);
    expect(parentRes.status()).toBe(200);
    expect((await parentRes.json()).id).toBe(parent.id);

    // Normalized ?title= filter
    const searchRes = await client.get('/api/collections?title=EDITION');
    expect(searchRes.status()).toBe(200);
    const searchBody = await searchRes.json();
    expect(searchBody.totalItems).toBe(1);
    expect(searchBody.member[0].id).toBe(parent.id);

    // Parent-cycle validation: parent -> self or descendant => 422
    const selfCycle = await client.patch(`/api/collections/${parent.id}`, {
      parent: `/api/collections/${parent.id}`,
    });
    expect(selfCycle.status()).toBe(422);

    const descCycle = await client.patch(`/api/collections/${parent.id}`, {
      parent: `/api/collections/${child.id}`,
    });
    expect(descCycle.status()).toBe(422);

    // PUT merge semantics (omitting visibility keeps existing value)
    const putRes = await client.put(`/api/collections/${child.id}`, {
      title: 'Sub Collection Renamed',
    });
    expect(putRes.status()).toBe(200);
    const putBody = await putRes.json();
    expect(putBody.title).toBe('Sub Collection Renamed');
    expect(putBody.parent).toBe(`/api/collections/${parent.id}`);

    // PATCH with application/merge-patch+json
    const patchRes = await client.patch(`/api/collections/${child.id}`, {
      title: 'Sub Collection Patched',
    });
    expect(patchRes.status()).toBe(200);
    expect((await patchRes.json()).title).toBe('Sub Collection Patched');

    // Upload image (field: file) -> relative path without leading slash
    const imgRes = await client.uploadMultipart(
      `/api/collections/${parent.id}/image`,
      'file',
      'cover.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(imgRes.status()).toBe(201);
    const imgBody = await imgRes.json();
    expect(imgBody.image).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    // Delete image via deleteImage: true
    const delImgRes = await client.patch(`/api/collections/${parent.id}`, {
      deleteImage: true,
    });
    expect(delImgRes.status()).toBe(200);
    expect((await delImgRes.json()).image).toBeNull();

    // Cross-user isolation: Bob gets 404 on item, 200 empty on subresource collection
    const bobClient = new ApiClient(request);
    await bobClient.authenticate(bob.username, bob.password);
    expect((await bobClient.get(`/api/collections/${parent.id}`)).status()).toBe(404);
    const bobChildren = await bobClient.get(`/api/collections/${parent.id}/children`);
    expect(bobChildren.status()).toBe(200);
    const bobChildrenBody = await bobChildren.json();
    expect(bobChildrenBody.totalItems).toBe(0);
    expect(bobChildrenBody.member).toEqual([]);

    // Delete child then parent
    expect((await client.delete(`/api/collections/${child.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/collections/${parent.id}`)).status()).toBe(204);
  });
});

test.describe('@api-items Items API', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('CRUD, collection relation, normalized name filter, image upload & deleteImage @api-items', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const col = await (await client.post('/api/collections', { title: 'Manga' })).json();

    // Create two items
    const createRes = await client.post('/api/items', {
      name: 'Frieren #1 Édition spéciale',
      quantity: 2,
      description: 'First volume',
      collection: `/api/collections/${col.id}`,
      visibility: 'public',
    });
    expect(createRes.status()).toBe(201);
    const item = await createRes.json();
    expect(item.id).toMatch(/^[0-9a-f-]{36}$/);
    expect(item.quantity).toBe(2);
    expect(item.collection).toBe(`/api/collections/${col.id}`);

    await client.post('/api/items', {
      name: 'Frieren #2',
      collection: `/api/collections/${col.id}`,
    });

    // Collection items & normalized name search
    const colItems = await client.get(`/api/collections/${col.id}/items`);
    expect(colItems.status()).toBe(200);
    expect((await colItems.json()).totalItems).toBe(2);

    const filtered = await client.get(`/api/items?name=SPECIALE`);
    expect(filtered.status()).toBe(200);
    const filteredBody = await filtered.json();
    expect(filteredBody.totalItems).toBe(1);
    expect(filteredBody.member[0].id).toBe(item.id);

    // Item -> collection subresource
    const itemCol = await client.get(`/api/items/${item.id}/collection`);
    expect(itemCol.status()).toBe(200);
    expect((await itemCol.json()).id).toBe(col.id);

    // PATCH item
    const patchRes = await client.patch(`/api/items/${item.id}`, { quantity: 3 });
    expect(patchRes.status()).toBe(200);
    expect((await patchRes.json()).quantity).toBe(3);

    // Upload image (field: file)
    const uploadRes = await client.uploadMultipart(
      `/api/items/${item.id}/image`,
      'file',
      'item.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(uploadRes.status()).toBe(201);
    const uploaded = await uploadRes.json();
    expect(uploaded.image).toMatch(/^uploads\/[0-9a-f-]{36}\//);
    expect(uploaded.imageSmallThumbnail).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    // Delete image via deleteImage: true
    const delImg = await client.patch(`/api/items/${item.id}`, { deleteImage: true });
    expect(delImg.status()).toBe(200);
    expect((await delImg.json()).image).toBeNull();

    // Delete item
    expect((await client.delete(`/api/items/${item.id}`)).status()).toBe(204);
  });
});
