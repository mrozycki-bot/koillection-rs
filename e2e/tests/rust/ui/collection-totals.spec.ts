import { test, expect, Page, Route } from '@playwright/test';
import { resetDatabase, seedUser, closePool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has the same features, but other markup, and it filters in the browser.
test.describe('@ui-collection-totals Counters, price totals and the name filter', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  async function logIn(page: Page) {
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  }

  const addCollection = (title: string, parent?: string, extra = {}) =>
    create('/api/collections', { title, parent, visibility: 'public', ...extra });
  const addItem = (name: string, collection: string, visibility = 'public') =>
    create('/api/items', { name, collection, visibility });
  const addPrice = (item: string, label: string, value: string, currency: string) =>
    create('/api/data', { item, type: 'price', label, value, currency, visibility: 'public' });

  const field = (page: Page) => page.getByRole('searchbox', { name: 'Filter by name' });
  const counters = (page: Page) => page.getByTestId('collection-counters').locator('span');
  const cards = (page: Page) => page.locator('.rounds b, .items b, .entity-card .card-title');
  const deleteRow = async (page: Page, name: string) => {
    await page.getByRole('button', { name: `Actions for ${name}`, exact: true }).click();
    await page.locator('.menu-list').getByRole('button', { name: 'Delete' }).click();
  };
  const noMatch = (page: Page) => page.getByTestId('name-filter-empty');

  /** "Main" with two items, and "Shelf" below it with an own subcollection and two items. */
  async function addMain(extra = {}) {
    const main = await addCollection('Main', undefined, extra);
    const shelf = await addCollection('Shelf', main);
    const box = await addCollection('Box', shelf);
    const items = [
      await addItem('Éclair', main),
      await addItem('Dune', main),
      await addItem('Emma', shelf),
      await addItem('Secret', box, 'private'),
    ];
    await addPrice(items[0], 'Paid', '0.10', 'EUR');
    await addPrice(items[2], 'Paid', '0.20', 'EUR');
    await addPrice(items[1], 'Paid', '1234.5', 'USD');
    await addPrice(items[3], 'Worth', '9', 'EUR');
    return { main, shelf, box, items };
  }

  test('headers, cards and totals count nested entries @ui-collection-totals', async ({ page }) => {
    const { main, shelf, box } = await addMain();
    await logIn(page);
    await expect(counters(page)).toHaveText(['1 collection', '2 subcollections', '4 items']);
    await expect(page.getByTestId(`collection-card-${main}`)).toContainText('4 items');

    await page.goto(`/collections/${main}`);
    await expect(counters(page)).toHaveText(['4 items', '2 subcollections']);
    await expect(page.getByTestId(`collection-card-${shelf}`)).toContainText('2 items');
    const totals = page.getByTestId('price-totals');
    await expect(totals.locator('.total-label')).toHaveText(['Paid', 'Worth']);
    await expect(totals.locator('.total-value')).toHaveText(['€0.30 + $1,234.50', '€9.00']);

    await page.goto(`/collections/${shelf}`);
    await expect(counters(page)).toHaveText(['2 items', '1 subcollection']);
    await expect(page.getByTestId(`collection-card-${box}`)).toContainText('1 item');
    await client.patch('/api/me', { locale: 'fr' });
    await page.goto(`/collections/${box}`);
    await expect(counters(page)).toHaveText(['1 objet', '0 sous-collection']);
  });

  test('visitors see only what they may count @ui-collection-totals', async ({ page }) => {
    const { main } = await addMain();
    await page.goto('/user/alice');
    await expect(counters(page)).toHaveText(['3 collections', '3 items']);
    await expect(page.getByTestId('shared-collection-card')).toContainText('3 items');
    await page.goto(`/user/alice/collections/${main}`);
    await expect(counters(page)).toHaveText(['3 items', '2 subcollections']);
    await expect(page.getByTestId('shared-collection-card').filter({ hasText: 'Shelf' })).toContainText('1 item');
    await expect(page.getByRole('heading', { name: 'Items', exact: true })).toBeVisible();
    await expect(page.getByTestId('price-totals').locator('.total')).toHaveText([/^Paid\s*€0\.30 \+ \$1,234\.50$/]);

    await client.patch(`/api/collections/${main}`, { childrenDisplayConfiguration: { showNumberOfItems: false } });
    await page.reload();
    await expect(page.getByTestId('shared-collection-card').filter({ hasText: 'Shelf' })).toHaveText('Shelf');
  });

  test('tables have the numbers, and they are fresh after a change @ui-collection-totals', async ({ page }) => {
    const list = { displayMode: 'list' };
    const { main, shelf, items } = await addMain({
      itemsDisplayConfiguration: list,
      childrenDisplayConfiguration: list,
    });
    await logIn(page);
    await page.goto(`/collections/${main}`);
    const heads = (id: string) => page.getByTestId(id).locator('th:not(.im)');
    await expect(heads('collections-list')).toHaveText(['Name', 'Items', 'Subcollections', 'Visibility', 'Actions']);
    await expect(heads('items-list')).toHaveText(['Name', 'Actions']);
    await expect(page.getByTestId(`collection-row-${shelf}`).locator('td:not(.im)')).toHaveText([
      'Shelf', '2', '1', 'Public', 'Actions for Shelf',
    ]);

    await deleteRow(page, 'Dune');
    await page.getByTestId('confirm-dialog').getByRole('button', { name: 'Delete' }).click();
    await expect(page.getByTestId(`item-row-${items[1]}`)).toHaveCount(0);
    await expect(counters(page)).toHaveText(['3 items', '2 subcollections']);
    await expect(page.getByTestId('price-totals').locator('.total-value').first()).toHaveText('€0.30');
    await deleteRow(page, 'Shelf');
    await page.getByTestId('confirm-dialog').getByRole('button', { name: 'Delete' }).click();
    await expect(counters(page)).toHaveText(['1 item', '0 subcollections']);
    await expect(page.getByTestId('price-totals').locator('.total-value')).toHaveText(['€0.10']);
  });

  test('the switches hide the numbers on cards @ui-collection-totals', async ({ page }) => {
    const { main, shelf } = await addMain({ childrenDisplayConfiguration: { showNumberOfItems: false } });
    await logIn(page);
    await page.goto(`/collections/${main}`);
    await expect(page.getByTestId(`collection-card-${shelf}`)).toHaveText(/^Shelf$/);
  });

  test('the filter finds entries that are not loaded yet @ui-collection-totals', async ({ page }) => {
    const main = await addCollection('Main', undefined, {
      itemsDisplayConfiguration: { displayMode: 'list', columns: ['Number'], sortingDirection: 'DESC' },
    });
    const ids = await insertMany('koi_item', alice.id, 450, (i) => ({
      name: numbered(i < 230 ? 'Book' : 'Card', i),
      collection_id: main,
    }));
    await insertMany('koi_datum', alice.id, 450, (i) => ({
      item_id: ids[i], type: 'number', label: 'Number', value: String(1000 + i),
      visibility: 'public', final_visibility: 'public',
    }));
    await logIn(page);
    await page.goto(`/collections/${main}`);
    await expect(page.getByTestId('items-shown')).toHaveText('Showing 200 of 450');
    const requests: string[] = [];
    page.on('request', (r) => {
      if (/\/items\?/.test(r.url())) requests.push(new URL(r.url()).searchParams.get('name') ?? '');
    });

    await field(page).pressSequentially('BOOK');
    await expect(page.getByTestId('items-shown')).toHaveText('Showing 200 of 230');
    expect(requests).toEqual(['BOOK']);
    await expect(field(page)).toBeFocused();
    const rows = page.getByTestId('items-list').locator('tbody tr');
    await expect(rows.first().locator('.nm')).toHaveText('Book 229');
    await page.getByTestId('items-load-more').click();
    await expect(rows).toHaveCount(230);
    await expect(rows.last().locator('td').nth(2)).toHaveText('1000');

    await field(page).fill('book 000');
    await expect(rows).toHaveCount(1);
    await expect(page.getByTestId('items-shown')).toHaveCount(0);
    await field(page).fill('');
    await expect(page.getByTestId('items-shown')).toHaveText('Showing 200 of 450');
    await expect(field(page)).toBeFocused();
  });

  test('the filter covers items and subcollections @ui-collection-totals', async ({ page }) => {
    const { main } = await addMain();
    await addCollection('Écrin', main);
    await addItem('50% off_', main);
    await logIn(page);
    for (const path of [`/collections/${main}`, `/user/alice/collections/${main}`]) {
      await page.goto(path);
      await expect(cards(page)).toHaveCount(5);
      const all = await cards(page).allTextContents();
      for (const text of ['EC', 'éc']) {
        await field(page).fill(text);
        await expect(cards(page)).toHaveText(['Écrin', 'Éclair']);
      }
      await field(page).fill('%');
      await expect(cards(page)).toHaveText(['50% off_']);
      await expect(page.getByRole('heading', { name: /^Sub-?collections$/ })).toHaveCount(0);
      await field(page).fill('shelf');
      await expect(cards(page)).toHaveText(['Shelf']);
      await expect(page.getByRole('heading', { name: 'Items', exact: true })).toHaveCount(0);
      // Entries inside of subcollections are not searched
      await field(page).fill('emma');
      await expect(noMatch(page)).toBeVisible();
      await expect(page.getByTestId('collection-items-empty')).toHaveCount(0);
      await expect(field(page)).toBeFocused();
      await field(page).fill('');
      await expect(cards(page)).toHaveText(all);
      await expect(noMatch(page)).toHaveCount(0);
    }
  });

  test('root collections are filtered, also for visitors @ui-collection-totals', async ({ page }) => {
    await addMain();
    await logIn(page);
    await expect(cards(page)).toHaveText(['Main']);
    // Nothing to choose from yet
    await expect(field(page)).toHaveCount(0);
    await addCollection('Écrin');
    for (const path of ['/collections', '/user/alice']) {
      await page.goto(path);
      await expect(cards(page)).toHaveCount(2);
      await field(page).fill('ecr');
      await expect(cards(page)).toHaveText(['Écrin']);
      await field(page).fill('shelf');
      await expect(noMatch(page)).toBeVisible();
      await field(page).fill('');
      await expect(cards(page)).toHaveCount(2);
    }
  });

  test('a late answer does not replace a newer one @ui-collection-totals', async ({ page }) => {
    const { main } = await addMain();
    await logIn(page);
    await page.goto(`/collections/${main}`);
    let release = () => {};
    const released = new Promise<void>((resolve) => (release = resolve));
    const late = /\/items\?.*name=dune/;
    await page.route(late, async (route: Route) => {
      const response = await route.fetch();
      await released;
      await route.fulfill({ response }).catch(() => {});
    });
    const asked = page.waitForRequest(late);
    await field(page).fill('dune');
    await asked;
    await field(page).fill('eclair');
    await expect(cards(page)).toHaveText(['Éclair']);
    const answered = page.waitForResponse(late);
    release();
    await answered;
    // Time for a wrong update
    await page.waitForTimeout(300);
    await expect(cards(page)).toHaveText(['Éclair']);
  });

  test('the filter stays after an entry was deleted, but not on another page @ui-collection-totals', async ({ page }) => {
    const list = { displayMode: 'list' };
    const { main, shelf } = await addMain({ itemsDisplayConfiguration: list });
    await addItem('Dune 2', main);
    await addItem('Other', shelf);
    await logIn(page);
    await page.goto(`/collections/${main}`);
    await field(page).fill('dune');
    const rows = page.getByTestId('items-list').locator('tbody tr');
    await expect(rows).toHaveCount(2);
    await deleteRow(page, 'Dune');
    await page.getByTestId('confirm-dialog').getByRole('button', { name: 'Delete' }).click();
    await expect(rows).toHaveCount(1);
    await expect(rows).toContainText('Dune 2');
    await expect(field(page)).toHaveValue('dune');

    await field(page).fill('shelf');
    await cards(page).getByText('Shelf').click();
    await expect(page.getByTestId('collection-title')).toHaveText('Shelf');
    await expect(field(page)).toHaveValue('');
    await expect(cards(page)).toHaveText(['Box', 'Emma', 'Other']);
  });
});
