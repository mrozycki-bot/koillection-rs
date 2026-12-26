import { test, expect, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setConfiguration,
  setUserFeatures,
  closePool,
  UserFeature,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// These use the pages and test ids of the web app of koillection-rs.
test.describe('@ui-features Switched-off features', () => {
  let client: ApiClient;
  let collection: string;
  let item: string;
  let tag: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Books', visibility: 'public' });
    tag = await create('/api/tags', { label: 'space', visibility: 'public' });
    item = await create('/api/items', {
      name: 'Dune',
      collection,
      tags: [tag],
      visibility: 'public',
    });
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  const id = (path: string) => path.split('/').pop()!;

  async function login(page: Page) {
    const app = createAdapter(page);
    await app.login('alice', 'Password123!');
    await app.expectLoggedIn();
  }

  const MENU: [UserFeature, string[]][] = [
    ['tags', ['tags', 'tag-categories']],
    ['templates', ['templates', 'choice-lists']],
    ['signs', ['signatures']],
    ['wishlists', ['wishlists']],
    ['albums', ['albums']],
    ['loans', ['loans']],
    ['history', ['history']],
    ['statistics', ['statistics']],
    ['import', ['imports']],
    ['scraping', ['scrapers']],
  ];

  async function expectMenu(page: Page, prefix: string, entries: string[], off: string[]) {
    await expect(page.getByTestId(`${prefix}collections`)).toBeVisible();
    for (const entry of entries) {
      await expect(page.getByTestId(`${prefix}${entry}`), entry).toHaveCount(
        off.includes(entry) ? 0 : 1
      );
    }
  }

  // Some pages share an entry of the menu. There, tabs or a button lead to them.
  const SHARED_ENTRIES: [string, string[]][] = [
    ['lists', ['templates', 'choice-lists', 'scrapers']],
    ['tags', ['tags', 'tag-categories']],
    ['tools', ['imports']],
  ];

  async function expectOwnMenu(page: Page, entries: string[], off: string[]) {
    const inside = SHARED_ENTRIES.flatMap(([, names]) => names).filter((name) => name !== 'tags');
    const direct = entries.filter((entry) => !inside.includes(entry));
    await expectMenu(page, 'nav-', direct, off);
    for (const [entry, names] of SHARED_ENTRIES) {
      const isGone = entry !== 'tools' && names.every((name) => off.includes(name));
      await expect(page.getByTestId(`nav-${entry}`), entry).toHaveCount(isGone ? 0 : 1);
      if (!isGone) {
        await page.getByTestId(`nav-${entry}`).click();
        await expect(page.getByTestId(`nav-${entry}`)).toHaveAttribute('aria-current', 'page');
        await expectMenu(page, 'nav-', names, off);
      }
    }
  }

  test('the menu follows the settings @ui-features', async ({ page }) => {
    await login(page);
    const entries = MENU.flatMap(([, names]) => names);
    await expectOwnMenu(page, entries, []);

    for (const [feature, names] of MENU) {
      await setUserFeatures('alice', [feature], false);
      await page.goto('/collections');
      await expectOwnMenu(page, entries, names);
      await setUserFeatures('alice', [feature], true);
    }

    // Saving the settings changes the menu at once
    const app = createAdapter(page);
    await app.updateSettings({ wishlistsEnabled: false });
    await expectOwnMenu(page, entries, ['wishlists']);
    await app.updateSettings({ wishlistsEnabled: true });
    await expectOwnMenu(page, entries, []);

    await setConfiguration('enable-scraping', '0');
    await setConfiguration('enable-import', '0');
    await page.goto('/collections');
    await expectOwnMenu(page, entries, ['scrapers', 'imports']);
  });

  test('the shared menu follows the settings of the owner @ui-features', async ({ page }) => {
    await seedUser({ username: 'bob', visibility: 'public' });
    await setUserFeatures('bob', ['wishlists', 'albums'], false);
    const shared: [UserFeature, string][] = [
      ['tags', 'tags'],
      ['wishlists', 'wishlists'],
      ['albums', 'albums'],
      ['signs', 'signatures'],
      ['statistics', 'statistics'],
    ];
    const entries = shared.map(([, name]) => name);

    const app = createAdapter(page);
    for (const [feature, name] of shared) {
      await setUserFeatures('alice', [feature], false);
      await app.openSharedPage('alice', `collections/${id(collection)}`);
      await expectMenu(page, 'shared-nav-', entries, [name]);
      await setUserFeatures('alice', [feature], true);
    }

    await app.login('bob', 'Password123!');
    await app.expectLoggedIn();
    await app.openSharedPage('alice', `collections/${id(collection)}`);
    await expectMenu(page, 'shared-nav-', entries, []);
  });

  // One test for each feature: a single test for all these pages can run into the time limit
  const LINKS: [UserFeature, () => Promise<string[]>][] = [
    [
      'tags',
      async () => [
        '/tags',
        '/tags/add',
        `/tags/${id(tag)}`,
        `/tags/${id(tag)}/edit`,
        '/tag-categories',
        `/collections/${id(collection)}/batch-tagging`,
      ],
    ],
    [
      'wishlists',
      async () => {
        const wishlist = await create('/api/wishlists', { name: 'Wanted' });
        const wish = await create('/api/wishes', { name: 'Vinyl', wishlist });
        return ['/wishlists', `/wishlists/${id(wishlist)}`, `/wishes/${id(wish)}/edit`];
      },
    ],
    [
      'albums',
      async () => {
        const album = await create('/api/albums', { title: 'Trips' });
        return ['/albums', `/albums/${id(album)}`, `/albums/${id(album)}/photos/add`];
      },
    ],
    ['signs', async () => ['/signatures']],
    ['statistics', async () => ['/statistics']],
    ['loans', async () => ['/loans', `/items/${id(item)}/loan`]],
    [
      'templates',
      async () => {
        const template = await create('/api/templates', { name: 'Book' });
        return ['/templates', `/templates/${id(template)}/edit`, '/choice-lists'];
      },
    ],
    ['history', async () => ['/history']],
    ['import', async () => ['/imports', `/collections/${id(collection)}/import`]],
    ['scraping', async () => ['/scrapers', '/scrapers/add']],
  ];

  for (const [feature, createLinks] of LINKS) {
    test(`direct links to ${feature} show a 404 page if switched off @ui-features`, async ({
      page,
    }) => {
      const urls = await createLinks();
      await login(page);
      for (const enabled of [true, false]) {
        await setUserFeatures('alice', [feature], enabled);
        for (const url of urls) {
          await page.goto(url);
          await expect(page.getByTestId('app-shell'), url).toBeVisible();
          await expect(page.getByTestId('not-found'), url).toHaveCount(enabled ? 0 : 1);
        }
      }
    });
  }

  test('buttons of switched-off features are hidden @ui-features', async ({ page }) => {
    await create('/api/templates', { name: 'Book' });
    await create('/api/scrapers', {
      name: 'Shop',
      type: 'item',
      contentType: 'html',
      dataPaths: [],
    });
    await login(page);
    const [collectionPage, itemPage] = [collection, item].map((path) => path.replace('/api', ''));
    const buttons: [UserFeature, string, string, string][] = [
      ['tags', collectionPage, 'add-item-btn', 'batch-tagging-btn'],
      ['import', collectionPage, 'add-item-btn', 'collection-import-btn'],
      ['loans', itemPage, 'edit-item-btn', 'lend-item-btn'],
      ['tags', itemPage, 'item-quantity', 'item-tags'],
      ['tags', `${itemPage}/edit`, 'item-form', 'item-tags-input'],
      ['templates', `${itemPage}/edit`, 'item-form', 'datum-load-template-select'],
      ['scraping', `${itemPage}/edit`, 'item-form', 'scrape-panel-wrapper'],
      ['templates', `${collectionPage}/edit`, 'collection-form', 'collection-template-select'],
      ['import', '/tools', 'export-csv-btn', 'tools-imports-link'],
      ['wishlists', '/tools/github-pages', 'github-pages-page', 'github-pages-wishlists'],
      ['albums', '/tools/github-pages', 'github-pages-page', 'github-pages-albums'],
      ['signs', '/statistics', 'statistics-counters', 'statistics-signs'],
    ];
    for (const [feature, url, always, button] of buttons) {
      // The page of a collection has these buttons in a menu
      const open = async () => {
        await page.goto(url);
        if (url === collectionPage) await page.getByTestId('collection-menu').click();
      };
      await open();
      await expect(page.getByTestId(button), `${url}: ${button}`).toBeVisible();
      await setUserFeatures('alice', [feature], false);
      await page.goto(url);
      await expect(page.getByTestId(always)).toBeVisible();
      await page.waitForLoadState('networkidle');
      await expect(page.getByTestId(button), `${url} without ${feature}`).toHaveCount(0);
      await setUserFeatures('alice', [feature], true);
    }
  });

  test('forms keep the values of switched-off features @ui-features', async ({ page }) => {
    const template = await create('/api/templates', { name: 'Book' });
    const change = await client.patch(collection, { itemsDefaultTemplate: template });
    expect(change.status()).toBe(200);
    await setUserFeatures('alice', ['tags', 'templates'], false);
    await login(page);

    await page.goto(`${item.replace('/api', '')}/edit`);
    await page.getByTestId('item-name-input').fill('Arrakis');
    const [saved] = await Promise.all([
      page.waitForRequest((r) => r.method() === 'PATCH' && r.url().endsWith(item)),
      page.getByTestId('item-submit').click(),
    ]);
    expect(saved.postDataJSON()).toEqual({ name: 'Arrakis' });
    await expect(page.getByTestId('item-name')).toHaveText('Arrakis');
    const tags = await (await client.get(`${item}/tags`, 'application/json')).json();
    expect(tags.map((t: { label: string }) => t.label)).toEqual(['space']);

    await page.goto(`${collection.replace('/api', '')}/edit`);
    await page.getByTestId('collection-title-input').fill('Novels');
    await page.getByTestId('collection-submit').click();
    await expect(page.getByTestId('collection-title')).toHaveText('Novels');
    expect(await (await client.get(collection)).json()).toMatchObject({
      title: 'Novels',
      itemsDefaultTemplate: template,
    });

    // A new item is saved without tags
    await page.goto(`${collection.replace('/api', '')}/items/add`);
    await page.getByTestId('item-name-input').fill('Hyperion');
    const [added] = await Promise.all([
      page.waitForRequest((r) => r.method() === 'POST' && r.url().endsWith('/api/items')),
      page.getByTestId('item-submit').click(),
    ]);
    expect(added.postDataJSON()).not.toHaveProperty('tags');
    await expect(page.getByTestId('item-detail')).toBeVisible();
  });

  test('the advanced search offers tags only if they are switched on @ui-features', async ({
    page,
  }) => {
    await create('/api/items', { name: 'Solaris', collection });
    const saved = await client.post('/api/advanced-searches', {
      name: 'Space',
      blocks: [{ filters: [{ type: 'tag', operator: 'equal', value: id(tag) }] }],
    });
    expect(saved.ok(), await saved.text()).toBe(true);
    const search = `/advanced-searches/${(await saved.json()).id}`;
    const condition = page.locator('.search-filter-row');
    const types = condition.first().locator('select').first();
    await login(page);

    await page.goto('/advanced-item-search');
    await expect(types.locator('option')).toHaveText(['Name', 'Collection', 'Tag', 'Datum']);
    await setUserFeatures('alice', ['tags'], false);
    await page.goto('/advanced-item-search');
    await expect(types.locator('option')).toHaveText(['Name', 'Collection', 'Datum']);

    // The saved condition stays, but a second one cannot be added
    await page.goto(search.replace('advanced-searches', 'advanced-item-search'));
    await expect(types).toHaveValue('tag');
    await expect(condition.first().locator('select').last()).toHaveValue(id(tag));
    const results = page.getByTestId('advanced-search-results').locator('.items b');
    await expect(results).toHaveText(['Dune']);
    await page.getByRole('button', { name: '+ Add Filter' }).click();
    await expect(condition.last().locator('select').nth(1).locator('option')).toHaveText([
      'Name',
      'Collection',
      'Datum',
    ]);
    await condition.last().getByRole('button', { name: '×' }).click();
    await expect(condition).toHaveCount(1);

    await page.getByTestId('advanced-search-name-input').fill('Outer space');
    await page.getByTestId('advanced-search-save-btn').click();
    await expect(page.getByText('Saved search "Outer space".')).toBeVisible();
    await expect(results).toHaveText(['Dune']);
    const { blocks } = await (await client.get(`/api${search}`)).json();
    expect(blocks[0].filters).toHaveLength(1);
    expect(blocks[0].filters[0]).toMatchObject({ type: 'tag', operator: 'equal', value: id(tag) });
  });

  test('saving the export keeps hidden wishlists and albums selected @ui-features', async ({
    page,
  }) => {
    const wishlist = await create('/api/wishlists', { name: 'Wanted' });
    const config = '/api/exports/github-pages/config';
    const res = await client.put(config, {
      enabled: false,
      repoUrl: 'https://example.com/r.git',
      branch: 'gh-pages',
      targetSubdir: '',
      authMethod: 'ssh',
      siteTitle: 'Export',
      selectedCollectionIds: [id(collection)],
      selectedWishlistIds: [id(wishlist)],
      respectPublicVisibilityOnly: true,
      imageMode: 'full',
      interactiveJs: true,
      debounceSeconds: 5,
    });
    expect(res.status(), await res.text()).toBe(200);
    await setUserFeatures('alice', ['wishlists'], false);
    await login(page);

    await page.goto('/tools/github-pages');
    await expect(page.getByTestId('github-pages-page')).toBeVisible();
    const [saved] = await Promise.all([
      page.waitForResponse((r) => r.request().method() === 'PUT' && r.url().endsWith(config)),
      page.getByTestId('gh-save-btn').click(),
    ]);
    expect(saved.status()).toBe(200);
    expect(await (await client.get(config)).json()).toMatchObject({
      selectedWishlistIds: [id(wishlist)],
    });
  });
});
