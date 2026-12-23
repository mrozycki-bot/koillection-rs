import { test, expect, Page, Route } from '@playwright/test';
import { resetDatabase, seedUser, setUserFeatures, closePool, getPool } from '../../fixtures/db';
import { insertMany, insertRows, numbered } from '../../fixtures/bulk';
import { ApiClient } from '../../fixtures/api-client';
import { createAdapter } from '../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP renders its lists on the server and has no "Load more".
if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-long-lists Every entry of a long list can be reached', () => {
    let userId: string;
    let client: ApiClient;

    test.beforeEach(async ({ page, request }) => {
      await resetDatabase();
      const user = await seedUser({ username: 'alice', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
      userId = user.id;
      client = new ApiClient(request);
      await client.authenticate(user.username, user.password);
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
    });

    const add = (table: string, from: number, count: number, column: string, extra = {}) =>
      insertMany(table, userId, count, (i) => ({ [column]: numbered('Entry', from + i), ...extra }));
    const addOne = async (table: string, column: string) =>
      (await insertMany(table, userId, 1, () => ({ [column]: 'Parent' })))[0];
    const entries = (page: Page) => page.getByText(/^Entry \d{3}$/);
    const numbers = (from: number, to: number) =>
      Array.from({ length: to - from }, (_, i) => numbered('Entry', from + i));

    const fail = (route: Route) =>
      route.fulfill({
        status: 500,
        json: {
          type: '/api/errors/500',
          title: 'An error occurred',
          status: 500,
          detail: 'Disk is on fire',
          description: 'Disk is on fire',
        },
      });

    /** Holds back requests until `release` is called. */
    function hold() {
      let release = () => {};
      const released = new Promise<void>((resolve) => (release = resolve));
      const handler = async (route: Route) => {
        const response = await route.fetch();
        await released;
        // The page may have given up on the request
        await route.fulfill({ response }).catch(() => {});
      };
      return { handler, release: () => release() };
    }

    type Add = (from: number, count: number) => Promise<unknown>;
    /** Name in the test ids, and a function that prepares the list and returns its path. */
    const lists: [string, string, () => Promise<[string, Add]>][] = [
      [
        'root collections',
        'collections',
        async () => ['/collections', (from, n) => add('koi_collection', from, n, 'title')],
      ],
      [
        'subcollections',
        'subcollections',
        async () => {
          const parent_id = await addOne('koi_collection', 'title');
          return [
            `/collections/${parent_id}`,
            (from, n) => add('koi_collection', from, n, 'title', { parent_id }),
          ];
        },
      ],
      [
        'items of a collection',
        'items',
        async () => {
          const collection_id = await addOne('koi_collection', 'title');
          return [
            `/collections/${collection_id}`,
            (from, n) => add('koi_item', from, n, 'name', { collection_id }),
          ];
        },
      ],
      [
        'items of a tag',
        'items',
        async () => {
          const collection_id = await addOne('koi_collection', 'title');
          const tag_id = await addOne('koi_tag', 'label');
          return [
            `/tags/${tag_id}`,
            async (from, n) => {
              const items = await add('koi_item', from, n, 'name', { collection_id });
              await insertRows('koi_item_tag', items.map((item_id) => ({ item_id, tag_id })));
            },
          ];
        },
      ],
      [
        'root wishlists',
        'wishlists',
        async () => ['/wishlists', (from, n) => add('koi_wishlist', from, n, 'name')],
      ],
      [
        'sub-wishlists',
        'sub-wishlists',
        async () => {
          const parent_id = await addOne('koi_wishlist', 'name');
          return [
            `/wishlists/${parent_id}`,
            (from, n) => add('koi_wishlist', from, n, 'name', { parent_id }),
          ];
        },
      ],
      [
        'root albums',
        'albums',
        async () => ['/albums', (from, n) => add('koi_album', from, n, 'title')],
      ],
      [
        'sub-albums',
        'sub-albums',
        async () => {
          const parent_id = await addOne('koi_album', 'title');
          return [
            `/albums/${parent_id}`,
            (from, n) => add('koi_album', from, n, 'title', { parent_id }),
          ];
        },
      ],
      [
        'photos',
        'photos',
        async () => {
          const album_id = await addOne('koi_album', 'title');
          return [
            `/albums/${album_id}`,
            (from, n) => add('koi_photo', from, n, 'title', { album_id }),
          ];
        },
      ],
    ];

    for (const [title, name, prepare] of lists) {
      test(`"Load more" for ${title} @ui-long-lists`, async ({ page }) => {
        const [path, addEntries] = await prepare();
        await addEntries(0, 200);
        await page.goto(path);
        await expect(entries(page)).toHaveCount(200);
        await expect(page.getByTestId(`${name}-load-more`)).toHaveCount(0);

        await addEntries(200, 1);
        const secondPages: string[] = [];
        page.on('request', (r) => {
          if (/[?&]page=2(&|$)/.test(r.url())) secondPages.push(r.url());
        });
        await page.reload();
        await expect(entries(page)).toHaveCount(200);
        await expect(page.getByTestId(`${name}-shown`)).toHaveText('Showing 200 of 201');
        await page.getByTestId(`${name}-load-more`).dblclick();
        await expect(entries(page)).toHaveCount(201);
        await expect(page.getByTestId(`${name}-shown`)).toHaveText('Showing 201 of 201');
        await expect(page.getByTestId(`${name}-load-more`)).toHaveCount(0);
        expect((await entries(page).allTextContents()).sort()).toEqual(numbers(0, 201));
        expect(secondPages).toHaveLength(1);
      });
    }

    test('a failed second page keeps the first @ui-long-lists', async ({ page }) => {
      await add('koi_collection', 0, 201, 'title');
      await page.goto('/collections');
      await expect(entries(page)).toHaveCount(200);

      await page.route(/\/api\/collections\?.*page=2/, fail);
      await page.getByTestId('collections-load-more').click();
      await expect(page.getByTestId('collections-load-error')).toContainText('Disk is on fire');
      await expect(entries(page)).toHaveCount(200);

      await page.unroute(/\/api\/collections\?.*page=2/);
      await page.getByTestId('collections-load-more').click();
      await expect(entries(page)).toHaveCount(201);
      await expect(page.getByTestId('collections-load-error')).toHaveCount(0);
    });

    test('a list that fails to load does not look empty @ui-long-lists', async ({ page }) => {
      const collection_id = await addOne('koi_collection', 'title');
      await add('koi_item', 0, 2, 'name', { collection_id });
      await page.route(/\/api\/collections\/[^/]+\/items/, fail);
      await page.goto(`/collections/${collection_id}`);
      await expect(page.getByTestId('items-load-error')).toContainText('Disk is on fire');
      await expect(page.getByTestId('collection-items-empty')).toHaveCount(0);

      await page.unroute(/\/api\/collections\/[^/]+\/items/);
      await page.getByTestId('items-retry').click();
      await expect(entries(page)).toHaveCount(2);

      for (const [path, api, empty] of [
        ['/tags', /\/api\/tags\/usage/, 'No tags yet.'],
        ['/history', /\/api\/logs/, 'No history entries found.'],
        ['/loans', /\/api\/loans/, 'No active loans.'],
        ['/templates', /\/api\/templates/, 'No templates'],
        ['/inventories', /\/api\/inventories/, 'No inventories yet.'],
      ] as const) {
        await page.route(api, fail);
        await page.goto(path);
        await expect(page.getByText('Disk is on fire').first()).toBeVisible();
        await expect(page.getByText(empty)).toHaveCount(0);
      }
    });

    test('a late answer does not mix with a new sorting @ui-long-lists', async ({ page }) => {
      // Created by the API, because it needs a display configuration to change
      const created = await client.post('/api/collections', { title: 'Parent' });
      expect(created.status()).toBe(201);
      const collection_id = (await created.json()).id;
      await add('koi_item', 0, 201, 'name', { collection_id });
      await page.goto(`/collections/${collection_id}`);
      await expect(entries(page)).toHaveCount(200);

      const { handler, release } = hold();
      await page.route(/\/items\?.*direction=ASC.*page=2/, handler);
      const late = page.waitForRequest(/\/items\?.*direction=ASC.*page=2/);
      await page.getByTestId('items-load-more').click();
      await late;

      await page.getByTestId('collection-display-config-btn').click();
      const form = page.getByTestId('collection-display-config-form');
      const directions = form.locator('select:has(option[value="DESC"])');
      await directions.last().selectOption('DESC');
      await form.locator('button[type="submit"]').click();
      await expect(entries(page).first()).toHaveText('Entry 200');

      const answered = page.waitForResponse(/\/items\?.*direction=ASC.*page=2/);
      release();
      await answered;
      await expect(page.getByTestId('items-shown')).toHaveText('Showing 200 of 201');
      expect(await entries(page).allTextContents()).toEqual(numbers(1, 201).reverse());
      await page.getByTestId('items-load-more').click();
      await expect(entries(page)).toHaveCount(201);
      expect(await entries(page).allTextContents()).toEqual(numbers(0, 201).reverse());
    });

    test('a late answer does not reach another page @ui-long-lists', async ({ page }) => {
      const [first, second] = await insertMany('koi_collection', userId, 2, (i) => ({
        title: `Shelf ${i}`,
      }));
      await getPool().query('UPDATE koi_collection SET parent_id = $1 WHERE id = $2', [
        first,
        second,
      ]);
      await add('koi_item', 0, 201, 'name', { collection_id: first });
      await insertMany('koi_item', userId, 1, () => ({ name: 'Only one', collection_id: second }));

      await page.goto(`/collections/${first}`);
      await expect(entries(page)).toHaveCount(200);
      const { handler, release } = hold();
      await page.route(/\/items\?.*page=2/, handler);
      const late = page.waitForRequest(/\/items\?.*page=2/);
      await page.getByTestId('items-load-more').click();
      await late;
      await page.getByText('Shelf 1', { exact: true }).click();
      await expect(page.getByText('Only one', { exact: true })).toBeVisible();

      const answered = page.waitForResponse(/\/items\?.*page=2/);
      release();
      await answered;
      await expect(page.getByTestId('collection-title')).toHaveText('Shelf 1');
      await expect(entries(page)).toHaveCount(0);
    });

    test('a deleted photo leaves no gap @ui-long-lists', async ({ page }) => {
      const album_id = await addOne('koi_album', 'title');
      await add('koi_photo', 0, 202, 'title', { album_id });
      await page.goto(`/albums/${album_id}`);
      await page.getByTestId('photos-load-more').click();
      await expect(entries(page)).toHaveCount(202);

      const deleted = await entries(page).first().textContent();
      await page.getByTestId('delete-photo-btn').first().click();
      await page.getByTestId('confirm-dialog-confirm').click();
      await expect(page.getByTestId('photos-shown')).toHaveText('Showing 200 of 201');
      await page.getByTestId('photos-load-more').click();
      await expect(entries(page)).toHaveCount(201);
      const left = await entries(page).allTextContents();
      expect(left.sort()).toEqual(numbers(0, 202).filter((n) => n !== deleted));
    });

    test('the 200th of 201 wishes can be moved @ui-long-lists', async ({ page }) => {
      const wishlist_id = await addOne('koi_wishlist', 'name');
      await insertMany('koi_wish', userId, 201, (i) => ({
        name: numbered('Entry', i),
        wishlist_id,
        position: i,
      }));
      await page.goto(`/wishlists/${wishlist_id}`);
      await expect(page.getByTestId('wish-name')).toHaveCount(201);
      const saved = page.waitForResponse(
        (r) => r.request().method() !== 'GET' && /wish/.test(r.url())
      );
      await page.getByTestId('wish-card').nth(199).getByTestId('wish-move-down-btn').click();
      expect((await saved).ok()).toBe(true);
      const moved = [...numbers(0, 199), 'Entry 200', 'Entry 199'];
      await expect(page.getByTestId('wish-name')).toHaveText(moved);
      await page.reload();
      await expect(page.getByTestId('wish-name')).toHaveText(moved);
    });

    test('the 501st collection can be selected @ui-long-lists', async ({ page }) => {
      const collections = await add('koi_collection', 0, 501, 'title');
      const [item] = await insertMany('koi_item', userId, 1, () => ({
        name: 'Dune',
        collection_id: collections[0],
      }));
      await page.goto(`/items/${item}/edit`);
      await page.getByTestId('item-collection-select').selectOption({ label: 'Entry 500' });
      await page.getByTestId('item-submit').click();
      await expect(page).toHaveURL(/\/items\/[^/]+$/);
      const { rows } = await getPool().query('SELECT collection_id FROM koi_item WHERE id = $1', [
        item,
      ]);
      expect(rows[0].collection_id.trim()).toBe(collections[500]);
    });

    test('active and returned loans have their own totals @ui-long-lists', async ({ page }) => {
      const collection_id = await addOne('koi_collection', 'title');
      const [item_id] = await insertMany('koi_item', userId, 1, () => ({
        name: 'Dune',
        collection_id,
      }));
      const loans = (from: number, count: number, returned_at: string | null) =>
        insertMany('koi_loan', userId, count, (i) => ({
          item_id,
          lent_to: numbered('Entry', from + i),
          lent_at: '2026-01-15T00:00:00',
          returned_at,
        }));
      await loans(0, 201, null);
      await loans(300, 201, '2026-02-01T00:00:00');
      await page.goto('/loans');
      const active = page.getByTestId('active-loans-section');
      const returned = page.getByTestId('returned-loans-section');
      await expect(active.getByRole('heading')).toHaveText('Active Loans (201)');
      await expect(returned.getByRole('heading')).toHaveText('Returned Loans (201)');

      await page.getByTestId('returned-loans-load-more').click();
      await expect(page.getByTestId('loan-row-returned')).toHaveCount(201);
      await expect(page.getByTestId('loan-row-active')).toHaveCount(200);
      await page.getByTestId('active-loans-load-more').click();
      await expect(page.getByTestId('loan-row-active')).toHaveCount(201);

      await page.getByTestId('mark-loan-returned-btn').first().click();
      await expect(active.getByRole('heading')).toHaveText('Active Loans (200)');
      await expect(returned.getByRole('heading')).toHaveText('Returned Loans (202)');
    });

    test('tags are a table with numbered pages @ui-long-lists', async ({ page }) => {
      const [category_id] = await insertMany('koi_tag_category', userId, 1, () => ({
        label: 'Genre',
      }));
      const [scifi] = await insertMany('koi_tag', userId, 1, () => ({
        label: 'Science fiction',
        description: 'Space & time',
        category_id,
      }));
      await add('koi_tag', 0, 30, 'label');
      const collection_id = await addOne('koi_collection', 'title');
      const items = await add('koi_item', 0, 3, 'name', { collection_id });
      await insertRows('koi_item_tag', [{ item_id: items[0], tag_id: scifi }]);

      await page.goto('/tags');
      const rows = page.getByTestId('tag-row');
      await expect(rows).toHaveCount(15);
      await expect(page.getByRole('heading', { name: 'Tags (31)' })).toBeVisible();
      await expect(rows.first().getByRole('cell')).toHaveText([
        'Science fiction',
        'Genre',
        'Space & time',
        '1 (33.33 %)',
      ]);
      await page.getByTestId('page-3').click();
      await expect(rows).toHaveCount(1);
      await expect(rows.first()).toContainText('Entry 029');

      // A filter starts at the first page again
      await page.getByTestId('tags-search-input').fill('entry 01');
      await expect(rows).toHaveCount(10);
      await expect(page.getByTestId('pagination')).toHaveCount(0);

      // Deleting the only tag of the last page leads to the page before
      await page.getByTestId('tags-search-input').fill('');
      await page.getByTestId('page-3').click();
      await expect(rows).toHaveCount(1);
      await page.getByTestId('delete-unused-tags-btn').click();
      await page.getByTestId('confirm-dialog-confirm').click();
      await expect(rows).toHaveCount(1);
      await expect(rows.first()).toContainText('Science fiction');
    });

    test('a late answer does not replace a newer tag filter @ui-long-lists', async ({ page }) => {
      await add('koi_tag', 0, 20, 'label');
      await page.goto('/tags');
      const { handler, release } = hold();
      await page.route(/label=entry(&|$)/, handler);
      const late = page.waitForRequest(/label=entry(&|$)/);
      await page.getByTestId('tags-search-input').fill('entry');
      await late;
      await page.getByTestId('tags-search-input').fill('entry 007');
      await expect(page.getByTestId('tag-row')).toHaveCount(1);
      const answered = page.waitForResponse(/label=entry(&|$)/);
      release();
      await answered;
      await page.waitForTimeout(200);
      await expect(page.getByTestId('tag-row')).toHaveText([/^Entry 007/]);
    });

    test('tag categories have numbered pages @ui-long-lists', async ({ page }) => {
      await add('koi_tag_category', 0, 16, 'label');
      await page.goto('/tag-categories');
      await expect(entries(page)).toHaveCount(15);
      await page.getByTestId('page-next').click();
      await expect(entries(page)).toHaveText(['Entry 015']);
      await page.locator('[data-testid^="delete-tag-category-"]').click();
      await page.getByTestId('confirm-dialog-confirm').click();
      await expect(entries(page)).toHaveCount(15);
      await expect(page.getByTestId('pagination')).toHaveCount(0);
    });

    test('the history has numbered pages @ui-long-lists', async ({ page }) => {
      const log = (from: number, count: number) =>
        insertMany('koi_log', userId, count, (i) => ({
          logged_at: '2026-01-15T12:00:00',
          object_id: userId,
          object_label: numbered('Entry', from + i),
        }));
      await getPool().query('DELETE FROM koi_log');
      await log(0, 50);
      await page.goto('/history');
      const rows = page.getByTestId('history-row');
      await expect(rows).toHaveCount(50);
      await expect(page.getByTestId('pagination')).toHaveCount(0);

      await log(50, 1);
      await page.reload();
      await expect(rows).toHaveCount(50);
      const seen = await entries(page).allTextContents();
      await page.getByTestId('page-2').click();
      await expect(rows).toHaveCount(1);
      seen.push(...(await entries(page).allTextContents()));
      expect(seen.sort()).toEqual(numbers(0, 51));

      // The filter has a single page, so page 2 must not stay selected
      await page.getByTestId('history-type-filter').selectOption('delete');
      await expect(page.getByText('No history entries found.')).toBeVisible();
      await page.getByTestId('history-type-filter').selectOption('create');
      await expect(rows).toHaveCount(50);
      await expect(page.getByTestId('page-1')).toHaveAttribute('aria-current', 'page');
    });

    test('quick search shows totals and more per section @ui-long-lists', async ({ page }) => {
      const [collection_id] = await add('koi_collection', 0, 201, 'title');
      await add('koi_item', 300, 201, 'name', { collection_id });
      await page.goto('/search?term=entry');
      const items = page.getByTestId('search-items');
      const collections = page.getByTestId('search-collections');
      await expect(items.getByRole('heading')).toHaveText('Items (201)');
      await expect(collections.getByRole('heading')).toHaveText('Collections (201)');
      await expect(page.getByTestId('search-tags')).toHaveCount(0);

      await page.getByTestId('items-load-more').click();
      await expect(entries(page)).toHaveCount(401);
      expect(await items.getByText(/^Entry \d{3}$/).allTextContents()).toEqual(numbers(300, 501));

      // An earlier search that is answered later must not replace the results
      const { handler, release } = hold();
      await page.route(/\/api\/search\?term=entry%20[^&]*0(&|$)/, handler);
      const late = page.waitForRequest(/\/api\/search\?term=entry%20/);
      await page.getByTestId('search-term-input').fill('entry 00');
      await page.getByTestId('search-submit').click();
      await late;
      await page.getByTestId('search-term-input').fill('entry 007');
      await page.getByTestId('search-submit').click();
      await expect(entries(page)).toHaveText(['Entry 007']);
      release();
      await page.waitForTimeout(500);
      await expect(entries(page)).toHaveText(['Entry 007']);
    });

    test('a failed list of switched-off tags is not mentioned @ui-long-lists', async ({ page }) => {
      const collection_id = await addOne('koi_collection', 'title');
      const [item] = await add('koi_item', 0, 1, 'name', { collection_id });
      await page.route(/\/api\/items\/[^/]+\/tags/, fail);
      await page.goto(`/items/${item}`);
      await expect(page.getByTestId('form-warning')).toContainText('The list of tags');

      await setUserFeatures('alice', ['tags'], false);
      await page.reload();
      await expect(page.getByTestId('item-detail')).toContainText('Entry 000');
      await expect(page.getByText('Loading item...')).toHaveCount(0);
      await expect(page.getByTestId('form-warning')).toHaveCount(0);
    });

    test('images in lists are loaded lazily @ui-long-lists', async ({ page }) => {
      const parent_id = await addOne('koi_collection', 'title');
      const image = 'uploads/missing.png';
      await add('koi_collection', 0, 1, 'title', { image });
      await add('koi_item', 0, 1, 'name', { collection_id: parent_id, image });
      for (const path of ['/collections', `/collections/${parent_id}`]) {
        await page.goto(path);
        await expect(page.locator('.entity-grid img')).toHaveAttribute('loading', 'lazy');
      }
    });
  });
}
