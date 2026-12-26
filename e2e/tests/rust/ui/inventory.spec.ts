import { test, expect, Page, Route } from '@playwright/test';
import { resetDatabase, seedUser, closePool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has another page, which saves in one request.
test.describe('@ui-inventory Checking off an inventory', () => {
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

  /** An inventory of a collection with these items. */
  async function createInventory(names: string[]): Promise<string> {
    const collection = await create('/api/collections', { title: 'Records' });
    await insertMany('koi_item', alice.id, names.length, (n) => ({
      name: names[n],
      collection_id: collection,
    }));
    return create('/api/inventories', { name: 'Spring', collectionIds: [collection] });
  }

  async function checkedItems(inventory: string): Promise<string[]> {
    const { content } = await (await client.get(`/api/inventories/${inventory}`)).json();
    return content[0].items
      .filter((item: { checked: boolean }) => item.checked)
      .map((item: { name: string }) => item.name);
  }

  const box = (page: Page, name: string) => page.getByRole('checkbox', { name });

  test('late answers do not bring back an older state @ui-inventory', async ({ page }) => {
    const inventory = await createInventory(['Folk', 'Jazz', 'Rock']);
    await page.goto(`/inventories/${inventory}`);
    // The first answer comes only after the others had time to arrive
    let answers = 0;
    await page.route('**/check', async (route: Route) => {
      const isFirst = ++answers === 1;
      const response = await route.fetch();
      if (isFirst) await new Promise((resolve) => setTimeout(resolve, 700));
      await route.fulfill({ response });
    });
    await box(page, 'Folk').check();
    await box(page, 'Jazz').check();
    await box(page, 'Rock').check();
    await expect.poll(() => checkedItems(inventory)).toEqual(['Folk', 'Jazz', 'Rock']);
    await page.waitForTimeout(1000);
    for (const name of ['Folk', 'Jazz', 'Rock']) await expect(box(page, name)).toBeChecked();
    await expect(page.getByTestId('inventory-progress')).toContainText('3 / 3');
  });

  test('the last of two quick changes counts @ui-inventory', async ({ page }) => {
    const inventory = await createInventory(['Folk', 'Jazz']);
    await page.goto(`/inventories/${inventory}`);
    // The first request reaches the server after the time that the second one would need
    let requests = 0;
    await page.route('**/check', async (route: Route) => {
      if (++requests === 1) await new Promise((resolve) => setTimeout(resolve, 700));
      await route.continue();
    });
    await box(page, 'Folk').click();
    await expect(box(page, 'Folk')).toBeChecked();
    await box(page, 'Folk').click();
    await box(page, 'Jazz').check();
    await expect.poll(() => checkedItems(inventory)).toEqual(['Jazz']);
    await expect(box(page, 'Folk')).not.toBeChecked();
    await page.reload();
    await expect(box(page, 'Jazz')).toBeChecked();
    await expect(box(page, 'Folk')).not.toBeChecked();
  });

  test('a check that was not saved is taken back @ui-inventory', async ({ page }) => {
    const inventory = await createInventory(['Folk', 'Jazz']);
    await page.goto(`/inventories/${inventory}`);
    await page.route('**/check', (route: Route) =>
      route.fulfill({ status: 500 })
    );
    await box(page, 'Folk').click();
    await expect(page.getByText('Request failed with status 500')).toBeVisible();
    await expect(box(page, 'Folk')).not.toBeChecked();
    await page.unroute('**/check');
    await box(page, 'Jazz').check();
    await expect(page.getByText('Request failed with status 500')).toHaveCount(0);
    await expect.poll(() => checkedItems(inventory)).toEqual(['Jazz']);
  });
});
