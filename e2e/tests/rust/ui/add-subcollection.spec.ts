import { test, expect, Page, Route } from '@playwright/test';
import { resetDatabase, seedUser, closePool, uuidv7 } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-add-subcollection New collections start with the parent from the address', () => {
  let client: ApiClient;
  let secret: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(user.username, user.password);
    secret = await createCollection(client, 'Secret', 'private', 'list');
    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();
  });

  /** Returns the id. */
  async function createCollection(
    owner: ApiClient,
    title: string,
    visibility: string,
    displayMode = 'grid'
  ): Promise<string> {
    const res = await owner.post('/api/collections', {
      title,
      visibility,
      itemsDisplayConfiguration: { displayMode },
    });
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  async function read(path: string, owner = client) {
    const res = await owner.get(path, 'application/json');
    expect(res.status()).toBe(200);
    return res.json();
  }

  const parentSelect = (page: Page) => page.getByTestId('collection-parent-select');

  async function expectForm(page: Page, parent: string, visibility: string, displayMode: string) {
    await expect(parentSelect(page)).toHaveValue(parent);
    await expect(page.getByTestId('collection-visibility-select')).toHaveValue(visibility);
    await expect(page.getByTestId('collection-display-mode-select')).toHaveValue(displayMode);
  }

  async function save(page: Page) {
    await page.getByTestId('collection-title-input').fill('New');
    await page.getByTestId('collection-submit').click();
    await expect(page.getByTestId('collection-title')).toHaveText('New');
    return read(`/api/collections/${new URL(page.url()).pathname.split('/').pop()}`);
  }

  const childOfSecret = () => ({
    parent: `/api/collections/${secret}`,
    visibility: 'private',
    finalVisibility: 'private',
    itemsDisplayConfiguration: { displayMode: 'list' },
  });
  const rootCollection = {
    parent: null,
    visibility: 'public',
    itemsDisplayConfiguration: { displayMode: 'grid' },
  };

  test('the button on a collection creates a child of it @ui-add-subcollection', async ({
    page,
  }) => {
    await page.goto(`/collections/${secret}`);
    await page.getByTestId('collection-menu').click();
    await page.getByTestId('add-subcollection-btn').click();
    await expect(page).toHaveURL(`/collections/add?parent=${secret}`);
    await expectForm(page, secret, 'private', 'list');
    expect(await save(page)).toMatchObject(childOfSecret());
  });

  test('the address can be opened directly @ui-add-subcollection', async ({ page }) => {
    await page.goto(`/collections/add?parent=${secret}`);
    await expectForm(page, secret, 'private', 'list');
    expect(await save(page)).toMatchObject(childOfSecret());
  });

  test('a new root collection has no parent @ui-add-subcollection', async ({ page }) => {
    await page.goto('/collections/add');
    await expectForm(page, '', 'public', 'grid');
    expect(await save(page)).toMatchObject(rootCollection);
  });

  test('another parent in the address reloads the form @ui-add-subcollection', async ({ page }) => {
    const internal = await createCollection(client, 'Internal', 'internal');
    const openInApp = (url: string) =>
      page.evaluate((target) => {
        history.pushState(null, '', target);
        dispatchEvent(new PopStateEvent('popstate'));
      }, url);

    await page.goto(`/collections/add?parent=${secret}`);
    await expectForm(page, secret, 'private', 'list');
    await openInApp(`/collections/add?parent=${internal}`);
    await expectForm(page, internal, 'internal', 'grid');
    await openInApp('/collections/add');
    await expectForm(page, '', 'public', 'grid');
  });

  test('unknown and foreign parents are ignored @ui-add-subcollection', async ({
    page,
    request,
  }) => {
    const bob = await seedUser({ username: 'bob' });
    const bobsClient = new ApiClient(request);
    await bobsClient.authenticate(bob.username, bob.password);
    const foreign = await createCollection(bobsClient, 'Of Bob', 'internal', 'list');

    const expectIgnored = async (parent: string) => {
      await page.goto(`/collections/add?parent=${encodeURIComponent(parent)}`);
      await expectForm(page, '', 'public', 'grid');
      await expect(
        parentSelect(page).locator('option').filter({ hasText: /Current value|Of Bob/ })
      ).toHaveCount(0);
      expect(await save(page), parent).toMatchObject(rootCollection);
    };
    for (const parent of ['', uuidv7(), 'nonsense', '../items', foreign]) {
      await expectIgnored(parent);
    }

    // Also when the API lets the user read the collection of someone else
    const json = await read(`/api/collections/${foreign}`, bobsClient);
    await page.route(`**/api/collections/${foreign}`, (route) => route.fulfill({ json }));
    await expectIgnored(foreign);
  });

  test('the form opens only once the parent is loaded @ui-add-subcollection', async ({ page }) => {
    const url = `**/api/collections/${secret}`;
    for (const fail of [
      (route: Route) => route.fulfill({ status: 500, json: {} }),
      (route: Route) => route.abort(),
    ]) {
      await page.route(url, fail);
      await page.goto(`/collections/add?parent=${secret}`);
      await expect(page.getByTestId('form-load-error')).toBeVisible();
      await expect(page.getByTestId('collection-form')).toHaveCount(0);

      await page.unroute(url);
      await page.getByTestId('form-load-retry').click();
      await expectForm(page, secret, 'private', 'list');
    }
  });

  test('the visibility follows the parent until the user chooses one @ui-add-subcollection', async ({
    page,
  }) => {
    const internal = await createCollection(client, 'Internal', 'internal');
    await page.goto('/collections/add');
    await parentSelect(page).selectOption(secret);
    // Only the parent from the address sets the display mode, as in Legacy PHP
    await expectForm(page, secret, 'private', 'grid');
    await parentSelect(page).selectOption(internal);
    await expectForm(page, internal, 'internal', 'grid');
    await parentSelect(page).selectOption('');
    await expectForm(page, '', 'public', 'grid');

    await page.getByTestId('collection-visibility-select').selectOption('internal');
    await parentSelect(page).selectOption(secret);
    await expectForm(page, secret, 'internal', 'grid');
  });

  test('editing ignores the parent and keeps the visibility @ui-add-subcollection', async ({
    page,
  }) => {
    const open = await createCollection(client, 'Open', 'public');
    await page.goto(`/collections/${open}/edit?parent=${secret}`);
    await expectForm(page, '', 'public', 'grid');
    await parentSelect(page).selectOption(secret);
    await expectForm(page, secret, 'public', 'grid');
  });
});
