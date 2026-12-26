import { Page, test, expect } from '@playwright/test';
import { resetDatabase, seedUser, seedInventory, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';
import { createTestPng } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

/** Records every request that changes data, so tests can prove that nothing was sent. */
function recordRequests(page: Page, method: string): string[] {
  const urls: string[] = [];
  page.on('request', (request) => {
    if (request.method() === method) {
      urls.push(new URL(request.url()).pathname);
    }
  });
  return urls;
}

// These tests drive the dialog of the Yew app. Legacy PHP has its own confirmation pages.
test.describe('@ui-delete-confirmation Confirmation before deleting', () => {
  let client: ApiClient;
  let userId: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    userId = user.id;
    client = new ApiClient(request);
    await client.authenticate(user.username, user.password);
    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();
  });

  async function create(url: string, data: unknown): Promise<string> {
    const res = await client.post(url, data);
    expect(res.ok(), await res.text()).toBe(true);
    return (await res.json()).id;
  }

  /** On a collection, the button to delete it is in a menu. */
  async function openMenu(page: Page) {
    await page.getByTestId('collection-menu').click();
  }

  async function openCollectionDialog(page: Page): Promise<string> {
    const id = await create('/api/collections', { title: 'Vinyls' });
    await page.goto(`/collections/${id}`);
    await openMenu(page);
    await page.getByTestId('delete-collection-btn').click();
    await expect(page.getByTestId('confirm-dialog')).toBeVisible();
    return id;
  }

  test('Cancel, Escape and clicking outside delete nothing @ui-delete-confirmation', async ({
    page,
  }) => {
    const deletes = recordRequests(page, 'DELETE');
    const id = await openCollectionDialog(page);
    const dialog = page.getByTestId('confirm-dialog');
    const openButton = page.getByTestId('collection-menu');
    const openDialog = async () => {
      await openButton.click();
      await page.getByTestId('delete-collection-btn').click();
    };

    await expect(dialog).toContainText('Vinyls');
    await expect(page.getByTestId('confirm-dialog-cancel')).toBeFocused();
    await page.getByTestId('confirm-dialog-cancel').click();
    await expect(dialog).toBeHidden();
    await expect(openButton).toBeFocused();

    await openDialog();
    await expect(dialog).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();

    await openDialog();
    await expect(dialog).toBeVisible();
    await page.getByTestId('confirm-dialog-message').click();
    await expect(dialog).toBeVisible();
    await page.mouse.click(5, 5);
    await expect(dialog).toBeHidden();

    // Enter activates the focused button, which must be the safe one.
    await openDialog();
    await expect(dialog).toBeVisible();
    await page.keyboard.press('Enter');
    await expect(dialog).toBeHidden();

    expect(deletes).toEqual([]);
    expect((await client.get(`/api/collections/${id}`)).status()).toBe(200);
  });

  test('a double click on Delete only opens the dialog @ui-delete-confirmation', async ({
    page,
  }) => {
    const deletes = recordRequests(page, 'DELETE');
    const id = await create('/api/collections', { title: 'Vinyls' });
    await page.goto(`/collections/${id}`);
    await openMenu(page);
    await page.getByTestId('delete-collection-btn').dblclick();
    await expect(page.getByTestId('confirm-dialog')).toBeVisible();
    expect(deletes).toEqual([]);
  });

  test('a double click on the confirmation sends one request @ui-delete-confirmation', async ({
    page,
  }) => {
    const deletes = recordRequests(page, 'DELETE');
    await page.route('**/api/collections/*', async (route) => {
      if (route.request().method() === 'DELETE') {
        await new Promise((resolve) => setTimeout(resolve, 1000));
      }
      await route.continue();
    });
    const id = await openCollectionDialog(page);
    const dialog = page.getByTestId('confirm-dialog');

    await page.getByTestId('confirm-dialog-confirm').dblclick();
    await expect(page.getByTestId('confirm-dialog-confirm')).toBeDisabled();
    // The running deletion cannot be dismissed as if it had been cancelled.
    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    await page.mouse.click(5, 5);
    await expect(dialog).toBeVisible();

    await expect(page).toHaveURL(/\/collections$/);
    expect(deletes).toEqual([`/api/collections/${id}`]);
    expect((await client.get(`/api/collections/${id}`)).status()).toBe(404);
  });

  test('an error keeps the dialog open and allows another try @ui-delete-confirmation', async ({
    page,
  }) => {
    let fail = true;
    await page.route('**/api/collections/*', async (route) => {
      if (route.request().method() === 'DELETE' && fail) {
        await route.fulfill({
          status: 500,
          json: {
            type: '/api/errors/500',
            title: 'An error occurred',
            status: 500,
            detail: 'Disk is on fire',
            description: 'Disk is on fire',
          },
        });
      } else {
        await route.continue();
      }
    });
    await openCollectionDialog(page);
    const dialog = page.getByTestId('confirm-dialog');

    await page.getByTestId('confirm-dialog-confirm').click();
    await expect(page.getByTestId('confirm-dialog-error')).toContainText('Disk is on fire');
    await expect(dialog).toBeVisible();

    // The error belongs to that attempt, not to the next dialog.
    await page.getByTestId('confirm-dialog-cancel').click();
    await expect(dialog).toBeHidden();
    await openMenu(page);
    await page.getByTestId('delete-collection-btn').click();
    await expect(dialog).toBeVisible();
    await expect(page.getByTestId('confirm-dialog-error')).toHaveCount(0);

    fail = false;
    await page.getByTestId('confirm-dialog-confirm').click();
    await expect(page).toHaveURL(/\/collections$/);
  });

  test('counts nested contents and still deletes when counting fails @ui-delete-confirmation', async ({
    page,
  }) => {
    const rootId = await create('/api/collections', { title: 'Root' });
    const childId = await create('/api/collections', {
      title: 'Child',
      parent: `/api/collections/${rootId}`,
    });
    const grandchildId = await create('/api/collections', {
      title: 'Grandchild',
      parent: `/api/collections/${childId}`,
    });
    for (const collectionId of [rootId, grandchildId, grandchildId]) {
      await create('/api/items', {
        name: 'Item',
        collection: `/api/collections/${collectionId}`,
      });
    }
    const message = page.getByTestId('confirm-dialog-message');

    await page.goto(`/collections/${rootId}`);
    await openMenu(page);
    await page.getByTestId('delete-collection-btn').click();
    await expect(message).toContainText('2 subcollections and 3 items');

    await page.goto(`/collections/${childId}`);
    await openMenu(page);
    await page.getByTestId('delete-collection-btn').click();
    await expect(message).toContainText('1 subcollection and 2 items');

    await page.route('**/delete-impact', (route) => route.fulfill({ status: 500, json: {} }));
    await page.goto(`/collections/${rootId}`);
    await openMenu(page);
    await page.getByTestId('delete-collection-btn').click();
    await expect(message).toContainText('could not be counted');
    await expect(message).toContainText('Everything inside it');
    await page.getByTestId('confirm-dialog-confirm').click();
    await expect(page).toHaveURL(/\/collections$/);
    expect((await client.get(`/api/collections/${grandchildId}`)).status()).toBe(404);
  });

  test('every delete button asks first @ui-delete-confirmation', async ({ page }) => {
    test.setTimeout(180_000);
    const deletes = recordRequests(page, 'DELETE');
    const dialog = page.getByTestId('confirm-dialog');

    /** Opens the dialog, cancels it, opens it again and confirms. */
    async function expectConfirmation(
      url: string,
      button: string,
      name: string,
      apiPath: string,
      menu?: string
    ): Promise<void> {
      await test.step(`${button} on ${url}`, async () => {
        deletes.length = 0;
        const clickDelete = async () => {
          if (menu) await page.getByTestId(menu).click();
          await page.getByTestId(button).first().click();
        };
        await page.goto(url);
        await clickDelete();
        await expect(dialog).toBeVisible();
        await expect(dialog).toContainText(name);
        await expect(page.getByTestId('confirm-dialog-cancel')).toBeFocused();
        await page.getByTestId('confirm-dialog-cancel').click();
        await expect(dialog).toBeHidden();
        expect(deletes).toEqual([]);

        await clickDelete();
        await page.getByTestId('confirm-dialog-confirm').click();
        await expect(dialog).toBeHidden();
        expect(deletes).toEqual([apiPath]);
      });
    }

    const png = createTestPng(400, 400);
    const colId = await create('/api/collections', { title: 'Games' });
    const itemId = await create('/api/items', {
      name: 'Zelda',
      collection: `/api/collections/${colId}`,
    });
    const loan = { item: `/api/items/${itemId}`, lentAt: '2026-01-15T10:00:00+00:00' };
    const activeLoanId = await create('/api/loans', { ...loan, lentTo: 'Charlie' });
    await expectConfirmation(
      '/loans',
      'delete-loan-btn',
      'Charlie',
      `/api/loans/${activeLoanId}`,
      'loan-menu'
    );
    const returnedLoanId = await create('/api/loans', { ...loan, lentTo: 'Dora' });
    const returned = await client.patch(`/api/loans/${returnedLoanId}`, {
      returnedAt: '2026-02-01T12:00:00+00:00',
    });
    expect(returned.status()).toBe(200);
    await expectConfirmation(
      '/loans',
      'delete-loan-btn',
      'Dora',
      `/api/loans/${returnedLoanId}`,
      'loan-menu'
    );

    await expectConfirmation(
      `/items/${itemId}`,
      'delete-item-btn',
      'Zelda',
      `/api/items/${itemId}`,
      'item-menu'
    );
    await expectConfirmation(
      `/collections/${colId}`,
      'delete-collection-btn',
      'Games',
      `/api/collections/${colId}`,
      'collection-menu'
    );

    const wishlistId = await create('/api/wishlists', { name: 'Wantlist' });
    const wishId = await create('/api/wishes', {
      name: 'Rare LP',
      wishlist: `/api/wishlists/${wishlistId}`,
    });
    const wishlistUrl = `/wishlists/${wishlistId}`;
    await expectConfirmation(
      wishlistUrl,
      'delete-wish-btn',
      'Rare LP',
      `/api/wishes/${wishId}`,
      'wish-menu'
    );
    await expectConfirmation(
      wishlistUrl,
      'delete-wishlist-btn',
      'Wantlist',
      `/api/wishlists/${wishlistId}`,
      'wishlist-menu'
    );

    const albumId = await create('/api/albums', { title: 'Shelfies' });
    const photoId = await create('/api/photos', {
      title: 'Top Shelf',
      album: `/api/albums/${albumId}`,
    });
    const albumUrl = `/albums/${albumId}`;
    await expectConfirmation(
      albumUrl,
      'delete-photo-btn',
      'Top Shelf',
      `/api/photos/${photoId}`,
      'photo-menu'
    );
    await expectConfirmation(
      albumUrl,
      'delete-album-btn',
      'Shelfies',
      `/api/albums/${albumId}`,
      'album-menu'
    );

    const tagId = await create('/api/tags', { label: 'Retro' });
    await expectConfirmation(
      `/tags/${tagId}`,
      'delete-tag-btn',
      'Retro',
      `/api/tags/${tagId}`,
      'tag-menu'
    );
    await create('/api/tags', { label: 'Unused' });
    await expectConfirmation(
      '/tags',
      'delete-unused-tags-btn',
      '1 unused tag',
      '/api/tags/unused',
      'tags-menu'
    );
    const categoryId = await create('/api/tag_categories', { label: 'Genre', color: '3366ff' });
    await expectConfirmation(
      '/tag-categories',
      `delete-tag-category-${categoryId}`,
      'Genre',
      `/api/tag_categories/${categoryId}`,
      'tag-category-menu'
    );

    const templateId = await create('/api/templates', { name: 'Book Template' });
    await expectConfirmation(
      '/templates',
      `delete-template-${templateId}`,
      'Book Template',
      `/api/templates/${templateId}`,
      'template-menu'
    );
    const choiceListId = await create('/api/choice_lists', { name: 'Condition', choices: ['A'] });
    await expectConfirmation(
      '/choice-lists',
      `delete-choice-list-${choiceListId}`,
      'Condition',
      `/api/choice_lists/${choiceListId}`,
      'choice-list-menu'
    );

    const listedInventoryId = await seedInventory(userId, 'Spring Audit');
    await expectConfirmation(
      '/inventories',
      'delete-inventory-btn',
      'Spring Audit',
      `/api/inventories/${listedInventoryId}`,
      'inventory-menu'
    );
    const openInventoryId = await seedInventory(userId, 'Autumn Audit');
    await expectConfirmation(
      `/inventories/${openInventoryId}`,
      'delete-inventory-btn',
      'Autumn Audit',
      `/api/inventories/${openInventoryId}`,
      'inventory-menu'
    );

    const searchId = await create('/api/advanced-searches', { name: 'Sci-fi', blocks: [] });
    await expectConfirmation(
      `/advanced-item-search/${searchId}`,
      'delete-saved-search-btn',
      'Sci-fi',
      `/api/advanced-searches/${searchId}`
    );
    const scraperId = await create('/api/scrapers', {
      name: 'Book scraper',
      type: 'item',
      contentType: 'html',
    });
    await expectConfirmation(
      '/scrapers',
      'delete-scraper-btn',
      'Book scraper',
      `/api/scrapers/${scraperId}`,
      'scraper-menu'
    );

    const bob = await seedUser({ username: 'bob' });
    await page.goto('/admin/users');
    const bobRow = page.getByRole('row').filter({ hasText: 'bob@example.com' });
    deletes.length = 0;
    const bobMenu = bobRow.getByTestId('user-menu');
    await bobMenu.click();
    await bobRow.getByTestId('delete-user-btn').click();
    await expect(dialog).toContainText('bob');
    await page.getByTestId('confirm-dialog-cancel').click();
    await expect(dialog).toBeHidden();
    expect(deletes).toEqual([]);
    await bobMenu.click();
    await bobRow.getByTestId('delete-user-btn').click();
    await page.getByTestId('confirm-dialog-confirm').click();
    await expect(bobRow).toHaveCount(0);
    expect(deletes).toEqual([`/api/admin/users/${bob.id}`]);

    const image = { name: 'image.png', mimeType: 'image/png', buffer: png };
    await page.goto('/profile');
    await page.getByTestId('profile-avatar-input').setInputFiles(image);
    await expect(page.getByTestId('profile-avatar-img')).toBeVisible();
    await expectConfirmation('/profile', 'profile-avatar-delete', 'avatar', '/api/me/avatar');
    await expect(page.getByTestId('profile-avatar-img')).toHaveCount(0);

    await page.goto('/admin/configuration');
    await page.getByTestId('admin-config-logo-input').setInputFiles(image);
    await expect(page.getByTestId('admin-config-logo-img')).toBeVisible();
    await expectConfirmation(
      '/admin/configuration',
      'admin-config-logo-delete',
      'logo',
      '/api/admin/configuration/logo'
    );
    await expect(page.getByTestId('admin-config-logo-img')).toHaveCount(0);
  });

  test('replacing an existing SSH deploy key asks first @ui-delete-confirmation', async ({
    page,
  }) => {
    const posts = recordRequests(page, 'POST');
    const keyRequests = () => posts.filter((url) => url.endsWith('/ssh-key')).length;
    const dialog = page.getByTestId('confirm-dialog');
    const generate = page.getByTestId('gh-generate-ssh-btn');
    const publicKey = page.getByTestId('gh-ssh-public-key');

    await page.goto('/tools/github-pages');
    await page.getByLabel('SSH key').check();
    // Nothing can be lost the first time, so no question.
    await generate.click();
    await expect(publicKey).toHaveValue(/^ssh-ed25519 /);
    await expect(dialog).toBeHidden();
    expect(keyRequests()).toBe(1);
    const firstKey = await publicKey.inputValue();

    await expect(generate).toBeEnabled();
    await generate.click();
    await expect(dialog).toBeVisible();
    await page.getByTestId('confirm-dialog-cancel').click();
    await expect(dialog).toBeHidden();
    expect(keyRequests()).toBe(1);
    await expect(publicKey).toHaveValue(firstKey);

    await generate.click();
    await page.getByTestId('confirm-dialog-confirm').click();
    await expect(dialog).toBeHidden();
    expect(keyRequests()).toBe(2);
    await expect(publicKey).not.toHaveValue(firstKey);
  });
});
