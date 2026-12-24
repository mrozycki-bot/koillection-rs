import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, setUserVisibility, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';
import { createTestPng } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-wishlists @ui-albums Wishlists & Albums UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('wishlist & wish creation and transfer to collection @ui-wishlists', async ({ page }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const app = createAdapter(page);
    await app.login(user.username, user.password);

    const colId = await app.createCollection({ title: 'Vinyls' });
    const wlId = await app.createWishlist('Wantlist');
    await app.createWish(wlId, 'Rare LP', '55');
    await expect(page.locator('body')).toContainText('Rare LP');

    await app.transferFirstWishToCollection(wlId, colId);
    await app.openCollection(colId);
    await app.expectCollectionItemVisible('Rare LP');
  });

  test('album & photo creation @ui-albums', async ({ page }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const app = createAdapter(page);
    await app.login(user.username, user.password);

    const albumId = await app.createAlbum('Shelfies');
    await app.createPhoto(albumId, 'Top Shelf', createTestPng(400, 400));
    await app.expectAlbumPhotoVisible('Top Shelf');
  });
});

test.describe('@ui-loans @ui-inventories @ui-history @ui-sharing Loans, Inventories, History & Sharing UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('lending, returning, inventory creation & history log @ui-loans @ui-inventories @ui-history', async ({
    page,
  }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const app = createAdapter(page);
    await app.login(user.username, user.password);

    const colId = await app.createCollection({ title: 'Board Games' });
    const itemId = await app.createItem({ collectionId: colId, name: 'Catan' });

    // Lend & return
    await app.lendItem(itemId, 'Bob');
    await expect(page.locator('body')).toContainText('Bob');
    await app.markFirstLoanReturned();

    // Inventory
    await app.createInventory('Annual Audit');
    await expect(page.locator('body')).toContainText('Annual Audit');
    await expect(page.locator('body')).toContainText('Catan');

    // History
    await app.openHistoryPage();
    await expect(page.locator('body')).toContainText('Board Games');
    await expect(page.locator('body')).toContainText('Catan');
  });

  test('shared profile enforces User.visibility gate and public/internal/private filtering @ui-sharing', async ({
    page,
    browser,
    request,
  }) => {
    const alice = await seedUser({ username: 'alice', visibility: 'private' });
    const bob = await seedUser({ username: 'bob' });

    const api = new ApiClient(request);
    await api.authenticate(alice.username, alice.password);
    const pubCol = await (
      await api.post('/api/collections', { title: 'Public Col', visibility: 'public' })
    ).json();
    const pubItem = await (
      await api.post('/api/items', {
        name: 'Public Item',
        collection: `/api/collections/${pubCol.id}`,
        visibility: 'public',
      })
    ).json();
    const privItem = await (
      await api.post('/api/items', {
        name: 'Private Item',
        collection: `/api/collections/${pubCol.id}`,
        visibility: 'private',
      })
    ).json();
    await api.post('/api/collections', { title: 'Internal Col', visibility: 'internal' });
    await api.post('/api/collections', { title: 'Private Col', visibility: 'private' });

    // Anonymous viewer when alice.visibility = private -> 404
    const anonApp = createAdapter(page);
    expect(await anonApp.openSharedUserProfile('alice')).toBe(404);

    // Enable alice.visibility = public via DB fixture (independent of Stage 11 Settings UI)
    await setUserVisibility('alice', 'public');
    expect(await anonApp.openSharedUserProfile('alice')).toBe(200);
    await expect(page.locator('body')).toContainText('Public Col');
    await expect(page.locator('body')).not.toContainText('Internal Col');
    await expect(page.locator('body')).not.toContainText('Private Col');
    expect(await anonApp.openSharedCollection('alice', pubCol.id)).toBe(200);
    expect(await anonApp.openSharedItem('alice', pubItem.id)).toBe(200);
    await expect(page.locator('body')).toContainText('Public Item');
    expect(await anonApp.openSharedItem('alice', privItem.id)).toBe(404);

    // Authenticated viewer (Bob) sees public + internal, NOT private
    const bobCtx = await browser.newContext();
    const bobPage = await bobCtx.newPage();
    const bobApp = createAdapter(bobPage);
    await bobApp.login(bob.username, bob.password);
    expect(await bobApp.openSharedUserProfile('alice')).toBe(200);
    await expect(bobPage.locator('body')).toContainText('Public Col');
    await expect(bobPage.locator('body')).toContainText('Internal Col');
    await expect(bobPage.locator('body')).not.toContainText('Private Col');
    await bobCtx.close();
  });
});
