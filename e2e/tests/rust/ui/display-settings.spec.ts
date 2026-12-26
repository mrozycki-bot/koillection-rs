import { test, expect, Locator, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP shows the same, but its pages have other forms and markup.
test.describe('@ui-display-settings Lists follow their display settings', () => {
  let client: ApiClient;
  let logIn: () => Promise<void>;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    logIn = async () => {
      const app = createAdapter(page);
      await app.login(alice.username, alice.password);
      await app.expectLoggedIn();
    };
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  async function addItems() {
    const collection = await create('/api/collections', { title: 'Books', visibility: 'public' });
    for (const [name, value] of [
      ['Dune', '412'],
      ['Emma', '474'],
    ]) {
      const item = await create('/api/items', { name, collection, quantity: 3 });
      await create('/api/data', { item, type: 'number', label: 'Pages', value });
    }
  }

  const heads = (table: Locator) => table.locator('th:not(.im)');
  const form = (page: Page) => page.getByTestId('advanced-search-form');
  const mode = (page: Page, name: 'Grid' | 'List') =>
    page.getByTestId('advanced-search-results').getByRole('button', { name, exact: true });

  /** Changes the columns in their dialog. */
  async function changeColumns(page: Page, change: (dialog: Locator) => Promise<void>) {
    await page.getByTestId('advanced-search-columns-btn').click();
    const dialog = page.getByTestId('advanced-search-columns');
    await change(dialog);
    await dialog.getByRole('button', { name: 'Use columns' }).click();
    await expect(dialog).toBeHidden();
  }

  async function savedSearch(id: string) {
    const res = await client.get(`/api/advanced-searches/${id}`, 'application/json');
    expect(res.status()).toBe(200);
    return (await res.json()).displayConfiguration;
  }

  /** Presses "Save and search" and waits until the search is stored. */
  async function save(page: Page) {
    const stored = page.waitForResponse(
      (res) =>
        ['POST', 'PUT'].includes(res.request().method()) &&
        res.url().includes('/api/advanced-searches') &&
        !res.url().includes('/execute')
    );
    await page.getByTestId('advanced-search-save-btn').click();
    await stored;
    await expect(page.getByText('Saved search "Long".')).toBeVisible();
  }

  test('results of an advanced search are shown as chosen @ui-display-settings', async ({
    page,
  }) => {
    await addItems();
    await logIn();
    await page.goto('/advanced-item-search');
    await page.getByTestId('advanced-search-run-btn').click();
    await expect(mode(page, 'Grid')).toHaveAttribute('aria-pressed', 'true');
    await mode(page, 'List').click();
    await changeColumns(page, async (dialog) => {
      await dialog.getByLabel('Pages', { exact: true }).check();
      await dialog.getByLabel('Visibility').uncheck();
    });
    const table = page.getByTestId('items-list');
    await expect(heads(table)).toHaveText(['Name', 'Pages', 'Actions']);
    await expect(table.locator('tbody tr').first().locator('td:not(.im)').nth(1)).toHaveText('412');

    await page.getByTestId('advanced-search-name-input').fill('Long');
    await save(page);
    await expect(page).toHaveURL(/advanced-item-search\/.+/);
    const id = page.url().split('/').pop()!;
    expect(await savedSearch(id)).toMatchObject({
      displayMode: 'list',
      columns: ['Pages'],
      showVisibility: false,
      showActions: true,
    });

    await page.reload();
    await expect(heads(table)).toHaveText(['Name', 'Pages', 'Actions']);
    await expect(mode(page, 'List')).toHaveAttribute('aria-pressed', 'true');
    await changeColumns(page, (dialog) =>
      expect(dialog.getByLabel('Pages', { exact: true })).toBeChecked()
    );

    await table.getByRole('button', { name: 'Actions for Dune' }).click();
    await table.locator('.menu-list').getByRole('button', { name: 'Delete' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Delete', exact: true }).click();
    await expect(table.locator('tbody tr')).toHaveCount(1);
    await expect(table).toContainText('Emma');
  });

  test('saving a search keeps settings that the form did not change @ui-display-settings', async ({
    page,
  }) => {
    await addItems();
    const stored = {
      displayMode: 'list',
      columns: ['Gone', 'Pages'],
      showActions: false,
      showItemQuantities: true,
      sortingProperty: 'Pages',
      sortingDirection: 'DESC',
    };
    const id = await create('/api/advanced-searches', {
      name: 'Long',
      blocks: [{ filters: [{ type: 'name', operator: 'contains', value: '' }] }],
      displayConfiguration: stored,
    });
    await logIn();
    await page.goto(`/advanced-item-search/${id}`);
    const table = page.getByTestId('items-list');
    await expect(heads(table)).toHaveText(['Name', 'Gone', 'Pages', 'Quantity']);
    await save(page);
    expect(await savedSearch(id)).toMatchObject(stored);

    // A second change is compared with what was stored by the first one
    await changeColumns(page, (dialog) => dialog.getByLabel('Actions').check());
    await save(page);
    expect(await savedSearch(id)).toMatchObject({ ...stored, showActions: true });
    await changeColumns(page, (dialog) => dialog.getByLabel('Actions').uncheck());
    await save(page);
    expect(await savedSearch(id)).toMatchObject(stored);
  });

  test('a search from an older version has no settings yet @ui-display-settings', async ({
    page,
  }) => {
    await addItems();
    const id = await create('/api/advanced-searches', {
      name: 'Long',
      blocks: [{ filters: [{ type: 'name', operator: 'contains', value: '' }] }],
    });
    await getPool().query('UPDATE koi_search SET display_configuration_id = NULL');
    await logIn();
    await page.goto(`/advanced-item-search/${id}`);
    await expect(page.getByTestId('items-grid')).toContainText('Dune');
    await mode(page, 'List').click();
    await save(page);
    await expect(page.getByTestId('items-list')).toContainText('Dune');
    expect(await savedSearch(id)).toMatchObject({ displayMode: 'list', showVisibility: true });
  });

  test('the table of a tag has only images and names @ui-display-settings', async ({ page }) => {
    const tag = await create('/api/tags', { label: 'Classic' });
    await addItems();
    await getPool().query('INSERT INTO koi_item_tag (item_id, tag_id) SELECT id, $1 FROM koi_item', [
      tag,
    ]);
    await getPool().query(
      "UPDATE koi_item SET image_small_thumbnail = 'uploads/dune.png' WHERE name = 'Dune'"
    );
    await getPool().query(
      `UPDATE koi_display_configuration SET display_mode = 'list', show_visibility = TRUE,
         show_item_quantities = TRUE, columns = '["Pages"]'
       WHERE id = (SELECT items_display_configuration_id FROM koi_tag)`
    );
    await logIn();
    await page.goto(`/tags/${tag}`);
    const table = page.getByTestId('tag-items-list');
    await expect(heads(table)).toHaveText(['Name']);
    await expect(table.locator('tbody td')).toHaveText(['', 'Dune', '', 'Emma']);
    await expect(table.locator('img')).toHaveCount(1);
    await expect(table.locator('img')).toHaveAttribute('src', '/uploads/dune.png');
  });

  test('public pages show the chosen headings and no other names @ui-display-settings', async ({
    page,
  }) => {
    const root = await create('/api/collections', {
      title: 'Books',
      visibility: 'public',
      childrenDisplayConfiguration: {
        label: 'Shelves',
        sortingProperty: 'Secret A',
        columns: ['Secret B'],
      },
      itemsDisplayConfiguration: {
        label: 'Novels',
        sortingProperty: 'Secret C',
        columns: ['Secret D'],
      },
    });
    await create('/api/collections', { title: 'Attic', visibility: 'public', parent: root });
    const item = await create('/api/items', { name: 'Dune', collection: root, visibility: 'public' });
    for (const label of ['Secret A', 'Secret B', 'Secret C', 'Secret D', 'Secret E']) {
      await create('/api/data', { item, type: 'text', label, value: 'x', visibility: 'private' });
    }
    const tag = await create('/api/tags', { label: 'Classic', visibility: 'public' });
    const tags = { tags: [`/api/tags/${tag}`] };
    expect((await client.patch(`/api/items/${item}`, tags)).status()).toBe(200);

    const answers: string[] = [];
    page.on('response', async (res) => {
      if (res.url().includes('/api/shared/')) answers.push(await res.text());
    });
    const start = page.locator('h1');
    const sections = page.locator('h2');
    await page.goto('/user/alice');
    await expect(start).toHaveText('Collections of alice');
    await page.goto(`/user/alice/tags/${tag}`);
    await expect(sections).toHaveText(['Items']);

    await getPool().query(
      `UPDATE koi_display_configuration SET label = 'Library', sorting_property = 'Secret E'
       WHERE id = (SELECT collections_display_configuration_id FROM koi_user)`
    );
    await getPool().query(
      `UPDATE koi_display_configuration SET label = 'Must read', sorting_property = 'Secret E'
       WHERE id = (SELECT items_display_configuration_id FROM koi_tag)`
    );
    await page.goto('/user/alice');
    await expect(start).toHaveText('Library');
    await page.goto(`/user/alice/tags/${tag}`);
    await expect(sections).toHaveText(['Must read']);
    await page.goto(`/user/alice/collections/${root}`);
    await expect(sections).toHaveText(['Shelves', 'Novels']);

    for (const list of ['wishlists', 'albums']) {
      await page.goto(`/user/alice/${list}`);
      const name = list === 'wishlists' ? 'Wishlists' : 'Albums';
      await expect(start).toHaveText(name);
      await getPool().query(
        `UPDATE koi_display_configuration SET label = 'My ${list}', sorting_property = 'Secret E'
         WHERE id = (SELECT ${list}_display_configuration_id FROM koi_user)`
      );
      await page.goto(`/user/alice/${list}`);
      await expect(start).toHaveText(`My ${list}`);
    }

    await expect.poll(() => answers.join('\n')).toContain('Shelves');
    expect(answers.join('\n')).not.toContain('Secret');
  });
});
