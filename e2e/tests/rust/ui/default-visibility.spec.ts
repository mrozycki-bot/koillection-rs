import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';
import { createTestPng } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

// Following the collection dropdown and the reaction to failed requests exist only in koillection-rs.
test.describe('@ui-default-visibility New entries start with the visibility of their parent', () => {
  let client: ApiClient;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(user.username, user.password);
    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  async function read(path: string) {
    const res = await client.get(path, 'application/json');
    expect(res.status()).toBe(200);
    return res.json();
  }

  const collection = (visibility: string, parent?: string) =>
    create('/api/collections', { title: `The ${visibility} one`, visibility, parent });
  const id = (path: string) => path.split('/').pop()!;
  const addPage = (parent: string, entries: string) =>
    `${parent.replace('/api', '')}/${entries}/add`;
  const visibilityOf = (page: Page, form = 'item') =>
    page.getByTestId(`${form}-visibility-select`);

  async function saveItem(page: Page, name: string) {
    await page.getByTestId('item-name-input').fill(name);
    await page.getByTestId('item-submit').click();
    await expect(page.getByTestId('item-detail')).toBeVisible();
    return read(`/api/items/${id(new URL(page.url()).pathname)}`);
  }

  test('a new item takes the visibility of its collection @ui-default-visibility', async ({
    page,
  }) => {
    const secret = await collection('private');
    for (const [parent, visibility] of [
      [secret, 'private'],
      [await collection('internal'), 'internal'],
      [await collection('public'), 'public'],
      // The collection's own visibility counts, as in Legacy PHP
      [await collection('public', secret), 'public'],
    ]) {
      await page.goto(addPage(parent, 'items'));
      await expect(visibilityOf(page)).toHaveValue(visibility);
      expect(await saveItem(page, 'Dune')).toMatchObject({ visibility, collection: parent });
    }
  });

  test('the visibility follows the collection until the user chooses one @ui-default-visibility', async ({
    page,
  }) => {
    const secret = await collection('private');
    const internal = await collection('internal');
    const open = await collection('public');
    const select = page.getByTestId('item-collection-select');

    await page.goto(addPage(open, 'items'));
    await expect(visibilityOf(page)).toHaveValue('public');
    await select.selectOption(id(secret));
    await expect(visibilityOf(page)).toHaveValue('private');
    await select.selectOption(id(internal));
    await expect(visibilityOf(page)).toHaveValue('internal');
    expect(await saveItem(page, 'Dune')).toMatchObject({
      visibility: 'internal',
      collection: internal,
    });

    await page.goto(addPage(open, 'items'));
    await visibilityOf(page).selectOption('internal');
    await select.selectOption(id(secret));
    await expect(select).toHaveValue(id(secret));
    await expect(visibilityOf(page)).toHaveValue('internal');
    expect(await saveItem(page, 'Dune')).toMatchObject({
      visibility: 'internal',
      collection: secret,
    });
  });

  test('editing an item never changes its visibility @ui-default-visibility', async ({ page }) => {
    const secret = await collection('private');
    const internal = await collection('internal');
    const item = await create('/api/items', {
      name: 'Dune',
      collection: secret,
      visibility: 'public',
    });

    await page.goto(`${item.replace('/api', '')}/edit`);
    await expect(visibilityOf(page)).toHaveValue('public');
    expect(await saveItem(page, 'Arrakis')).toMatchObject({ visibility: 'public' });

    await page.goto(`${item.replace('/api', '')}/edit`);
    await page.getByTestId('item-collection-select').selectOption(id(internal));
    await expect(visibilityOf(page)).toHaveValue('public');
    expect(await saveItem(page, 'Dune')).toMatchObject({
      visibility: 'public',
      collection: internal,
    });
  });

  test('new wishes and photos take the visibility of their parent @ui-default-visibility', async ({
    page,
  }) => {
    const wishlist = await create('/api/wishlists', { name: 'Wanted', visibility: 'private' });
    await page.goto(addPage(wishlist, 'wishes'));
    await expect(visibilityOf(page, 'wish')).toHaveValue('private');
    await page.getByTestId('wish-name-input').fill('Vinyl');
    await page.getByTestId('wish-submit').click();
    await expect(page.getByTestId('wishlist-detail')).toBeVisible();
    expect(await read(`${wishlist}/wishes`)).toMatchObject([{ visibility: 'private' }]);

    const album = await create('/api/albums', { title: 'Trips', visibility: 'private' });
    await page.goto(addPage(album, 'photos'));
    await expect(visibilityOf(page, 'photo')).toHaveValue('private');
    await page.getByTestId('photo-title-input').fill('Forum');
    await page.getByTestId('photo-image-input').setInputFiles({
      name: 'photo.png',
      mimeType: 'image/png',
      buffer: createTestPng(40, 40),
    });
    await page.getByTestId('photo-submit').click();
    await expect(page.getByTestId('album-detail')).toBeVisible();
    expect(await read(`${album}/photos`)).toMatchObject([{ visibility: 'private' }]);
  });

  test('nothing can be saved before the parent is loaded @ui-default-visibility', async ({
    page,
  }) => {
    const forms = [
      ['item', await collection('private'), 'items'],
      ['wish', await create('/api/wishlists', { name: 'W', visibility: 'private' }), 'wishes'],
      ['photo', await create('/api/albums', { title: 'A', visibility: 'private' }), 'photos'],
    ];
    for (const [form, parent, entries] of forms) {
      let answer = () => {};
      const waiting = new Promise<void>((resolve) => (answer = resolve));
      await page.route(`**${parent}`, async (route) => {
        await waiting;
        await route.fulfill({ status: 500, json: { detail: 'Disk is on fire' } });
      });
      await page.goto(addPage(parent, entries));
      await expect(page.getByTestId('form-loading')).toBeVisible();
      await expect(page.getByTestId(`${form}-form`)).toHaveCount(0);
      answer();
      await expect(page.getByTestId('form-load-error')).toBeVisible();
      await expect(page.getByTestId(`${form}-form`)).toHaveCount(0);

      await page.unroute(`**${parent}`);
      await page.getByTestId('form-load-retry').click();
      await expect(visibilityOf(page, form)).toHaveValue('private');
    }
  });

  test('a collection that is missing in the list still counts @ui-default-visibility', async ({
    page,
  }) => {
    const secret = await collection('private');
    await page.route('**/api/collections?*', (route) => route.fulfill({ json: [] }));
    await page.goto(addPage(secret, 'items'));
    await expect(page.getByTestId('item-collection-select')).toHaveValue(id(secret));
    await expect(visibilityOf(page)).toHaveValue('private');
    expect(await saveItem(page, 'Dune')).toMatchObject({ visibility: 'private' });
  });
});
