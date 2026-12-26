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
    await expect(page.getByTestId('inventory-progress')).toHaveText('3 of 3 items checked');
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

  test('many quick checks all reach the database @ui-inventory', async ({ page }) => {
    const names = Array.from({ length: 40 }, (_, n) => `Entry ${String(n).padStart(2, '0')}`);
    const inventory = await createInventory(names);
    await page.goto(`/inventories/${inventory}`);
    const boxes = page.getByTestId('inventory-item-checkbox');
    await expect(boxes).toHaveCount(40);
    // Faster than any finger, in one go
    await boxes.evaluateAll((all) => all.forEach((one) => (one as HTMLInputElement).click()));
    await expect(page.getByTestId('inventory-progress')).toHaveText('40 of 40 items checked');
    await expect.poll(() => checkedItems(inventory)).toEqual(names);
  });

  test('collections open and close, and rows can be filtered @ui-inventory', async ({ page }) => {
    const records = await create('/api/collections', { title: 'Records' });
    const singles = await create('/api/collections', {
      title: 'Singles',
      parent: `/api/collections/${records}`,
    });
    for (const [collection_id, names] of [
      [records, ['Folk', 'Jazz']],
      [singles, ['Éclair', 'Rock']],
    ] as const) {
      await insertMany('koi_item', alice.id, names.length, (n) => ({
        name: names[n],
        collection_id,
      }));
    }
    const inventory = await create('/api/inventories', {
      name: 'Spring',
      collectionIds: [records, singles],
    });
    await page.goto(`/inventories/${inventory}`);
    const boxes = page.getByTestId('inventory-item-checkbox');
    await expect(boxes).toHaveCount(4);
    const head = page.getByRole('button', { name: /^Singles/ });
    await expect(head).toHaveAttribute('aria-expanded', 'true');
    await head.click();
    await expect(head).toHaveAttribute('aria-expanded', 'false');
    await expect(boxes).toHaveCount(2);

    // A match is visible, also in a closed collection
    await page.getByPlaceholder('Filter by name').fill('ecl');
    await expect(boxes).toHaveCount(1);
    await box(page, 'Éclair').check();
    await expect(page.getByTestId('inventory-progress')).toHaveText('1 of 4 items checked');
    await page.getByPlaceholder('Filter by name').fill('nothing');
    await expect(page.getByTestId('name-filter-empty')).toBeVisible();
    await page.getByPlaceholder('Filter by name').fill('');
    await expect(boxes).toHaveCount(2);
    await head.click();

    await page.getByTestId('inventory-hide-checked').check();
    await expect(boxes).toHaveCount(3);
    await expect(box(page, 'Éclair')).toHaveCount(0);
    // With the keyboard, the next row gets the focus of the one that disappears
    await box(page, 'Folk').focus();
    await page.keyboard.press('Space');
    await expect(boxes).toHaveCount(2);
    await expect(box(page, 'Jazz')).toBeFocused();
    // Only this page hides them
    await page.reload();
    await expect(boxes).toHaveCount(4);
  });

  test('a new inventory checks the chosen collections @ui-inventory', async ({ page }) => {
    const records = await create('/api/collections', { title: 'Records' });
    await create('/api/collections', { title: 'Singles', parent: `/api/collections/${records}` });
    await create('/api/collections', { title: 'Books' });
    await page.goto('/inventories');
    await page.getByTestId('add-inventory-btn').click();
    const all = page.getByTestId('inventory-select-all');
    await expect(all).toBeChecked();
    for (const name of ['Records', 'Singles', 'Books']) await expect(box(page, name)).toBeChecked();
    await all.uncheck();
    await page.getByTestId('inventory-name-input').fill('Autumn');
    await page.getByTestId('inventory-submit').click();
    await expect(page.getByTestId('inventory-form-error')).toHaveText(
      'Choose at least one collection.'
    );

    // What is below a collection follows it
    await box(page, 'Records').check();
    await expect(box(page, 'Singles')).toBeChecked();
    await expect(box(page, 'Books')).not.toBeChecked();
    await page.getByTestId('inventory-submit').click();
    await expect(page.getByTestId('inventory-name')).toHaveText('Autumn');
    await expect(page.getByTestId('inventory-collection-node')).toHaveCount(2);
    await expect(page.getByTestId('inventory-detail')).not.toContainText('Books');
  });
});
