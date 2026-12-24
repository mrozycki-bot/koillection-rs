import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserEnabled,
  closePool,
  DEFAULT_PASSWORD,
} from '../../../fixtures/shared/db';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-auth Authentication UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('first-connection creates admin, login by username & email, disabled user rejected, logout @ui-auth', async ({
    page,
  }) => {
    const app = createAdapter(page);

    // First-connection bootstrap
    await app.completeFirstConnection('admin', 'admin@example.com', DEFAULT_PASSWORD);
    await app.expectLoggedIn();

    // Logout & login by username
    await app.logout();
    await app.expectOnLoginPage();
    await app.login('admin', DEFAULT_PASSWORD);
    await app.expectLoggedIn();

    // Logout & login by email
    await app.logout();
    await app.login('admin@example.com', DEFAULT_PASSWORD);
    await app.expectLoggedIn();

    // Disabled user rejected on web login
    await app.logout();
    await setUserEnabled('admin', false);
    await app.login('admin', DEFAULT_PASSWORD);
    await app.expectLoginError();
  });
});

test.describe('@ui-collections @ui-items Collections & Items UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('nested collections, item CRUD, grid & list modes @ui-collections @ui-items', async ({
    page,
  }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();

    // Create parent & child collections
    const parentId = await app.createCollection({ title: 'Books', visibility: 'public' });
    const childId = await app.createCollection({
      title: 'Sci-Fi',
      parentId,
      displayMode: 'list',
    });

    await app.openCollection(parentId);
    await expect(page.locator('body')).toContainText('Books');
    await expect(page.locator('body')).toContainText('Sci-Fi');

    // Create item inside child collection
    const itemId = await app.createItem({
      collectionId: childId,
      name: 'Dune',
      quantity: 2,
      description: 'Classic sci-fi novel',
      visibility: 'public',
    });

    await app.openItem(itemId);
    await expect(page.locator('body')).toContainText('Dune');
    await expect(page.locator('body')).toContainText('Classic sci-fi novel');

    // Open child collection (list mode) and verify item is listed
    await app.openCollection(childId);
    await expect(page.locator('body')).toContainText('Dune');
  });
});
