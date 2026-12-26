import { test, expect, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserFeatures,
  closePool,
  getPool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { insertMany } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other pages, without the first columns in the grid and without marks for loans.
test.describe('@ui-collection-pages Pages of collections', () => {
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

  /** A collection with a private item with fields and a loan, and one with a picture. */
  async function addRecords(items = {}) {
    const root = await create('/api/collections', {
      title: 'Records',
      visibility: 'public',
      itemsDisplayConfiguration: { columns: ['Rating', 'Artist', 'Year'], ...items },
    });
    const lent = await create('/api/items', {
      name: 'Slow Weather',
      quantity: 2,
      collection: root,
      visibility: 'private',
    });
    for (const [label, type, value] of [
      ['Rating', 'rating', '7'],
      ['Artist', 'text', 'Nine Bridges'],
      ['Year', 'number', '1961'],
    ]) {
      await create('/api/data', { item: lent, label, type, value, visibility: 'public' });
    }
    await create('/api/loans', { item: lent, lentTo: 'Bob', lentAt: '2026-01-15T10:00:00+00:00' });
    const [pictured] = await insertMany('koi_item', alice.id, 1, () => ({
      name: 'Glasshouse',
      collection_id: root,
      image: 'uploads/missing.png',
    }));
    return { root, lent, pictured };
  }

  const card = (page: Page, id: string) => page.getByTestId(`item-card-${id}`);
  const showNames = (names: boolean) =>
    getPool().query('UPDATE koi_user SET display_items_name_in_grid_view = $1', [names]);

  test('a card shows two columns and marks @ui-collection-pages', async ({ page }) => {
    const { root, lent, pictured } = await addRecords({ showItemQuantities: true });
    await showNames(true);
    await page.goto(`/collections/${root}`);
    const details = card(page, lent).locator('small');
    await expect(details.getByRole('img', { name: '7 of 10' })).toBeVisible();
    await expect(details).toContainText('Nine Bridges');
    await expect(details).not.toContainText('1961');
    await expect(details).toContainText('Lent');
    await expect(details).toContainText('Private');
    await expect(details).toContainText('2 copies');
    await expect(card(page, pictured)).toHaveText('Glasshouse');

    await client.patch(`/api/collections/${root}`, {
      itemsDisplayConfiguration: { columns: [], showItemQuantities: false, showVisibility: false },
    });
    await setUserFeatures('alice', ['loans'], false);
    await page.reload();
    await expect(card(page, lent)).toHaveText('Slow Weather');
  });

  test('the setting for names in grids is obeyed @ui-collection-pages', async ({ page }) => {
    const { root, lent, pictured } = await addRecords();
    const name = (id: string) => card(page, id).locator('b');
    const isVisible = (id: string) => name(id).evaluate((e) => e.getBoundingClientRect().width > 1);
    await showNames(false);
    await page.goto(`/collections/${root}`);
    await expect(name(pictured)).toHaveClass('sr');
    expect(await isVisible(pictured)).toBe(false);
    await expect(page.getByRole('link', { name: 'Glasshouse' })).toHaveCount(1);
    // Without a picture, only the name tells which item it is
    expect(await isVisible(lent)).toBe(true);

    await showNames(true);
    await page.reload();
    await expect(name(pictured)).not.toHaveClass('sr');
    expect(await isVisible(pictured)).toBe(true);
  });

  test('switching between grid and list is saved @ui-collection-pages', async ({ page }) => {
    const { root, lent } = await addRecords({ label: 'Vinyl' });
    await page.goto(`/collections/${root}`);
    const modes = page.getByRole('group', { name: 'Show Vinyl as' });
    await expect(modes.getByRole('button', { name: 'Grid' })).toHaveAttribute('aria-pressed', 'true');
    const saved = page.waitForRequest((r) => r.method() === 'PATCH');
    await modes.getByRole('button', { name: 'List' }).click();
    await expect(page.getByTestId(`item-row-${lent}`)).toContainText('Nine Bridges');
    expect((await saved).postDataJSON()).toEqual({
      itemsDisplayConfiguration: { displayMode: 'list' },
    });
    await page.reload();
    await expect(page.getByTestId('items-list')).toBeVisible();

    // An error brings the old mode back
    await page.route(`**/api/collections/${root}`, (route) =>
      route.request().method() === 'PATCH'
        ? route.fulfill({
            status: 500,
            json: {
              type: '/api/errors/500',
              title: 'An error occurred',
              status: 500,
              detail: 'Disk is on fire',
              description: 'Disk is on fire',
            },
          })
        : route.continue()
    );
    await modes.getByRole('button', { name: 'Grid' }).click();
    await expect(page.getByText('Disk is on fire')).toBeVisible();
    await expect(page.getByTestId('items-list')).toBeVisible();
  });

  test('items can be sorted by one of their fields @ui-collection-pages', async ({ page }) => {
    const { root } = await addRecords();
    await page.goto(`/collections/${root}`);
    await page.getByTestId('collection-display-config-btn').click();
    const form = page.getByTestId('collection-display-config-form');
    await form.getByLabel('Sort by').selectOption({ label: 'Year' });
    await form.getByLabel('Order').selectOption({ label: 'Descending' });
    await form.getByRole('button', { name: 'Save display' }).click();
    await expect(form).toBeHidden();
    const res = await client.get(`/api/collections/${root}`, 'application/json');
    expect((await res.json()).itemsDisplayConfiguration).toMatchObject({
      sortingProperty: 'Year',
      sortingType: 'number',
      sortingDirection: 'DESC',
      columns: ['Rating', 'Artist', 'Year'],
    });
    await expect(page.getByTestId('items-grid').locator('b').first()).toHaveText('Slow Weather');
  });

  test('a field can be chosen for sorting before the fields are loaded @ui-collection-pages', async ({
    page,
  }) => {
    const { root } = await addRecords();
    let answer = () => {};
    const released = new Promise<void>((resolve) => (answer = resolve));
    for (const list of ['**/api/advanced-searches/datum-labels*', '**/available-columns*']) {
      await page.route(list, async (route) => {
        await released;
        await route.continue();
      });
    }
    await page.goto(`/collections/${root}`);
    await page.getByTestId('collection-display-config-btn').click();
    const form = page.getByTestId('collection-display-config-form');
    await form.getByLabel('Sort by').selectOption({ label: 'Year' });
    answer();
    await form.getByRole('button', { name: 'Save display' }).click();
    await expect(form).toBeHidden();
    const res = await client.get(`/api/collections/${root}`, 'application/json');
    expect((await res.json()).itemsDisplayConfiguration).toMatchObject({
      sortingProperty: 'Year',
      sortingType: 'number',
    });
  });

  test('an empty collection offers what to do next @ui-collection-pages', async ({ page }) => {
    await expect(page.getByTestId('collections-empty')).toBeVisible();
    const root = await create('/api/collections', { title: 'Records' });
    await page.goto(`/collections/${root}`);
    const empty = page.getByTestId('collection-items-empty');
    await expect(empty.getByRole('link', { name: 'Import from CSV' })).toBeVisible();
    await empty.getByRole('link', { name: 'Add subcollection' }).click();
    await expect(page).toHaveURL(`/collections/add?parent=${root}`);
    await page.goBack();
    await empty.getByRole('link', { name: 'Add item' }).click();
    await expect(page).toHaveURL(`/collections/${root}/items/add`);
  });
});
