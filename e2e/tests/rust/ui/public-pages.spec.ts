import { test, expect, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setConfiguration,
  setUserFeatures,
  closePool,
  getPool,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

const LONG_NAME = 'Complete recordings of the harbour street ensemble, volume three: rarities';

// These use the pages and test ids of the web app of koillection-rs.
test.describe('@ui-public-pages Pages for visitors', () => {
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    await seedUser({ username: 'hidden', visibility: 'private' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function create(path: string, data: Record<string, unknown>): Promise<string> {
    const res = await client.post(path, { visibility: 'public', ...data });
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  /** A public entry of each kind, next to a private one named "Secret". */
  async function addEntries() {
    const privately = { visibility: 'private' };
    const tag = await create('/api/tags', { label: 'folk' });
    const tags = [`/api/tags/${tag}`];
    const main = await create('/api/collections', { title: 'Records' });
    const collection = `/api/collections/${main}`;
    const item = await create('/api/items', { name: 'Lamplight', collection, tags, quantity: 2 });
    await create('/api/items', { name: LONG_NAME, collection });
    const secret = await create('/api/items', { name: 'Secret', collection, tags, ...privately });
    await create('/api/collections', { title: 'Secret', parent: collection, ...privately });
    await create('/api/collections', { title: 'Ambient', parent: collection });
    const wishlist = await create('/api/wishlists', { name: 'To find' });
    const wishes = { wishlist: `/api/wishlists/${wishlist}` };
    await create('/api/wishes', { ...wishes, name: 'Tin Roof', url: 'https://shop.example.test/a?b' });
    await create('/api/wishes', { ...wishes, name: 'Secret', ...privately });
    const album = await create('/api/albums', { title: 'Autumn' });
    await create('/api/photos', { title: 'Fog', album: `/api/albums/${album}` });
    await create('/api/photos', { title: 'Secret', album: `/api/albums/${album}`, ...privately });
    const loan = { item: `/api/items/${item}`, lentTo: 'Bob', lentAt: '2026-01-15T10:00:00+00:00' };
    expect((await client.post('/api/loans', loan)).ok()).toBe(true);
    return { tag, main, item, secret, wishlist, album };
  }

  const crumbs = (page: Page) => page.getByRole('navigation', { name: 'Breadcrumb' });

  test('all pages show the shared entries without marks and actions @ui-public-pages', async ({
    page,
  }) => {
    const { tag, main, item, wishlist, album } = await addEntries();
    const content = page.getByRole('main');
    const pages: [string, string, string[]][] = [
      ['', 'Collections of alice', ['2 collections', '2 items', 'Records']],
      [`/collections/${main}`, 'Records', ['2 items', '1 subcollection', 'Ambient', 'Lamplight']],
      [`/collections/${main}/items`, 'Items', ['Lamplight', LONG_NAME]],
      [`/items/${item}`, 'Lamplight', ['2 copies', 'folk']],
      ['/tags', 'Tags', ['folk']],
      [`/tags/${tag}`, 'folk', ['1 item', 'Lamplight']],
      [`/tags/${tag}/items/${item}`, 'Lamplight', ['2 copies']],
      ['/wishlists', 'Wishlists', ['To find']],
      [`/wishlists/${wishlist}`, 'To find', ['1 wish', 'Tin Roof', 'shop.example.test']],
      ['/albums', 'Albums', ['Autumn']],
      [`/albums/${album}`, 'Autumn', ['1 photo', 'Fog']],
      ['/signatures', 'Signatures', ['No visible signatures']],
      ['/statistics', 'Statistics', ['Items over time']],
      ['/search?term=e', 'Results for “e”', ['Records', LONG_NAME]],
    ];
    for (const width of [360, 1360]) {
      await page.setViewportSize({ width, height: 800 });
      for (const [path, title, texts] of pages) {
        const url = `/user/alice${path}`;
        await page.goto(url);
        await expect(page.getByRole('heading', { level: 1 }), url).toHaveText(title);
        for (const text of texts) {
          await expect(content.getByText(text, { exact: true }).first(), `${url}: ${text}`).toBeVisible();
        }
        await expect(content, url).not.toContainText(/Secret|Lent|Private|Internal|Bob/);
        await expect(content.locator('.menu, .vis'), url).toHaveCount(0);
        await expect(content.locator('a[href*="/edit"], a[href*="/add"]'), url).toHaveCount(0);
        // Every link stays on the pages for visitors
        const links = await content.locator('a[href^="/"]').evaluateAll((all) =>
          all.map((a) => a.getAttribute('href'))
        );
        expect(links.filter((href) => !href!.startsWith('/user/alice')), url).toEqual([]);
        expect(await page.evaluate(() => document.documentElement.scrollWidth), url).toBe(width);
      }
    }
  });

  test('a private page looks like one that does not exist @ui-public-pages', async ({ page }) => {
    const { secret } = await addEntries();
    const missing = '00000000-0000-7000-8000-000000000000';
    const view = async (path: string) => {
      await page.goto(path);
      await expect(page.getByTestId('shared-not-found')).toBeVisible();
      await page.waitForLoadState('networkidle');
      const text = await page.getByTestId('shared-shell').innerText();
      return [await page.title(), text];
    };
    expect(await view(`/user/alice/items/${secret}`)).toEqual(await view(`/user/alice/items/${missing}`));
    const [title, text] = await view('/user/nobody1');
    expect(await view('/user/hidden')).toEqual([title, text].map((t) => t.replaceAll('nobody1', 'hidden')));
    for (const path of ['statistics', 'search?term=a', 'tags', 'wishlists', 'albums', 'signatures']) {
      const [title, text] = await view(`/user/nobody1/${path}`);
      expect(await view(`/user/hidden/${path}`), path).toEqual(
        [title, text].map((t) => t.replaceAll('nobody1', 'hidden'))
      );
    }

    await page.goto(`/user/alice/items/${secret}`);
    await page.getByRole('link', { name: 'All collections' }).click();
    await expect(page.getByTestId('shared-profile-page')).toBeVisible();
  });

  test('the header has the logo of the administrator @ui-public-pages', async ({ page }) => {
    const logo = page.getByTestId('shared-shell').getByRole('banner').locator('.logo');
    await page.goto('/user/alice');
    await expect(logo).toHaveJSProperty('tagName', 'svg');
    await setConfiguration('app-logo', 'uploads/branding/logo.png');
    await page.reload();
    await expect(logo).toHaveAttribute('src', '/uploads/branding/logo.png');
  });

  test('the pages above an entry are linked @ui-public-pages', async ({ page }) => {
    const { main, item, wishlist } = await addEntries();
    await page.goto(`/user/alice/items/${item}`);
    await expect(crumbs(page).getByRole('link')).toHaveText(['Collections', 'Records']);
    await expect(crumbs(page).locator('[aria-current=page]')).toHaveText('Lamplight');
    await crumbs(page).getByRole('link', { name: 'Records' }).click();
    await expect(page).toHaveURL(`/user/alice/collections/${main}`);
    await expect(crumbs(page).getByRole('link')).toHaveText(['Collections']);
    await page.goto(`/user/alice/wishlists/${wishlist}`);
    await expect(crumbs(page).getByRole('link')).toHaveText(['Wishlists']);
    await crumbs(page).getByRole('link').click();
    await expect(page.getByTestId('shared-wishlists-page')).toBeVisible();
  });

  test('the header searches what the owner shares @ui-public-pages', async ({ page }) => {
    const { main, item } = await addEntries();
    const data = { item: `/api/items/${item}`, type: 'text', label: 'Label', value: 'Harbour discs' };
    await create('/api/data', data);
    const field = page.getByTestId('search-term-input');
    const items = page.getByTestId('search-items').locator('.items b');

    await page.goto(`/user/alice/collections/${main}`);
    await field.fill('lamp');
    await field.press('Enter');
    await expect(page).toHaveURL('/user/alice/search?term=lamp');
    await expect(items).toHaveText(['Lamplight']);
    await expect(field).toHaveValue('lamp');

    await field.fill('harbour discs');
    await page.getByTestId('search-submit').click();
    await expect(page.getByText('Nothing found for “harbour discs”')).toBeVisible();
    await page.getByLabel('Search in custom fields too').check();
    await expect(items).toHaveText(['Lamplight']);
    await expect(page).toHaveURL(/searchInData=true/);
    await page.reload();
    await expect(items).toHaveText(['Lamplight']);
    await expect(page.getByLabel('Search in custom fields too')).toBeChecked();

    await page.goBack();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Results for “lamp”');
    await expect(field).toHaveValue('lamp');
    await items.first().click();
    await expect(page).toHaveURL(`/user/alice/items/${item}`);
    await expect(field).toHaveValue('');
  });

  test('visitors can change between pictures and table @ui-public-pages', async ({ page }) => {
    const { main } = await addEntries();
    await page.goto(`/user/alice/collections/${main}`);
    await expect(page.getByTestId('items-grid')).toBeVisible();
    const modes = page.getByRole('group', { name: 'Show Items as' });
    await modes.getByRole('button').last().click();
    await expect(page.getByTestId('items-list').locator('tbody tr')).toHaveCount(2);
    // Only for this visit
    await page.reload();
    await expect(page.getByTestId('items-grid')).toBeVisible();
  });

  test('photos can be enlarged @ui-public-pages', async ({ page }) => {
    const { album } = await addEntries();
    await create('/api/photos', { title: 'Boats', album: `/api/albums/${album}`, comment: 'At noon' });
    await getPool().query("UPDATE koi_photo SET image = 'uploads/' || title || '.png'");
    await page.goto(`/user/alice/albums/${album}`);
    await page.getByTestId('photo-card').filter({ hasText: 'Boats' }).getByRole('button').click();
    const viewer = page.getByTestId('photo-lightbox');
    await expect(viewer).toContainText('At noon');
    await expect(viewer).toContainText('of 2');
    await page.keyboard.press('ArrowRight');
    await expect(viewer.getByRole('heading')).toHaveText('Fog');
  });

  test('without content and after an error, the pages say so @ui-public-pages', async ({ page }) => {
    for (const [path, what] of [
      ['', 'collections'],
      ['/tags', 'tags'],
      ['/wishlists', 'wishlists'],
      ['/albums', 'albums'],
      ['/signatures', 'signatures'],
    ]) {
      await page.goto(`/user/alice${path}`);
      await expect(page.getByText(`No visible ${what}`)).toBeVisible();
    }
    const { main } = await addEntries();
    await page.route('**/api/shared/alice/collections/*', (route) =>
      route.fulfill({ status: 500, json: {} })
    );
    await page.goto(`/user/alice/collections/${main}`);
    await expect(page.getByRole('alert')).toContainText('This page could not be loaded');
    await expect(page.getByTestId('shared-not-found')).toHaveCount(0);
    await page.unrouteAll();
    await page.getByRole('button', { name: 'Try again' }).click();
    await expect(page.getByTestId('shared-collection-title')).toHaveText('Records');
  });

  test('members and the owner get a way back to their collections @ui-public-pages', async ({
    page,
  }) => {
    const { main } = await addEntries();
    await setUserFeatures('alice', ['loans'], true);
    await page.goto('/user/alice');
    await expect(page.getByRole('link', { name: 'Sign in' })).toBeVisible();
    const app = createAdapter(page);
    await app.login('alice', 'Password123!');
    await app.expectLoggedIn();
    await page.goto(`/user/alice/collections/${main}`);
    await expect(page.getByTestId('shared-collection-title')).toHaveText('Records');
    // The owner sees the public pages as they are for everyone else, apart from the entries
    await expect(page.getByRole('main').locator('.menu, .vis')).toHaveCount(0);
    await page.getByRole('link', { name: 'My collections' }).click();
    await expect(page).toHaveURL('/collections');
  });
});
