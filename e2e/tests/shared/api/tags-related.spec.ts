import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-tags @api-tag-categories @api-related-items Tags, Categories & Related Items API', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('TagCategory and Tag CRUD, normalized label search, image upload & item links @api-tags @api-tag-categories', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    // TagCategory CRUD (auto-color when omitted)
    const catRes = await client.post('/api/tag_categories', {
      label: 'Genre',
      description: 'Book genres',
    });
    expect(catRes.status()).toBe(201);
    const cat = await catRes.json();
    expect(typeof cat.color).toBe('string');
    expect(cat.color.length).toBeGreaterThanOrEqual(6);

    // Tag CRUD
    const tagRes = await client.post('/api/tags', {
      label: 'Édition Limitée',
      description: 'Special prints',
      category: `/api/tag_categories/${cat.id}`,
      visibility: 'public',
    });
    expect(tagRes.status()).toBe(201);
    const tag = await tagRes.json();
    expect(tag.category).toBe(`/api/tag_categories/${cat.id}`);

    // Normalized ?label= filter
    const searchRes = await client.get('/api/tags?label=LIMITEE');
    expect(searchRes.status()).toBe(200);
    const searchBody = await searchRes.json();
    expect(searchBody.totalItems).toBe(1);
    expect(searchBody.member[0].id).toBe(tag.id);

    // Subresources: /tag_categories/{id}/tags and /tags/{id}/category
    expect((await (await client.get(`/api/tag_categories/${cat.id}/tags`)).json()).totalItems).toBe(
      1
    );
    expect((await (await client.get(`/api/tags/${tag.id}/category`)).json()).id).toBe(cat.id);

    // Upload tag image & deleteImage
    const up = await client.uploadMultipart(
      `/api/tags/${tag.id}/image`,
      'file',
      'tag.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(up.status()).toBe(201);
    expect((await up.json()).image).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    const delImg = await client.patch(`/api/tags/${tag.id}`, { deleteImage: true });
    expect(delImg.status()).toBe(200);
    expect((await delImg.json()).image).toBeNull();

    // Attach tag to an item
    const col = await (await client.post('/api/collections', { title: 'Books' })).json();
    const item = await (
      await client.post('/api/items', {
        name: 'Collector Book',
        collection: `/api/collections/${col.id}`,
        tags: [`/api/tags/${tag.id}`],
      })
    ).json();

    expect((await (await client.get(`/api/items/${item.id}/tags`)).json()).totalItems).toBe(1);
    expect((await (await client.get(`/api/tags/${tag.id}/items`)).json()).totalItems).toBe(1);

    // Delete tag & category
    expect((await client.delete(`/api/tags/${tag.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/tag_categories/${cat.id}`)).status()).toBe(204);
  });

  test('Item related_items API preserves owning-side asymmetry @api-related-items', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const col = await (await client.post('/api/collections', { title: 'Series' })).json();
    const itemB = await (
      await client.post('/api/items', {
        name: 'Volume 2',
        collection: `/api/collections/${col.id}`,
      })
    ).json();
    const itemA = await (
      await client.post('/api/items', {
        name: 'Volume 1',
        collection: `/api/collections/${col.id}`,
        relatedItems: [`/api/items/${itemB.id}`],
      })
    ).json();

    // Owning side returns Volume 2
    const relA = await (await client.get(`/api/items/${itemA.id}/related_items`)).json();
    expect(relA.totalItems).toBe(1);
    expect(relA.member[0].id).toBe(itemB.id);

    // Non-owning side returns empty on Legacy /api/items/{id}/related_items
    const relB = await (await client.get(`/api/items/${itemB.id}/related_items`)).json();
    expect(relB.totalItems).toBe(0);
  });
});
