import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has another page for its search.
test.describe('@ui-search The search page', () => {
  let client: ApiClient;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const collection = await create('/api/collections', { title: 'Harbour books' });
    await create('/api/items', { name: 'Harbour lights', collection });
    const other = await create('/api/items', { name: 'Coastline', collection });
    await create('/api/data', { item: other, type: 'text', label: 'Place', value: 'Harbour' });
    await create('/api/tags', { label: 'harbour' });
    await create('/api/wishlists', { name: 'Harbour trip' });
    await create('/api/albums', { title: 'Harbour photos' });
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  async function search(page: Page, term: string) {
    await page.getByTestId('search-term-input').fill(term);
    await page.getByTestId('search-submit').click();
  }
  const kinds = (page: Page) => page.getByRole('group', { name: 'Show', exact: true });

  test('results are shown by kind, and one kind can be chosen @ui-search', async ({ page }) => {
    await page.goto('/search');
    await search(page, 'harbour');
    const names = ['Everything', 'Items 1', 'Collections 1', 'Tags 1', 'Wishlists 1', 'Albums 1'];
    await expect(kinds(page).getByRole('button')).toHaveText(names);
    const sections = page.getByTestId('search-results').locator('section');
    await expect(sections).toHaveCount(5);
    await expect(page.getByTestId('search-albums').getByRole('link')).toHaveText('Harbour photos');

    await kinds(page).getByRole('button', { name: 'Tags 1' }).click();
    await expect(sections).toHaveCount(1);
    await expect(page.getByTestId('search-tags')).toContainText('harbour');

    await search(page, 'coast');
    await expect(kinds(page).getByRole('button')).toHaveText(['Everything', 'Items 1']);
    await expect(page.getByTestId('search-items')).toContainText('Coastline');

    await search(page, 'nothing');
    await expect(page.getByTestId('search-results')).toContainText('Nothing found for “nothing”');
    await page.getByTestId('search-results').getByRole('link', { name: 'Advanced search' }).click();
    await expect(page.getByTestId('advanced-search-page')).toBeVisible();
  });

  test('the page starts with the settings of the user @ui-search', async ({ page }) => {
    const inFields = page.getByTestId('search-in-data-checkbox');
    await page.goto('/search?term=harbour');
    await expect(inFields).not.toBeChecked();
    await expect(page.getByTestId('items-grid')).toContainText('Harbour lights');
    await expect(page.getByTestId('items-grid')).not.toContainText('Coastline');

    await getPool().query(
      `UPDATE koi_user SET search_in_data_by_default_enabled = true, search_results_display_mode = 'list'`
    );
    await page.goto('/search?term=harbour');
    await expect(inFields).toBeChecked();
    const list = page.getByTestId('items-list');
    await expect(list).toContainText('Harbour lights');
    await expect(list).toContainText('Coastline');

    await inFields.uncheck();
    await search(page, 'harbour');
    await expect(list).not.toContainText('Coastline');
    await page.getByRole('button', { name: 'Grid', exact: true }).click();
    await expect(page.getByTestId('items-grid')).toBeVisible();
  });
});
