import { test, expect, Locator, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserFeatures,
  closePool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has neither the panel nor keys for the table, and other markup.
test.describe('@ui-entry-table Items as a table with a side panel', () => {
  let alice: SeededUser;
  let client: ApiClient;
  let root: string;
  let items: string[];

  const WIDE = { width: 1360, height: 800 };

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    root = await create('/api/collections', {
      title: 'Records',
      visibility: 'public',
      itemsDisplayConfiguration: {
        displayMode: 'list',
        columns: ['Artist', 'Year', 'Paid'],
        showItemQuantities: true,
      },
    });
    items = await insertMany('koi_item', alice.id, 3, (i) => ({
      name: ['Coastline', 'Fernsong', 'Glasshouse'][i],
      collection_id: root,
      quantity: [1, 5, 2][i],
      final_visibility: i === 1 ? 'private' : 'public',
    }));
    for (const [i, artist, year, paid] of [
      [0, 'Moss Atlas', '2013', '12'],
      [1, 'Ada Vale', '961', '9'],
      [2, 'Kestrel', '1965', '100'],
    ] as const) {
      const field = { item: items[i], visibility: 'public' };
      await create('/api/data', { ...field, label: 'Artist', type: 'text', value: artist });
      await create('/api/data', { ...field, label: 'Year', type: 'number', value: year });
      await create('/api/data', { ...field, label: 'Paid', type: 'price', value: paid, currency: 'EUR' });
    }
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  const table = (page: Page) => page.getByTestId('items-list');
  const row = (page: Page, i: number) => page.getByTestId(`item-row-${items[i]}`);
  const names = (page: Page) => table(page).locator('tbody .nm > a');
  const heading = (page: Page, name: string) =>
    table(page).locator('th').filter({ has: page.getByRole('button', { name }) });
  const panel = (page: Page) => page.getByTestId('item-panel');

  /** Counts the requests for the details of items. */
  function recordDetails(page: Page) {
    const ids: string[] = [];
    page.on('request', (r) => {
      const id = /\/api\/items\/([^/]+)\/data/.exec(r.url())?.[1];
      if (id) ids.push(id);
    });
    return ids;
  }

  test('headings sort for this visit only @ui-entry-table', async ({ page }) => {
    await page.goto(`/collections/${root}`);
    await expect(heading(page, 'Name')).toHaveAttribute('aria-sort', 'ascending');
    await expect(names(page)).toHaveText(['Coastline', 'Fernsong', 'Glasshouse']);
    const requests: string[] = [];
    page.on('request', (r) => {
      if (/\/(items|children)\?/.test(r.url())) requests.push(new URL(r.url()).pathname);
    });

    await heading(page, 'Year').getByRole('button').click();
    await expect(names(page)).toHaveText(['Fernsong', 'Glasshouse', 'Coastline']);
    await expect(heading(page, 'Year')).toHaveAttribute('aria-sort', 'ascending');
    await expect(heading(page, 'Name')).not.toHaveAttribute('aria-sort');
    await heading(page, 'Year').getByRole('button').click();
    await expect(names(page)).toHaveText(['Coastline', 'Glasshouse', 'Fernsong']);
    await expect(heading(page, 'Year')).toHaveAttribute('aria-sort', 'descending');
    await heading(page, 'Quantity').getByRole('button').click();
    await expect(names(page)).toHaveText(['Coastline', 'Glasshouse', 'Fernsong']);
    await expect(heading(page, 'Quantity')).toHaveAttribute('aria-sort', 'ascending');
    // The subcollections stay as they are
    expect(requests).toEqual(Array(3).fill(`/api/collections/${root}/items`));

    const res = await client.get(`/api/collections/${root}`, 'application/json');
    expect((await res.json()).itemsDisplayConfiguration).toMatchObject({
      sortingProperty: null,
      sortingDirection: 'ASC',
    });
    await page.reload();
    await expect(names(page)).toHaveText(['Coastline', 'Fernsong', 'Glasshouse']);
  });

  test('further pages have the order of the heading @ui-entry-table', async ({ page }) => {
    const big = await create('/api/collections', {
      title: 'Many',
      itemsDisplayConfiguration: { displayMode: 'list' },
    });
    await insertMany('koi_item', alice.id, 250, (i) => ({
      name: numbered('Entry', i),
      collection_id: big,
    }));
    await page.goto(`/collections/${big}`);
    await heading(page, 'Name').getByRole('button').click();
    await expect(names(page).first()).toHaveText('Entry 249');
    await page.getByTestId('items-load-more').click();
    await expect(names(page)).toHaveCount(250);
    await expect(names(page).last()).toHaveText('Entry 000');
  });

  test('numbers and prices are aligned at the right @ui-entry-table', async ({ page }) => {
    await page.goto(`/collections/${root}`);
    const right = (cell: Locator) => cell.evaluate((e) => getComputedStyle(e).textAlign);
    for (const [cell, align] of [['Moss Atlas', 'left'], ['2013', 'right'], ['€12.00', 'right']]) {
      const found = row(page, 0).getByRole('cell', { name: cell, exact: true });
      expect(await right(found), cell).toMatch(align === 'left' ? /left|start/ : /right/);
    }
  });

  test('a click selects a row and shows it in the panel @ui-entry-table', async ({ page }) => {
    const tag = await create('/api/tags', { label: 'folk' });
    await client.patch(`/api/items/${items[1]}`, { tags: [`/api/tags/${tag}`] });
    await page.setViewportSize(WIDE);
    await page.goto(`/collections/${root}`);
    await expect(row(page, 0)).toHaveAttribute('aria-selected', 'true');
    await expect(panel(page).getByRole('heading')).toHaveText('Coastline');

    await row(page, 1).getByText('Ada Vale').click();
    await expect(page).toHaveURL(`/collections/${root}`);
    await expect(row(page, 0)).toHaveAttribute('aria-selected', 'false');
    await expect(row(page, 1)).toHaveAttribute('aria-selected', 'true');
    await expect(panel(page).getByRole('heading')).toHaveText('Fernsong');
    await expect(panel(page).getByTestId('datum-list')).toContainText('€9.00');
    await expect(panel(page).getByRole('link', { name: 'folk' })).toBeVisible();
    await expect(panel(page).getByRole('button', { name: 'Lend' })).toBeVisible();
    await panel(page).getByRole('link', { name: 'Edit' }).click();
    await expect(page).toHaveURL(`/items/${items[1]}/edit`);
    await page.goBack();

    await setUserFeatures('alice', ['loans', 'tags'], false);
    await page.reload();
    await row(page, 1).getByText('Ada Vale').click();
    await expect(panel(page).getByTestId('datum-list')).toContainText('€9.00');
    await expect(panel(page).getByRole('button', { name: 'Lend' })).toHaveCount(0);
    await expect(panel(page).getByRole('link', { name: 'folk' })).toHaveCount(0);

    // The name is a link, as everywhere
    await row(page, 2).getByRole('link', { name: 'Glasshouse' }).click();
    await expect(page).toHaveURL(`/items/${items[2]}`);
  });

  test('keys choose and open rows @ui-entry-table', async ({ page }) => {
    await page.setViewportSize(WIDE);
    const loaded = recordDetails(page);
    await page.goto(`/collections/${root}`);
    await expect(panel(page).getByTestId('datum-list')).toContainText('Moss Atlas');
    const selected = table(page).locator('tr[aria-selected="true"] .nm > a');

    // Only the row where the user stops is loaded
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    await expect(selected).toHaveText('Glasshouse');
    await expect(panel(page).getByTestId('datum-list')).toContainText('Kestrel');
    expect(loaded).toEqual([items[0], items[2]]);
    await page.keyboard.press('ArrowUp');
    await expect(selected).toHaveText('Fernsong');

    // Fields, menus and dialogs need the keys themselves
    await page.getByTestId('name-filter').focus();
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('/');
    await expect(page.getByTestId('name-filter')).toHaveValue('/');
    await page.getByTestId('name-filter').fill('');
    await page.getByTestId('collection-menu').click();
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Escape');
    await page.getByTestId('collection-display-config-btn').click();
    await page.keyboard.press('ArrowDown');
    await page.getByRole('button', { name: 'Cancel' }).click();
    await expect(selected).toHaveText('Fernsong');

    await page.locator('h1').click();
    await page.keyboard.press('/');
    await expect(page.getByTestId('topbar-search-input')).toBeFocused();
    await expect(page.getByTestId('topbar-search-input')).toHaveValue('');
    await page.locator('h1').click();
    await page.keyboard.press('Enter');
    await expect(page).toHaveURL(`/items/${items[1]}`);
  });

  test('a late answer does not replace the selected item @ui-entry-table', async ({ page }) => {
    await page.setViewportSize(WIDE);
    let release = () => {};
    const released = new Promise<void>((resolve) => (release = resolve));
    const late = `**/api/items/${items[1]}/data*`;
    await page.route(late, async (route) => {
      const response = await route.fetch();
      await released;
      await route.fulfill({ response }).catch(() => {});
    });
    await page.goto(`/collections/${root}`);
    const asked = page.waitForRequest(late);
    await row(page, 1).getByText('Ada Vale').click();
    await asked;
    await row(page, 2).getByText('Kestrel').click();
    await expect(panel(page).getByTestId('datum-list')).toContainText('Kestrel');
    const answered = page.waitForResponse(late);
    release();
    await answered;
    // Time for a wrong update
    await page.waitForTimeout(300);
    await expect(panel(page).getByTestId('datum-list')).toContainText('Kestrel');
  });

  test('without room for the panel a row opens the item @ui-entry-table', async ({ page }) => {
    await page.setViewportSize({ width: 1319, height: 800 });
    const loaded = recordDetails(page);
    await page.goto(`/collections/${root}`);
    await expect(row(page, 1)).not.toHaveAttribute('aria-selected');
    await expect(panel(page)).toHaveCount(0);
    expect(loaded).toEqual([]);
    await row(page, 1).getByText('Ada Vale').click();
    await expect(page).toHaveURL(`/items/${items[1]}`);
  });

  test('actions are in a menu that is never cut off @ui-entry-table', async ({ page }) => {
    await page.goto(`/collections/${root}`);
    await row(page, 2).getByRole('button', { name: 'Actions for Glasshouse' }).click();
    const entries = row(page, 2).locator('.menu-list > :is(a, button)');
    await expect(entries).toHaveText(['Open', 'Edit', 'Lend', 'Delete']);
    for (const entry of await entries.all()) await expect(entry).toBeInViewport({ ratio: 1 });
    await entries.getByText('Delete').click();
    await expect(page.getByTestId('confirm-dialog')).toContainText('Glasshouse');
    await page.getByTestId('confirm-dialog-cancel').click();
    await row(page, 2).getByRole('button', { name: 'Actions for Glasshouse' }).click();
    await entries.getByText('Edit').click();
    await expect(page).toHaveURL(`/items/${items[2]}/edit`);
  });

  test('a phone shows the picture, the name and two columns @ui-entry-table', async ({ page }) => {
    await client.patch(`/api/items/${items[0]}`, {
      name: 'Complete Recordings of the Harbour Street Ensemble '.repeat(4),
    });
    await page.setViewportSize({ width: 360, height: 760 });
    await page.goto(`/collections/${root}`);
    await expect(row(page, 1).locator('.im')).toBeVisible();
    await expect(row(page, 1).getByText('Ada Vale')).toBeVisible();
    await expect(row(page, 1).getByText('961')).toBeVisible();
    await expect(row(page, 1).getByText('€9.00')).toBeHidden();
    await expect(heading(page, 'Name')).toBeHidden();
    const width = await page.locator('html').evaluate((html) => html.scrollWidth);
    expect(width).toBe(360);
    // A long name has at most three lines
    const link = names(page).first();
    const [height, line] = await link.evaluate((a) => [
      a.getBoundingClientRect().height,
      parseFloat(getComputedStyle(a).lineHeight),
    ]);
    expect(height).toBeLessThanOrEqual(line * 3 + 1);
    await row(page, 1).getByText('Ada Vale').click();
    await expect(page).toHaveURL(`/items/${items[1]}`);
  });

  test('visitors have neither marks nor actions nor a panel @ui-entry-table', async ({ page }) => {
    await client.post('/api/loans', {
      item: `/api/items/${items[0]}`,
      lentTo: 'Bob',
      lentAt: '2026-01-15T10:00:00+00:00',
    });
    await page.setViewportSize(WIDE);
    await page.goto(`/collections/${root}`);
    await expect(row(page, 0).getByText('Lent')).toBeVisible();
    await expect(row(page, 1).getByText('Private')).toBeAttached();

    await page.goto(`/user/alice/collections/${root}`);
    await expect(row(page, 0).locator('td').nth(1)).toHaveText('Coastline');
    await expect(row(page, 0).getByRole('button')).toHaveCount(0);
    await expect(table(page).locator('th button')).toHaveCount(0);
    await expect(panel(page)).toHaveCount(0);
    await row(page, 0).getByText('Moss Atlas').click();
    await expect(page).toHaveURL(`/user/alice/items/${items[0]}`);
  });
});
