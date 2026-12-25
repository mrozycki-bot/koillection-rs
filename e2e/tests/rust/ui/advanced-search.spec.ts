import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

const EXECUTE = '/api/advanced-searches/execute';

// These use the page of the web app of koillection-rs.
test.describe('@ui-advanced-search Form of the advanced search', () => {
  let client: ApiClient;
  let collection: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Books' });
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  /** Adds an item with one field. */
  async function addItem(name: string, type: string, label: string, value: string) {
    const item = await create('/api/items', { name, collection });
    await create('/api/data', { item, type, label, value });
  }

  /** Saves a search with one condition and returns its id. */
  async function saveSearch(filter: Record<string, string>): Promise<string> {
    const res = await client.post('/api/advanced-searches', {
      name: 'Saved',
      blocks: [{ filters: [filter] }],
    });
    expect(res.ok(), await res.text()).toBe(true);
    return (await res.json()).id;
  }

  const savedFilter = async (id: string) =>
    (await (await client.get(`/api/advanced-searches/${id}`)).json()).blocks[0].filters[0];

  /** A list of the first condition: what it searches in, the field, the operator, the value. */
  const select = (page: Page, index: number) =>
    page.locator('.search-filter-row').first().locator('select').nth(index);
  const results = (page: Page) =>
    page.getByTestId('advanced-search-results').locator('.entity-card-title');

  /** Presses "Search" and returns the value of the first condition that was sent. */
  async function search(page: Page): Promise<string> {
    const [request] = await Promise.all([
      page.waitForRequest((r) => r.url().endsWith(EXECUTE)),
      page.getByTestId('advanced-search-run-btn').click(),
    ]);
    return request.postDataJSON().blocks[0].filters[0].value;
  }

  /** Presses "Save & Search" and waits until the search is stored. */
  async function save(page: Page) {
    await page.getByTestId('advanced-search-save-btn').click();
    await expect(page.getByText('Saved search "Saved".')).toBeVisible();
  }

  test('a checkbox condition searches for what it shows @ui-advanced-search', async ({ page }) => {
    await addItem('Dune', 'checkbox', 'Signed', '1');
    await addItem('Solaris', 'checkbox', 'Signed', '0');
    await page.goto('/advanced-item-search');
    await select(page, 0).selectOption('datum');
    await expect(select(page, 3)).toHaveValue('0');
    expect(await search(page)).toBe('0');
    await expect(results(page)).toHaveText(['Solaris']);

    await select(page, 3).selectOption({ label: 'Checked' });
    expect(await search(page)).toBe('1');
    await expect(results(page)).toHaveText(['Dune']);
  });

  test('a saved checkbox condition without a value means unchecked @ui-advanced-search', async ({
    page,
  }) => {
    await addItem('Dune', 'checkbox', 'Signed', '1');
    await addItem('Solaris', 'checkbox', 'Signed', '0');
    const id = await saveSearch({
      type: 'datum',
      datumLabel: 'Signed',
      datumType: 'checkbox',
      operator: 'equal',
      value: '',
    });
    await page.goto(`/advanced-item-search/${id}`);
    await expect(select(page, 3)).toHaveValue('0');
    await expect(results(page)).toHaveText(['Solaris']);
    await save(page);
    expect((await savedFilter(id)).value).toBe('0');
  });

  test('a country is chosen by name @ui-advanced-search', async ({ page }) => {
    await addItem('Dune', 'country', 'Printed in', 'FR');
    await addItem('Solaris', 'country', 'Printed in', 'PL');
    await page.goto('/advanced-item-search');
    await select(page, 0).selectOption('datum');
    await expect(select(page, 3)).toHaveValue('');
    await select(page, 3).selectOption({ label: '🇵🇱 Poland' });
    expect(await search(page)).toBe('PL');
    await expect(results(page)).toHaveText(['Solaris']);
  });

  test('a saved unknown country is kept @ui-advanced-search', async ({ page }) => {
    await addItem('Dune', 'country', 'Printed in', 'FR');
    const id = await saveSearch({
      type: 'datum',
      datumLabel: 'Printed in',
      datumType: 'country',
      operator: 'not-equal',
      value: 'QX',
    });
    await page.goto(`/advanced-item-search/${id}`);
    await expect(select(page, 3)).toHaveValue('QX');
    await expect(select(page, 3).locator('option:checked')).toHaveText('QX');
    await expect(results(page)).toHaveText(['Dune']);
    await save(page);
    expect(await savedFilter(id)).toMatchObject({ operator: 'not-equal', value: 'QX' });
  });
});
