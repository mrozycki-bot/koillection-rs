import { test, expect, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserFeatures,
  getPool,
  closePool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other markup, no notice about loans and no way from one image to the next.
test.describe('@ui-item-page The page of an item', () => {
  let alice: SeededUser;
  let client: ApiClient;
  let item: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const collection = await create('/api/collections', { title: 'Records', visibility: 'public' });
    item = await create('/api/items', { name: 'Slow Weather', collection, visibility: 'public' });
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  let position = 0;
  const field = (type: string, label: string, value: string | null = null, extra = {}) =>
    create('/api/data', { item, type, label, value, position: ++position, visibility: 'public', ...extra });

  /** Gives the item and its field a picture of their own. */
  async function addPictures(datum: string) {
    const png = `data:image/png;base64,${createTestPng(400, 300).toString('base64')}`;
    // The server never sees these paths
    await getPool().query("UPDATE koi_item SET image = 'uploads/front.png' WHERE id = $1", [item]);
    await getPool().query("UPDATE koi_datum SET image = 'uploads/back.png' WHERE id = $1", [datum]);
    return async (page: Page) =>
      page.route('**/uploads/*.png', (route) =>
        route.fulfill({ contentType: 'image/png', body: Buffer.from(png.split(',')[1], 'base64') })
      );
  }

  const row = (page: Page, id: string) => page.getByTestId(`datum-${id}`);
  const width = (page: Page) => page.locator('html').evaluate((html) => html.scrollWidth);

  test('all types of fields are shown in their order @ui-item-page', async ({ page }) => {
    const list = await create('/api/choice_lists', { name: 'Grade', choices: ['Mint', 'Good'] });
    const shown: [string, string, string | null, string | RegExp, object?][] = [
      ['text', 'Artist', 'Nine Bridges', 'Nine Bridges'],
      ['number', 'Year', '1961', '1961'],
      ['rating', 'Rating', '7', '7/10'],
      ['price', 'Paid', '8.5', '€8.50', { currency: 'EUR' }],
      ['country', 'Country', 'PL', /Poland$/],
      ['section', 'Pressing', null, ''],
      ['date', 'Bought', '2024-03-01', '2024-03-01'],
      ['list', 'Tracks', '["Opening","Return"]', 'OpeningReturn'],
      ['choice-list', 'Grade', '["Mint"]', 'Mint', { choiceList: `/api/choice_lists/${list}` }],
      ['checkbox', 'Sleeve', '1', 'Yes'],
      ['checkbox', 'Poster', '0', 'No'],
      ['blank-line', 'Gap', null, ''],
      ['link', 'Shop', 'https://shop.example/a', 'https://shop.example/a'],
      ['textarea', 'Notes', 'One\nTwo', 'One\nTwo'],
      ['markdown', 'Report', '**Clean**', 'Clean'],
      ['image', 'Back', null, 'No image uploaded'],
      ['sign', 'Signed by', null, 'No image uploaded'],
      ['file', 'Receipt', null, 'No file uploaded'],
      ['video', 'Clip', null, 'No video uploaded'],
    ];
    const ids: string[] = [];
    for (const [type, label, value, , extra] of shown) ids.push(await field(type, label, value, extra));
    await page.goto(`/items/${item}`);
    const fields = page.getByTestId('datum-list');
    await expect(fields.getByTestId(/^datum-/)).toHaveCount(ids.length);
    expect(
      await fields.getByTestId(/^datum-/).evaluateAll((all) => all.map((e) => e.dataset.testid))
    ).toEqual(ids.map((id) => `datum-${id}`));
    for (const [i, [type, label, , text]] of shown.entries()) {
      const place = row(page, ids[i]);
      if (type === 'section') {
        await expect(fields.getByRole('heading')).toHaveText(label);
      } else if (type === 'blank-line') {
        await expect(place).toHaveText('');
      } else {
        await expect(place.locator('dt')).toHaveText(label);
        await expect(place.locator('dd')).toHaveText(text);
      }
    }
    await expect(row(page, ids[2]).getByRole('img')).toHaveAccessibleName('7 of 10');

    await page.setViewportSize({ width: 360, height: 760 });
    expect(await width(page)).toBe(360);
  });

  test('an item that could not be loaded can be tried again @ui-item-page', async ({ page }) => {
    await page.route(`**/api/items/${item}`, (route) => route.abort());
    await page.goto(`/items/${item}`);
    await expect(page.getByRole('alert')).toContainText('The item could not be loaded');
    await page.unroute(`**/api/items/${item}`);
    await page.getByRole('button', { name: 'Try again' }).click();
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    await expect(page.getByRole('alert')).toHaveCount(0);
  });

  test('an open loan can be ended here @ui-item-page', async ({ page }) => {
    const loan = { item: `/api/items/${item}`, lentAt: '2026-11-03' };
    await create('/api/loans', { ...loan, lentTo: 'Bob', returnedAt: '2026-11-04' });
    const open = await create('/api/loans', { ...loan, lentTo: 'Marta' });
    await page.goto(`/items/${item}`);
    const notice = page.getByTestId('item-open-loan');
    await expect(notice).toHaveCount(1);
    await expect(notice).toContainText('Lent to Marta since 2026-11-03');

    await page.route('**/return', (route) => route.abort());
    await notice.getByRole('button', { name: 'Mark as returned' }).click();
    await expect(page.getByRole('alert')).toContainText('could not be marked as returned');
    await expect(notice).toHaveCount(1);
    await page.unroute('**/return');
    await notice.getByRole('button', { name: 'Mark as returned' }).click();
    await expect(notice).toHaveCount(0);
    await expect(page.getByRole('alert')).toHaveCount(0);
    const saved = await (await client.get(`/api/loans/${open}`, 'application/json')).json();
    expect(saved.returnedAt).not.toBeNull();

    await create('/api/loans', { ...loan, lentTo: 'Dora' });
    await page.reload();
    await expect(notice).toBeVisible();
    await setUserFeatures('alice', ['loans'], false);
    await page.reload();
    await expect(page.getByTestId('edit-item-btn')).toBeVisible();
    await expect(notice).toHaveCount(0);
  });

  test('all images can be seen one after the other @ui-item-page', async ({ page }) => {
    const back = await field('image', 'Back cover');
    await field('image', 'Nothing yet');
    const serve = await addPictures(back);
    await serve(page);
    await page.goto(`/items/${item}`);
    const viewer = page.getByTestId('item-lightbox');
    const title = viewer.getByRole('heading');
    const front = page.getByRole('button', { name: 'Enlarge the image of Slow Weather' });

    await front.click();
    await expect(title).toHaveText('Slow Weather');
    await expect(viewer.locator('img')).toHaveAttribute('src', '/uploads/front.png');
    await expect(viewer).toContainText('1 of 2');
    await viewer.getByRole('button', { name: 'Next' }).click();
    await expect(title).toHaveText('Back cover');
    await expect(viewer.locator('img')).toHaveAttribute('src', '/uploads/back.png');
    await viewer.getByRole('button', { name: 'Next' }).click();
    await expect(title).toHaveText('Slow Weather');
    await viewer.getByRole('button', { name: 'Previous' }).click();
    await expect(viewer).toContainText('2 of 2');

    await viewer.locator('img').click();
    await page.keyboard.press('ArrowRight');
    await expect(viewer).toContainText('1 of 2');
    await page.keyboard.press('ArrowLeft');
    await expect(viewer).toContainText('2 of 2');

    const box = (await viewer.locator('img').boundingBox())!;
    const y = box.y + box.height / 2;
    await page.mouse.move(box.x + box.width * 0.75, y);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.25, y, { steps: 4 });
    await page.mouse.up();
    await expect(viewer).toContainText('1 of 2');

    await page.keyboard.press('Escape');
    await expect(viewer).toBeHidden();
    await expect(front).toBeFocused();
    await page.keyboard.press('ArrowRight');
    await page.getByRole('button', { name: 'Enlarge Back cover' }).click();
    await expect(viewer).toContainText('2 of 2');
    await viewer.getByRole('button', { name: 'Close' }).click();
    await expect(viewer).toBeHidden();

    // Visitors can enlarge the images of fields too
    await page.goto(`/user/alice/items/${item}`);
    await page.getByRole('button', { name: 'Enlarge Back cover' }).click();
    await expect(page.getByTestId('datum-lightbox').getByRole('heading')).toHaveText('Back cover');
    await expect(page.getByTestId('datum-lightbox')).toContainText('2 of 2');
  });

  test('facts, tags, origin and related items are shown @ui-item-page', async ({ page }) => {
    const category = await create('/api/tag_categories', { label: 'Genre', color: 'd94b2b' });
    const tag = await create('/api/tags', {
      label: 'folk',
      category: `/api/tag_categories/${category}`,
    });
    const { collection } = await (await client.get(`/api/items/${item}`, 'application/json')).json();
    const other = await create('/api/items', { name: 'Coastline', collection });
    const res = await client.patch(`/api/items/${item}`, {
      quantity: 2,
      visibility: 'private',
      tags: [`/api/tags/${tag}`],
      relatedItems: [`/api/items/${other}`],
      scrapedFromUrl: 'https://shop.example/slow-weather',
    });
    expect(res.status(), await res.text()).toBe(200);
    await getPool().query("UPDATE koi_item SET created_at = '2026-10-02 12:00:00'");
    await page.goto(`/items/${item}`);
    await expect(page.getByTestId('item-quantity')).toHaveText('2 copies');
    await expect(page.locator('.facts')).toContainText('Private');
    await expect(page.getByTestId('item-tags').getByRole('link', { name: 'folk' })).toBeVisible();
    await expect(page.getByTestId('item-tags').locator('i')).toHaveCSS(
      'background-color',
      'rgb(217, 75, 43)'
    );
    const origin = page.getByTestId('item-origin');
    await expect(origin).toHaveText('Added on 2026-10-02. Read from shop.example/slow-weather.');
    await expect(origin.getByRole('link')).toHaveAttribute('href', 'https://shop.example/slow-weather');
    await page.getByTestId('item-related-items').getByRole('link', { name: 'Coastline' }).click();
    await expect(page.getByTestId('item-name')).toHaveText('Coastline');
    await expect(page.getByTestId('item-tags')).toHaveCount(0);
    await expect(page.getByTestId('datum-list')).toHaveCount(0);
  });
});
