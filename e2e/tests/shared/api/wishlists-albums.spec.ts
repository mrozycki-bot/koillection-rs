import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-wishlists @api-wishes Wishlists & Wishes API', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('Wishlist & Wish CRUD, nesting, cycle check, image upload & deleteImage @api-wishlists @api-wishes', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    // Create parent & child wishlist
    const parent = await (
      await client.post('/api/wishlists', { name: 'Main Wishlist', visibility: 'public' })
    ).json();
    expect(parent.id).toMatch(/^[0-9a-f-]{36}$/);
    expect(parent.color.length).toBe(6);

    const child = await (
      await client.post('/api/wishlists', {
        name: 'Sub Wishlist',
        parent: `/api/wishlists/${parent.id}`,
      })
    ).json();

    expect((await (await client.get(`/api/wishlists/${parent.id}/children`)).json()).totalItems).toBe(
      1
    );
    expect((await (await client.get(`/api/wishlists/${child.id}/parent`)).json()).id).toBe(
      parent.id
    );

    // Cycle validation -> 422
    const cycle = await client.patch(`/api/wishlists/${parent.id}`, {
      parent: `/api/wishlists/${child.id}`,
    });
    expect(cycle.status()).toBe(422);

    // Wishlist image upload & deleteImage
    const wlImg = await client.uploadMultipart(
      `/api/wishlists/${parent.id}/image`,
      'file',
      'wl.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(wlImg.status()).toBe(201);
    expect((await wlImg.json()).image).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    const wlDelImg = await client.patch(`/api/wishlists/${parent.id}`, { deleteImage: true });
    expect(wlDelImg.status()).toBe(200);
    expect((await wlDelImg.json()).image).toBeNull();

    // Wish CRUD
    const wishRes = await client.post('/api/wishes', {
      name: 'Rare Vinyl',
      url: 'https://example.com/vinyl',
      price: '45.00',
      currency: 'EUR',
      comment: 'First pressing',
      wishlist: `/api/wishlists/${parent.id}`,
    });
    expect(wishRes.status()).toBe(201);
    const wish = await wishRes.json();

    expect((await (await client.get(`/api/wishlists/${parent.id}/wishes`)).json()).totalItems).toBe(
      1
    );
    expect((await (await client.get(`/api/wishes/${wish.id}/wishlist`)).json()).id).toBe(parent.id);

    // Wish image upload & deleteImage
    const wImg = await client.uploadMultipart(
      `/api/wishes/${wish.id}/image`,
      'file',
      'wish.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(wImg.status()).toBe(201);
    expect((await wImg.json()).image).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    const wDelImg = await client.patch(`/api/wishes/${wish.id}`, { deleteImage: true });
    expect(wDelImg.status()).toBe(200);
    expect((await wDelImg.json()).image).toBeNull();

    // Cleanup
    expect((await client.delete(`/api/wishes/${wish.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/wishlists/${child.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/wishlists/${parent.id}`)).status()).toBe(204);
  });
});

test.describe('@api-albums @api-photos Albums & Photos API', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('Album & Photo CRUD, nesting, cycle check & image uploads @api-albums @api-photos', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const parent = await (
      await client.post('/api/albums', { title: 'Conventions', visibility: 'public' })
    ).json();
    expect(parent.color.length).toBe(6);

    const child = await (
      await client.post('/api/albums', {
        title: '2026 Expo',
        parent: `/api/albums/${parent.id}`,
      })
    ).json();

    expect((await (await client.get(`/api/albums/${parent.id}/children`)).json()).totalItems).toBe(
      1
    );
    expect((await (await client.get(`/api/albums/${child.id}/parent`)).json()).id).toBe(parent.id);

    // Cycle validation -> 422
    const cycle = await client.patch(`/api/albums/${parent.id}`, {
      parent: `/api/albums/${child.id}`,
    });
    expect(cycle.status()).toBe(422);

    // Album image upload & deleteImage
    const aImg = await client.uploadMultipart(
      `/api/albums/${parent.id}/image`,
      'file',
      'album.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(aImg.status()).toBe(201);
    expect((await aImg.json()).image).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    const aDelImg = await client.patch(`/api/albums/${parent.id}`, { deleteImage: true });
    expect(aDelImg.status()).toBe(200);
    expect((await aDelImg.json()).image).toBeNull();

    // Photo CRUD + image upload (no deleteImage on Photo in Legacy API)
    const photoRes = await client.post('/api/photos', {
      title: 'Booth Shot',
      comment: 'Main hall',
      place: 'Paris',
      album: `/api/albums/${parent.id}`,
    });
    expect(photoRes.status()).toBe(201);
    const photo = await photoRes.json();

    expect((await (await client.get(`/api/albums/${parent.id}/photos`)).json()).totalItems).toBe(1);
    expect((await (await client.get(`/api/photos/${photo.id}/album`)).json()).id).toBe(parent.id);

    const pImg = await client.uploadMultipart(
      `/api/photos/${photo.id}/image`,
      'file',
      'photo.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(pImg.status()).toBe(201);
    expect((await pImg.json()).image).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    expect((await client.delete(`/api/photos/${photo.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/albums/${child.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/albums/${parent.id}`)).status()).toBe(204);
  });
});
