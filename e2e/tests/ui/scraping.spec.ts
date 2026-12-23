import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';
import { createAdapter } from '../../adapters';
import { createTestPng } from '../../fixtures/media';
import { ALLOWED_MOCK_URL, serveMockFile } from '../../fixtures/mock-server';

test.afterAll(async () => {
  await closePool();
});

// Stricter than Legacy PHP, whose guard rejects the local mock server.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-scraping Scraping into forms', () => {
    const pageUrl = `${ALLOWED_MOCK_URL}/scraped-book.html`;
    let client: ApiClient;
    let collection: string;

    test.beforeAll(() => {
      serveMockFile('scraped-cover.png', createTestPng(300, 200));
      serveMockFile('scraped-back.png', createTestPng(310, 200));
      // Served as image/png
      serveMockFile('scraped-page.png', Buffer.from('<html><body>Not an image</body></html>'));
      serveMockFile(
        'scraped-book.html',
        Buffer.concat([
          Buffer.from('<html><head><meta charset="iso-8859-2"></head><body><h1>Ksi'),
          Buffer.from([0xb1, 0xbf]),
          Buffer.from('ka\n   Diuna</h1><b>19,99</b><i>412</i><img src="scraped-cover.png"></body></html>'),
        ])
      );
    });

    test.beforeEach(async ({ page, request }) => {
      await resetDatabase();
      const user = await seedUser({ username: 'alice' });
      client = new ApiClient(request);
      await client.authenticate(user.username, user.password);
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
      collection = await create('/api/collections', { title: 'Books' });
      const pages = { name: 'Pages', type: 'text', path: '#//i#' };
      const dataPaths = {
        item: [
          pages,
          { name: 'Back', type: 'image', path: '/scraped-back.png' },
          { name: 'Spine', type: 'image', path: '/scraped-page.png' },
        ],
        // Only items can have scraped image fields
        collection: [pages],
        wish: [],
      };
      for (const [type, paths] of Object.entries(dataPaths)) {
        await create('/api/scrapers', {
          name: `Shop ${type}`,
          type,
          contentType: 'html',
          namePath: '#//h1#',
          imagePath: '#//img/@src#',
          pricePath: type === 'wish' ? '#//b#' : null,
          dataPaths: paths,
        });
      }
    });

    async function create(path: string, data: unknown): Promise<string> {
      const res = await client.post(path, data);
      expect(res.status(), await res.text()).toBe(201);
      return `${path}/${(await res.json()).id}`;
    }

    async function read(path: string) {
      const res = await client.get(path, 'application/json');
      expect(res.status()).toBe(200);
      return res.json();
    }

    const editPage = (iri: string) => `${iri.replace('/api', '')}/edit`;

    async function openPanel(page: Page, url: string) {
      await page.goto(url);
      await page.getByTestId('scrape-toggle-btn').click();
    }

    async function scrape(page: Page) {
      await page.getByTestId('scrape-url-input').fill(pageUrl);
      await page.getByTestId('scrape-submit-btn').click();
      await expect(page.getByTestId('scrape-success')).toBeVisible();
    }

    /** Width of a saved PNG. */
    async function imageWidth(page: Page, path: string | null): Promise<number> {
      expect(path).toBeTruthy();
      const res = await page.request.get(`/${path}`);
      expect(res.status()).toBe(200);
      return (await res.body()).readUInt32BE(16);
    }

    const newItemPage = () => `${collection.replace('/api', '')}/items/add`;

    async function onlyItem() {
      const items = await read('/api/items');
      expect(items).toHaveLength(1);
      return items[0];
    }

    test('a new item gets the texts, images and source address @ui-scraping', async ({ page }) => {
      const requested: string[] = [];
      page.on('request', (request) => requested.push(request.url()));

      await openPanel(page, newItemPage());
      await scrape(page);
      await expect(page.getByTestId('item-name-input')).toHaveValue('Książka Diuna');
      const warnings = page.getByTestId('scrape-warning');
      await expect(warnings).toHaveCount(1);
      await expect(warnings).toContainText('"Spine"');
      await expect(warnings).toContainText('not a supported image');
      const preview = page.getByTestId('item-scraped-image').locator('img');
      await expect(preview).toHaveJSProperty('naturalWidth', 300);
      await expect(page.getByTestId('datum-scraped-image-1')).toBeVisible();
      await expect(page.getByTestId('datum-scraped-image-2')).toHaveCount(0);

      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();

      const item = await onlyItem();
      expect(item).toMatchObject({ name: 'Książka Diuna', scrapedFromUrl: pageUrl });
      expect(await imageWidth(page, item.image)).toBe(300);
      const data = await read(`/api/items/${item.id}/data`);
      expect(data).toHaveLength(3);
      expect(data[0]).toMatchObject({ label: 'Pages', value: '412' });
      expect(await imageWidth(page, data[1].image)).toBe(310);
      expect(data[2]).toMatchObject({ label: 'Spine', image: null });
      expect(requested.filter((url) => url.startsWith(ALLOWED_MOCK_URL))).toEqual([]);
    });

    test('editing keeps name and image by default, and the source address @ui-scraping', async ({
      page,
    }) => {
      const item = await create('/api/items', { name: 'Dune', collection });
      await openPanel(page, editPage(item));
      for (const [field, ticked] of [
        ['name', false],
        ['image', false],
        ['0', true],
        ['1', true],
        ['2', true],
      ] as const) {
        await expect(page.getByTestId(`scrape-field-${field}`)).toBeChecked({ checked: ticked });
      }
      await page.getByTestId('scrape-field-1').uncheck();
      await page.getByTestId('scrape-field-2').uncheck();
      await scrape(page);
      await expect(page.getByTestId('datum-value-0')).toHaveValue('412');
      await expect(page.getByTestId('datum-row-1')).toHaveCount(0);
      await expect(page.getByTestId('scrape-warning')).toHaveCount(0);
      await expect(page.getByTestId('item-scraped-image')).toHaveCount(0);
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
      expect(await read(item)).toMatchObject({ name: 'Dune', image: null, scrapedFromUrl: pageUrl });

      await openPanel(page, editPage(item));
      const link = page.getByTestId('scraped-from-url').getByRole('link');
      await expect(link).toHaveAttribute('href', pageUrl);
      await page.getByTestId('item-name-input').fill('Arrakis');
      const update = page.waitForRequest((request) => request.method() === 'PATCH');
      await page.getByTestId('item-submit').click();
      expect((await update).postDataJSON()).toEqual({ name: 'Arrakis' });
      await expect(page.getByTestId('item-detail')).toBeVisible();
      expect(await read(item)).toMatchObject({ name: 'Arrakis', scrapedFromUrl: pageUrl });
    });

    test('no ticked field scrapes nothing, from an address and a file @ui-scraping', async ({
      page,
    }) => {
      await openPanel(page, newItemPage());
      await page.getByTestId('item-name-input').fill('Mine');
      for (const field of ['name', 'image', '0', '1', '2']) {
        await page.getByTestId(`scrape-field-${field}`).uncheck();
      }
      const scraped = page.waitForResponse('**/api/scrapers/*/scrape');
      await scrape(page);
      const nothing = { name: null, image: null, price: null, data: [], warnings: [] };
      expect(await (await scraped).json()).toMatchObject(nothing);

      await page.getByTestId('scrape-mode-file').click();
      await page.getByTestId('scrape-file-input').setInputFiles({
        name: 'book.html',
        mimeType: 'text/html',
        buffer: Buffer.from('<h1>Dune</h1><i>1</i>'),
      });
      const fromFile = page.waitForResponse('**/api/scrapers/*/scrape');
      await page.getByTestId('scrape-submit-btn').click();
      expect(await (await fromFile).json()).toMatchObject(nothing);
      await expect(page.getByTestId('scrape-success')).toBeVisible();

      await expect(page.getByTestId('item-name-input')).toHaveValue('Mine');
      await expect(page.getByTestId('datum-row-0')).toHaveCount(0);
      await expect(page.getByTestId('item-scraped-image')).toHaveCount(0);
    });

    test('a file chosen by the user wins over the scraped image @ui-scraping', async ({ page }) => {
      await openPanel(page, newItemPage());
      const chosen = { name: 'mine.png', mimeType: 'image/png', buffer: createTestPng(320, 200) };
      await page.getByTestId('item-image-input').setInputFiles(chosen);
      await scrape(page);
      await expect(page.getByTestId('item-name-input')).toHaveValue('Książka Diuna');
      await expect(page.getByTestId('item-scraped-image')).toHaveCount(0);
      await page.getByTestId('datum-file-1').setInputFiles(chosen);
      await expect(page.getByTestId('datum-scraped-image-1')).toHaveCount(0);
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();

      const item = await onlyItem();
      expect(await imageWidth(page, item.image)).toBe(320);
      const data = await read(`/api/items/${item.id}/data`);
      expect(await imageWidth(page, data[1].image)).toBe(320);
    });

    test('a scraped image can be left out, and the disk quota applies @ui-scraping', async ({
      page,
    }) => {
      await openPanel(page, newItemPage());
      await page.getByTestId('scrape-field-1').uncheck();
      await page.getByTestId('scrape-field-2').uncheck();
      await scrape(page);
      await getPool().query(`UPDATE koi_user SET disk_space_allowed = 100 WHERE username = 'alice'`);
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-form-error')).toContainText('its image was not');

      await page.getByTestId('item-scraped-image-discard').click();
      await expect(page.getByTestId('item-scraped-image')).toHaveCount(0);
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
      expect(await onlyItem()).toMatchObject({ image: null, scrapedFromUrl: pageUrl });
    });

    test('collections and wishes save image and source address @ui-scraping', async ({ page }) => {
      await openPanel(page, editPage(collection));
      await expect(page.getByTestId('scrape-field-name')).not.toBeChecked();
      await page.getByTestId('scrape-field-image').check();
      await scrape(page);
      await expect(page.getByTestId('collection-scraped-image')).toBeVisible();
      await page.getByTestId('collection-submit').click();
      await expect(page).toHaveURL(new RegExp(`${collection.replace('/api', '')}$`));
      const saved = await read(collection);
      expect(saved).toMatchObject({ title: 'Books', scrapedFromUrl: pageUrl });
      expect(saved.image).toBeTruthy();

      const wishlist = await create('/api/wishlists', { name: 'Birthday' });
      const wish = await create('/api/wishes', { name: 'Dune', wishlist, price: '5' });
      await openPanel(page, editPage(wish));
      for (const field of ['name', 'image', 'price']) {
        await expect(page.getByTestId(`scrape-field-${field}`)).not.toBeChecked();
      }
      await page.getByTestId('scrape-field-image').check();
      await page.getByTestId('scrape-field-price').check();
      await scrape(page);
      await expect(page.getByTestId('wish-scraped-image')).toBeVisible();
      await page.getByTestId('wish-submit').click();
      await expect(page).toHaveURL(new RegExp(`${wishlist.replace('/api', '')}$`));
      const savedWish = await read(wish);
      expect(savedWish).toMatchObject({ name: 'Dune', price: '19,99', scrapedFromUrl: pageUrl });
      expect(await imageWidth(page, savedWish.image)).toBe(300);
    });

    test('an old address with another scheme is not a link @ui-scraping', async ({ page }) => {
      const item = await create('/api/items', { name: 'Dune', collection });
      await getPool().query(`UPDATE koi_item SET scraped_from_url = 'javascript:alert(1)'`);
      await openPanel(page, editPage(item));
      await expect(page.getByTestId('scraped-from-url')).toContainText('javascript:alert(1)');
      await expect(page.getByTestId('scraped-from-url').getByRole('link')).toHaveCount(0);
    });
  });
}
