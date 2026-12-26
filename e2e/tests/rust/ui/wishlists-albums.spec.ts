import { test, expect, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  closePool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { createTestPng } from '../../../fixtures/shared/media';
import { insertMany } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other pages, without filters and without a dialog for the transfer.
test.describe('@ui-wishlists-albums Pages of wishlists and albums', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  const read = async (path: string) => (await client.get(path)).json();
  const wishes = (page: Page) => page.getByTestId('wish-name');
  const photos = (page: Page) => page.getByTestId('photo-title');

  test('the filter finds wishes and photos on every page @ui-wishlists-albums', async ({
    page,
  }) => {
    const wishlist = await create('/api/wishlists', { name: 'Records to find' });
    await create('/api/wishlists', {
      name: 'First pressings',
      parent: `/api/wishlists/${wishlist}`,
    });
    const numbered = (i: number) => `Entry ${String(i).padStart(3, '0')}`;
    await insertMany('koi_wish', alice.id, 201, (i) => ({
      name: numbered(i),
      wishlist_id: wishlist,
      position: i,
    }));
    await page.goto(`/wishlists/${wishlist}`);
    await expect(page.getByTestId('wishlist-detail')).toContainText('201 wishes');
    await expect(page.getByText('First pressings')).toBeVisible();
    await page.getByTestId('name-filter').fill('entry 200');
    await expect(wishes(page)).toHaveText(['Entry 200']);
    // The filter is for wishes, and a move needs the neighbours
    await expect(page.getByText('First pressings')).toBeHidden();
    await page.getByTestId('wish-menu').click();
    await expect(page.getByTestId('edit-wish-btn')).toBeVisible();
    await expect(page.getByTestId('wish-move-up-btn')).toBeHidden();

    const album = await create('/api/albums', { title: 'Summer' });
    await insertMany('koi_photo', alice.id, 201, (i) => ({
      title: numbered(i),
      album_id: album,
    }));
    await page.goto(`/albums/${album}`);
    await expect(page.getByTestId('album-detail')).toContainText('201 photos');
    const filter = page.getByTestId('name-filter');
    await filter.fill('200');
    await expect(photos(page)).toHaveText(['Entry 200']);
    await expect(page.getByTestId('album-detail')).toContainText('201 photos');
    await filter.fill('no such photo');
    await expect(photos(page)).toHaveCount(0);
    await expect(page.getByTestId('photos-empty')).toBeHidden();
    await filter.fill('');
    await expect(photos(page)).toHaveCount(200);
  });

  test('wishes can be moved with the keyboard @ui-wishlists-albums', async ({ page }) => {
    const wishlist = await create('/api/wishlists', { name: 'Records' });
    await insertMany('koi_wish', alice.id, 3, (i) => ({
      name: `Wish ${i}`,
      wishlist_id: wishlist,
      position: i,
    }));
    await page.goto(`/wishlists/${wishlist}`);
    const first = page.getByTestId('wish-card').filter({ hasText: 'Wish 0' });
    for (const order of [
      ['Wish 1', 'Wish 0', 'Wish 2'],
      ['Wish 1', 'Wish 2', 'Wish 0'],
    ]) {
      await first.getByTestId('wish-menu').press('Enter');
      const saved = page.waitForResponse((r) => r.request().method() !== 'GET');
      await first.getByTestId('wish-move-down-btn').press('Enter');
      expect((await saved).ok()).toBe(true);
      await expect(wishes(page)).toHaveText(order);
      await expect(first.getByTestId('wish-menu')).toBeFocused();
    }
  });

  test('a wish becomes an item of the chosen collection @ui-wishlists-albums', async ({ page }) => {
    const collection = await create('/api/collections', { title: 'Records' });
    const wishlist = await create('/api/wishlists', { name: 'Birthday' });
    await create('/api/wishes', {
      name: 'Slow Weather',
      wishlist: `/api/wishlists/${wishlist}`,
    });
    await page.goto(`/wishlists/${wishlist}`);
    await page.getByTestId('wish-menu').click();
    await page.getByTestId('transfer-wish-btn').click();
    const dialog = page.getByTestId('transfer-wish-panel');
    await expect(dialog).toContainText('Slow Weather');
    await dialog.getByTestId('transfer-collection-select').selectOption(collection);
    await dialog.getByTestId('transfer-confirm-btn').click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Slow Weather');
    await expect(page.getByText('The item was created and the wish removed.')).toBeVisible();
    expect((await read(`/api/wishlists/${wishlist}/wishes`)).member).toEqual([]);
    const items = (await read(`/api/collections/${collection}/items`)).member;
    expect(items.map((item: { name: string }) => item.name)).toEqual(['Slow Weather']);
  });

  test('new lists can be inside another one, with its visibility @ui-wishlists-albums', async ({
    page,
  }) => {
    for (const { list, label } of [
      { list: 'wishlist', label: 'name' },
      { list: 'album', label: 'title' },
    ]) {
      const path = `/${list}s`;
      const parent = await create(`/api${path}`, { [label]: 'Outer', visibility: 'internal' });
      await page.goto(`${path}/${parent}`);
      await page.getByTestId(`${list}-menu`).click();
      await page.getByTestId(`add-sub${list}-btn`).click();
      await expect(page.getByTestId(`${list}-parent-select`)).toHaveValue(parent);
      const visibility = page.getByTestId(`${list}-visibility-select`);
      await expect(visibility).toHaveValue('internal');
      await page.getByTestId(`${list}-parent-select`).selectOption('');
      await expect(visibility).toHaveValue('public');
      await page.getByTestId(`${list}-parent-select`).selectOption(parent);
      await page.getByTestId(`${list}-${label}-input`).fill('Inner');
      await page.getByTestId(`${list}-submit`).click();
      await expect(page.getByRole('heading', { level: 1 })).toHaveText('Inner');

      const id = page.url().split('/').pop();
      expect(await read(`/api${path}/${id}`)).toMatchObject({
        parent: `/api${path}/${parent}`,
        visibility: 'internal',
      });
      await page.goto(`${path}/${parent}`);
      await page.getByRole('link', { name: 'Inner' }).click();
      await expect(page).toHaveURL(new RegExp(`${path}/${id}$`));
    }
  });

  test('forms move a wish and a photo to another list @ui-wishlists-albums', async ({ page }) => {
    const [from, to] = [
      await create('/api/wishlists', { name: 'From' }),
      await create('/api/wishlists', { name: 'To' }),
    ];
    const wish = await create('/api/wishes', {
      name: 'Tea pot',
      wishlist: `/api/wishlists/${from}`,
      price: '12.5',
      currency: 'EUR',
    });
    await page.goto(`/wishes/${wish}/edit`);
    await page.getByTestId('wish-wishlist-select').selectOption(to);
    await page.getByTestId('wish-submit').click();
    await expect(page).toHaveURL(new RegExp(`/wishlists/${to}$`));
    await expect(wishes(page)).toHaveText(['Tea pot']);

    const album = await create('/api/albums', { title: 'From' });
    const other = await create('/api/albums', { title: 'To' });
    const takenAt = '2025-07-03T09:30:00+00:00';
    const photo = await create('/api/photos', {
      title: 'Lighthouse',
      album: `/api/albums/${album}`,
      takenAt,
    });
    await page.goto(`/photos/${photo}/edit`);
    await page.getByTestId('photo-album-select').selectOption(other);
    await page.getByTestId('photo-submit').click();
    await expect(page).toHaveURL(new RegExp(`/albums/${other}$`));
    await expect(photos(page)).toHaveText(['Lighthouse']);
    // The form shows only the day, but keeps the time
    expect((await read(`/api/photos/${photo}`)).takenAt).toBe(takenAt);
  });

  test('photos open in the viewer with place and comment @ui-wishlists-albums', async ({
    page,
  }) => {
    const album = await create('/api/albums', { title: 'Summer' });
    for (const [title, day] of [
      ['Low tide', '01'],
      ['Without image', '02'],
      ['Lighthouse', '03'],
    ]) {
      const photo = await create('/api/photos', {
        title,
        album: `/api/albums/${album}`,
        place: 'Baltic coast',
        comment: `Comment of ${title}`,
        takenAt: `2025-07-${day}T09:30:00+00:00`,
      });
      if (title !== 'Without image') {
        const res = await client.uploadMultipart(
          `/api/photos/${photo}/image`,
          'file',
          'photo.png',
          'image/png',
          createTestPng(300, 200)
        );
        expect(res.ok()).toBe(true);
      }
    }
    await page.goto(`/albums/${album}`);
    await expect(photos(page)).toHaveText(['Lighthouse', 'Without image', 'Low tide']);
    await page.getByRole('button', { name: /^Lighthouse/ }).click();
    const viewer = page.getByTestId('photo-lightbox');
    await expect(viewer).toContainText('Baltic coast');
    await expect(viewer).toContainText('Comment of Lighthouse');
    await expect(viewer).toContainText('1 of 2');
    // A photo without an image has no place in the viewer
    await page.keyboard.press('ArrowRight');
    await expect(viewer).toContainText('Comment of Low tide');
    await page.keyboard.press('Escape');
    await expect(viewer).toBeHidden();
    await page.getByRole('link', { name: /Without image/ }).click();
    await expect(page.getByTestId('photo-title-input')).toHaveValue('Without image');
  });

  test('a large album loads only the pictures near the window @ui-wishlists-albums', async ({
    page,
  }) => {
    const album = await create('/api/albums', { title: 'Summer' });
    await insertMany('koi_photo', alice.id, 400, (i) => ({
      title: `Photo ${i}`,
      album_id: album,
      image: `uploads/photo-${i}.png`,
      image_small_thumbnail: `uploads/photo-${i}_small.png`,
    }));
    const requested = new Set<string>();
    await page.route('**/uploads/photo-*', async (route) => {
      requested.add(route.request().url());
      await route.fulfill({ contentType: 'image/png', body: createTestPng(300, 200) });
    });
    await page.goto(`/albums/${album}`);
    await expect(photos(page)).toHaveCount(200);
    await page.waitForLoadState('networkidle');
    expect(requested.size).toBeGreaterThan(0);
    expect(requested.size).toBeLessThan(120);
    await page.getByTestId('photos-load-more').click();
    await expect(photos(page)).toHaveCount(400);
    expect([...requested].filter((url) => !url.includes('_small'))).toEqual([]);

    // The shape of the tile follows its picture
    const box = await page.getByTestId('photo-card').first().boundingBox();
    expect(box!.width).toBeGreaterThan(box!.height);
    await page.getByTestId('photo-card').last().scrollIntoViewIfNeeded();
    const last = page.getByTestId('photo-card').last().locator('img');
    await expect
      .poll(() => last.evaluate((img: HTMLImageElement) => img.naturalWidth))
      .toBe(300);
  });
});
