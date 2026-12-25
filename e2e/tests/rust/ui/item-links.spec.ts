import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has the same links, but other markup.
test.describe('@ui-item-links Links to the previous and next item', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  async function logIn(page: Page) {
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  }

  const addCollection = (extra = {}) =>
    create('/api/collections', { title: 'Main', visibility: 'public', ...extra });
  const addItem = (collection: string, name: string, extra = {}) =>
    create('/api/items', { collection, name, visibility: 'public', ...extra });

  const links = (page: Page) => page.getByRole('navigation', { name: 'Previous and next item' });
  const previous = (page: Page) => links(page).locator('a[rel="prev"]');
  const next = (page: Page) => links(page).locator('a[rel="next"]');
  const title = (page: Page) => page.getByTestId('item-name');

  test('the owner goes through a collection and back @ui-item-links', async ({ page }) => {
    const main = await addCollection();
    const [a, b, c] = [await addItem(main, 'A'), await addItem(main, 'B'), await addItem(main, 'C')];
    await create('/api/data', { item: a, type: 'text', label: 'Only in A', value: 'x', visibility: 'public' });
    await logIn(page);
    await page.goto(`/items/${a}`);
    await expect(previous(page)).toHaveCount(0);
    await expect(next(page)).toHaveAccessibleName('Next item: B');
    await expect(page.getByText('Only in A')).toBeVisible();

    await next(page).click();
    await expect(page).toHaveURL(new RegExp(`/items/${b}$`));
    await expect(title(page)).toHaveText('B');
    await expect(page.getByText('Only in A')).toHaveCount(0);
    await expect(previous(page)).toHaveAttribute('title', 'A');
    await next(page).click();
    await expect(title(page)).toHaveText('C');
    await expect(previous(page)).toHaveAccessibleName('Previous item: B');
    await expect(next(page)).toHaveCount(0);
    await expect(page).toHaveURL(new RegExp(`/items/${c}$`));

    await page.goBack();
    await expect(title(page)).toHaveText('B');
    await previous(page).click();
    await expect(title(page)).toHaveText('A');

    await page.goto(`/items/${await addItem(await addCollection(), 'Alone')}`);
    await expect(title(page)).toHaveText('Alone');
    await expect(links(page)).toHaveCount(0);
  });

  test('a late answer for the item before is ignored @ui-item-links', async ({ page }) => {
    const main = await addCollection();
    const [a, b] = [await addItem(main, 'A'), await addItem(main, 'B')];
    await logIn(page);
    for (const [base, api, heading] of [
      ['/items', '/api/items', title(page)],
      ['/user/alice/items', '/api/shared/alice/items', page.locator('.page-header h2')],
    ] as const) {
      await page.goto(`${base}/${a}`);
      await next(page).click();
      await expect(heading).toHaveText('B');
      let release = () => {};
      const released = new Promise<void>((resolve) => (release = resolve));
      await page.route(`**${api}/${a}`, async (route) => {
        await released;
        await route.continue();
      });
      await previous(page).click();
      await expect(page.getByText('Loading item...')).toBeVisible();
      await expect(links(page)).toHaveCount(0);
      await page.goBack();
      await expect(heading).toHaveText('B');
      const answer = page.waitForResponse((res) => res.url().endsWith(`${api}/${a}`));
      release();
      await answer;
      await page.waitForTimeout(300);
      await expect(page).toHaveURL(new RegExp(`${base}/${b}$`));
      await expect(previous(page)).toHaveAttribute('title', 'A');
      await expect(heading).toHaveText('B');
      await page.unroute(`**${api}/${a}`);
    }
  });

  test('the item page works without its links @ui-item-links', async ({ page }) => {
    const main = await addCollection();
    const a = await addItem(main, 'A');
    await addItem(main, 'B');
    await logIn(page);
    await page.route('**/neighbours', (route) => route.fulfill({ status: 500, json: {} }));
    await page.goto(`/items/${a}`);
    await expect(title(page)).toHaveText('A');
    await expect(page.getByText('The previous and next item could not be loaded')).toBeVisible();
    await expect(links(page)).toHaveCount(0);
  });

  test('links work beyond the items that a list loads at once @ui-item-links', async ({ page }) => {
    const main = await addCollection();
    const ids = await insertMany('koi_item', alice.id, 250, (i) => ({
      name: numbered('Item', i),
      collection_id: main,
    }));
    await logIn(page);
    await page.goto(`/items/${ids[199]}`);
    await expect(previous(page)).toHaveAccessibleName('Previous item: Item 198');
    await next(page).click();
    await expect(title(page)).toHaveText('Item 200');
    await expect(next(page)).toHaveAccessibleName('Next item: Item 201');
  });

  test('visitors stay on the public pages @ui-item-links', async ({ page }) => {
    const tag = await create('/api/tags', { label: 'Tag', visibility: 'public' });
    const tags = [`/api/tags/${tag}`];
    const main = await addCollection({ itemsDisplayConfiguration: { sortingDirection: 'DESC' } });
    const a = await addItem(main, 'A', { tags });
    await addItem(main, 'B');
    await addItem(main, 'Hidden', { visibility: 'private', tags });
    const z = await addItem(main, 'Z', { tags });
    const heading = page.locator('.page-header h2');

    await page.goto(`/user/alice/collections/${main}`);
    await expect(page.locator('.entity-card .card-title')).toHaveText(['Z', 'B', 'A']);
    await page.goto(`/user/alice/items/${z}`);
    await expect(previous(page)).toHaveCount(0);
    await next(page).click();
    await expect(heading).toHaveText('B');
    await next(page).click();
    await expect(heading).toHaveText('A');
    await expect(next(page)).toHaveCount(0);
    await expect(page).toHaveURL(new RegExp(`/user/alice/items/${a}$`));

    const base = `/user/alice/tags/${tag}`;
    await page.goto(base);
    await expect(page.locator('.entity-card .card-title')).toHaveText(['A', 'Z']);
    await page.goto(`${base}/items/${a}`);
    await expect(previous(page)).toHaveCount(0);
    await next(page).click();
    await expect(heading).toHaveText('Z');
    await expect(page).toHaveURL(new RegExp(`${base}/items/${z}$`));
    await expect(next(page)).toHaveCount(0);
    await page.goBack();
    await expect(heading).toHaveText('A');
  });

  test('long names are shortened and fit on a narrow page @ui-item-links', async ({ page }) => {
    const main = await addCollection();
    const emoji = `A ${'👩‍👩‍👧é'.repeat(40)}`;
    const long = `C ${'very '.repeat(40)}long`;
    await addItem(main, emoji);
    const middle = await addItem(main, 'B');
    await addItem(main, long);
    await page.setViewportSize({ width: 375, height: 700 });
    await page.goto(`/user/alice/items/${middle}`);
    for (const [link, label, name] of [
      [previous(page), 'Previous item', emoji],
      [next(page), 'Next item', long],
    ] as const) {
      await expect(link).toHaveAccessibleName(`${label}: ${name}`);
      await expect(link).toHaveAttribute('title', name);
      const box = (await link.boundingBox())!;
      expect(box.x + box.width).toBeLessThanOrEqual(375);
      expect(box.height).toBeLessThan(45);
      const text = link.locator('span');
      expect(await text.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
    }
    expect(await links(page).evaluate((nav) => nav.scrollWidth <= nav.clientWidth)).toBe(true);
  });
});
