import { test, expect, Page, Route } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, uuidv7 } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';
import { createAdapter } from '../../adapters';
import { createTestPng } from '../../fixtures/media';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP renders its forms on the server, so these failures exist only in koillection-rs.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-form-safety Forms never lose data that they did not load or change', () => {
    let client: ApiClient;
    let userId: string;
    let collection: string;

    test.beforeEach(async ({ page, request }) => {
      await resetDatabase();
      const user = await seedUser({ username: 'alice', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
      userId = user.id;
      client = new ApiClient(request);
      await client.authenticate(user.username, user.password);
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
      collection = await create('/api/collections', { title: 'Books' });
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

    const labels = async (path: string) =>
      (await read(`${path}?itemsPerPage=1000`)).map((e: { label: string }) => e.label).sort();
    const data = async (item: string) =>
      Object.fromEntries(
        (await read(`${item}/data?itemsPerPage=1000`)).map(
          (d: { label: string; value: string | null }) => [d.label, d.value]
        )
      );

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

    /** An item with tags, a related item and custom fields. */
    async function createDune() {
      const messiah = await create('/api/items', { name: 'Dune Messiah', collection });
      const tags = [
        await create('/api/tags', { label: 'space' }),
        await create('/api/tags', { label: 'desert' }),
      ];
      const item = await create('/api/items', {
        name: 'Dune',
        collection,
        tags,
        relatedItems: [messiah],
      });
      await create('/api/data', {
        item,
        type: 'list',
        label: 'Authors',
        value: '["A, B","C"]',
        position: 0,
      });
      await create('/api/data', { item, type: 'text', label: 'Notes', value: 'Signed', position: 1 });
      return item;
    }

    async function expectDuneComplete(item: string, name: string) {
      expect(await read(item)).toMatchObject({ name });
      expect(await labels(`${item}/tags`)).toEqual(['desert', 'space']);
      expect(await read(`${item}/related_items`)).toHaveLength(1);
      expect(await data(item)).toEqual({ Authors: '["A, B","C"]', Notes: 'Signed' });
    }

    async function renameItem(page: Page, name: string) {
      await page.getByTestId('item-name-input').fill(name);
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
    }

    const editPage = (path: string) => `${path.replace('/api', '')}/edit`;

    test('an item cannot be edited until everything is loaded @ui-form-safety', async ({ page }) => {
      const item = await createDune();
      const parts = [item, `${item}/data?*`, `${item}/tags?*`, `${item}/related_items?*`];

      for (const [i, part] of parts.entries()) {
        await page.route(`**${part}`, fail);
        await page.goto(editPage(item));
        await expect(page.getByTestId('form-load-error'), part).toContainText('Disk is on fire');
        await expect(page.getByTestId('item-form')).toHaveCount(0);

        await page.unroute(`**${part}`);
        await page.getByTestId('form-load-retry').click();
        await renameItem(page, `Dune ${i}`);
        await expectDuneComplete(item, `Dune ${i}`);
      }
    });

    test('a slow answer delays the form instead of emptying fields @ui-form-safety', async ({
      page,
    }) => {
      const item = await createDune();
      let answer = () => {};
      const waiting = new Promise<void>((resolve) => (answer = resolve));
      await page.route(`**${item}/tags?*`, async (route) => {
        await waiting;
        await route.continue();
      });

      const requested = page.waitForRequest(`**${item}/tags?*`);
      await page.goto(editPage(item));
      await requested;
      await expect(page.getByTestId('form-loading')).toBeVisible();
      await expect(page.getByTestId('item-form')).toHaveCount(0);

      answer();
      await renameItem(page, 'Arrakis');
      await expectDuneComplete(item, 'Arrakis');
    });

    test('an answer for a form that was left does not appear in the next one @ui-form-safety', async ({
      page,
    }) => {
      const dune = await createDune();
      const other = await create('/api/items', { name: 'Neuromancer', collection });
      let answer = () => {};
      const waiting = new Promise<void>((resolve) => (answer = resolve));
      await page.route(`**${dune}/related_items?*`, async (route) => {
        await waiting;
        await route.continue();
      });

      // Both forms belong to the history of one page, so that the app switches between them
      await page.goto(editPage(other));
      await expect(page.getByTestId('item-name-input')).toHaveValue('Neuromancer');
      const requested = page.waitForRequest(`**${dune}/related_items?*`);
      await page.evaluate((url) => {
        history.pushState(null, '', url);
        window.dispatchEvent(new PopStateEvent('popstate'));
      }, editPage(dune));
      await requested;
      await page.goBack();
      await expect(page.getByTestId('item-name-input')).toHaveValue('Neuromancer');

      const answered = page.waitForResponse(`**${dune}/related_items?*`);
      answer();
      await answered;
      await expect(page.getByTestId('item-name-input')).toHaveValue('Neuromancer');
      await renameItem(page, 'Count Zero');
      expect(await read(other)).toMatchObject({ name: 'Count Zero' });
      expect(await read(`${other}/related_items`)).toEqual([]);
      await expectDuneComplete(dune, 'Dune');
    });

    test('201 tags survive a rename and an added tag @ui-form-safety', async ({ page }) => {
      const tags = [];
      for (let i = 0; i < 201; i++) {
        tags.push(await create('/api/tags', { label: `tag ${String(i).padStart(3, '0')}` }));
      }
      const item = await create('/api/items', { name: 'Dune', collection, tags });

      await page.goto(editPage(item));
      const [patch] = await Promise.all([
        page.waitForRequest((r) => r.method() === 'PATCH' && r.url().endsWith(item)),
        renameItem(page, 'Arrakis'),
      ]);
      expect(patch.postDataJSON()).toEqual({ name: 'Arrakis' });
      expect(await labels(`${item}/tags`)).toHaveLength(201);

      await page.goto(editPage(item));
      await page.getByTestId('item-tags-input').fill('one more');
      await page.getByTestId('item-tags-input').press('Enter');
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
      expect(await labels(`${item}/tags`)).toHaveLength(202);
    });

    test('the last tag and the last related item can be removed @ui-form-safety', async ({
      page,
    }) => {
      const item = await createDune();
      await page.goto(editPage(item));
      for (const list of ['item-selected-tags', 'item-selected-related']) {
        const remove = page.getByTestId(list).getByRole('button');
        await expect(remove.first()).toBeVisible();
        while ((await remove.count()) > 0) {
          await remove.first().click();
        }
      }
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();

      expect(await read(`${item}/tags`)).toEqual([]);
      expect(await read(`${item}/related_items`)).toEqual([]);
      expect(await data(item)).toEqual({ Authors: '["A, B","C"]', Notes: 'Signed' });
    });

    test('lists are edited entry by entry and stay unchanged otherwise @ui-form-safety', async ({
      page,
    }) => {
      const item = await create('/api/items', { name: 'Dune', collection });
      const values = {
        Authors: '["A, B","C"]',
        Spaced: '[ "x" ,  " y ", "x" ]',
        Numbers: '[1, 2.50]',
        Object: '{"b": 1, "a": 2}',
        Plain: 'Red; Blue',
      };
      for (const [position, [label, value]] of Object.entries(values).entries()) {
        // The API refuses text that is not JSON, but older data may contain it
        await getPool().query(
          `INSERT INTO koi_datum (id, owner_id, item_id, type, label, value, position, visibility,
             final_visibility, created_at)
           VALUES ($1, $2, $3, 'list', $4, $5, $6, 'public', 'public', NOW())`,
          [uuidv7(), userId, item.split('/').pop(), label, value, position]
        );
      }

      await page.goto(editPage(item));
      await renameItem(page, 'Arrakis');
      expect(await data(item)).toEqual(values);

      await page.goto(editPage(item));
      await expect(page.getByTestId('datum-value-0-0')).toHaveValue('A, B');
      await expect(page.getByTestId('datum-readonly-2')).toContainText('[1, 2.50]');
      await expect(page.getByTestId('datum-readonly-3')).toContainText('{"b": 1, "a": 2}');
      await expect(page.getByTestId('datum-value-4-0')).toHaveValue('Red; Blue');
      await page.getByTestId('datum-list-add-0').click();
      await page.getByTestId('datum-value-0-2').fill('D, E');
      await page.getByTestId('datum-list-up-0-2').click();
      await page.getByTestId('datum-list-remove-0-2').click();
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
      expect(await data(item)).toEqual({ ...values, Authors: '["A, B","D, E"]' });
    });

    test('loading a template keeps what was typed in the meantime @ui-form-safety', async ({
      page,
    }) => {
      const item = await createDune();
      const template = await create('/api/templates', { name: 'Book' });
      await create('/api/fields', { template, name: 'Pages', type: 'number', position: 0 });
      await create('/api/fields', { template, name: 'Notes', type: 'text', position: 1 });
      let answer = () => {};
      const waiting = new Promise<void>((resolve) => (answer = resolve));
      await page.route(`**${template}/fields?*`, async (route) => {
        await waiting;
        await route.continue();
      });

      await page.goto(editPage(item));
      await page.getByTestId('datum-load-template-select').selectOption({ label: 'Book' });
      const requested = page.waitForRequest(`**${template}/fields?*`);
      await page.getByTestId('datum-load-template-btn').click();
      await requested;
      await page.getByTestId('datum-value-1').fill('Signed twice');
      answer();
      await expect(page.getByTestId('datum-label-2')).toHaveValue('Pages');
      await expect(page.getByTestId('datum-value-1')).toHaveValue('Signed twice');
      await page.getByTestId('datum-value-2').fill('412');
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();

      expect(await data(item)).toEqual({
        Authors: '["A, B","C"]',
        Notes: 'Signed twice',
        Pages: '412',
      });
    });

    test('scraped lists keep commas and empty values erase nothing @ui-form-safety', async ({
      page,
    }) => {
      const item = await createDune();
      await create('/api/scrapers', {
        name: 'Shop',
        type: 'item',
        contentType: 'html',
        dataPaths: [],
      });
      await page.route('**/api/scrapers/*/scrape', (route) =>
        route.fulfill({
          json: {
            name: ' ',
            image: null,
            imageDataUrl: null,
            price: null,
            scrapedUrl: null,
            data: [
              { label: 'authors', type: 'list', value: '["Herbert, F."]', imageUrl: null, position: 0 },
              { label: 'Notes', type: 'text', value: '', imageUrl: null, position: 1 },
            ],
          },
        })
      );

      await page.goto(editPage(item));
      await page.getByTestId('scrape-toggle-btn').click();
      await page.getByTestId('scrape-url-input').fill('https://example.com/dune');
      await page.getByTestId('scrape-submit-btn').click();
      await expect(page.getByTestId('datum-value-0-0')).toHaveValue('Herbert, F.');
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();

      expect(await read(item)).toMatchObject({ name: 'Dune' });
      expect(await data(item)).toEqual({ Authors: '["Herbert, F."]', Notes: 'Signed' });
    });

    test('selected values that left their choice list are kept @ui-form-safety', async ({ page }) => {
      const choiceList = await create('/api/choice_lists', {
        name: 'Condition',
        choices: ['Mint', 'Good', 'Poor'],
      });
      const item = await create('/api/items', { name: 'Dune', collection });
      await create('/api/data', {
        item,
        type: 'choice-list',
        label: 'State',
        value: '["Mint","Poor"]',
        choiceList,
        position: 0,
      });
      const res = await client.patch(choiceList, { choices: ['Mint', 'Good'] });
      expect(res.status()).toBe(200);

      await page.goto(editPage(item));
      await expect(page.getByLabel('Poor')).toBeChecked();
      await page.getByLabel('Good').check();
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
      expect(JSON.parse((await data(item)).State)).toEqual(['Mint', 'Poor', 'Good']);
    });

    test('retrying a failed create makes one item @ui-form-safety', async ({ page }) => {
      const png = { name: 'cover.png', mimeType: 'image/png', buffer: createTestPng(40, 40) };
      await page.goto(`${collection.replace('/api', '')}/items/add`);
      await page.getByTestId('item-name-input').fill('Dune');
      await page.getByTestId('item-tags-input').fill('space');
      await page.getByTestId('item-tags-input').press('Enter');
      await page.getByTestId('item-image-input').setInputFiles(png);
      for (const [i, label] of ['Pages', 'Notes'].entries()) {
        await page.getByTestId('datum-add-btn').click();
        await page.getByTestId(`datum-label-${i}`).fill(label);
        await page.getByTestId(`datum-value-${i}`).fill(`${label} value`);
      }
      const submit = page.getByTestId('item-submit');
      const error = page.getByTestId('item-form-error');

      await page.route('**/api/items', fail);
      await submit.click();
      await expect(error).toContainText('Disk is on fire');
      await page.unroute('**/api/items');

      await page.route('**/api/items/*/image', fail);
      await submit.click();
      await expect(error).toContainText('image');
      await page.unroute('**/api/items/*/image');

      let posts = 0;
      await page.route('**/api/data', (route) => (++posts === 2 ? fail(route) : route.continue()));
      await submit.click();
      await expect(error).toContainText('Notes');

      await submit.click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
      const items = await read(`${collection}/items`);
      expect(items).toHaveLength(1);
      expect(items[0].image).toBeTruthy();
      expect(await labels('/api/tags')).toEqual(['space']);
      expect(await data(`/api/items/${items[0].id}`)).toEqual({
        Pages: 'Pages value',
        Notes: 'Notes value',
      });
    });

    test('a field that is already gone does not block saving @ui-form-safety', async ({ page }) => {
      const item = await createDune();
      const [authors] = await read(`${item}/data`);
      await page.goto(editPage(item));
      await page.getByTestId('datum-remove-0').click();
      expect((await client.delete(`/api/data/${authors.id}`)).status()).toBe(204);
      await page.getByTestId('item-submit').click();
      await expect(page.getByTestId('item-detail')).toBeVisible();
      expect(await data(item)).toEqual({ Notes: 'Signed' });
    });

    test('a failed list of collections warns but does not block @ui-form-safety', async ({
      page,
    }) => {
      const item = await createDune();
      await page.route('**/api/collections?*', fail);
      await page.goto(editPage(item));
      await expect(page.getByTestId('form-warning')).toContainText('collections');
      await renameItem(page, 'Arrakis');
      expect(await read(item)).toMatchObject({ name: 'Arrakis', collection });
      await expectDuneComplete(item, 'Arrakis');
    });

    test('settings and profile are not saved from defaults @ui-form-safety', async ({ page }) => {
      const before = { theme: 'dark', firstDayOfWeek: 0, tagsFeatureEnabled: false, timezone: 'Asia/Dubai' };
      expect((await client.patch('/api/me', before)).status()).toBe(200);

      for (const [form, change] of [
        ['settings', () => page.getByTestId('settings-search-display-mode').selectOption('list')],
        ['profile', () => page.getByTestId('profile-currency-select').selectOption('USD')],
      ] as const) {
        await page.route('**/api/me', fail);
        await page.goto(`/${form}`);
        await expect(page.getByTestId('form-load-error')).toContainText('Disk is on fire');
        await expect(page.getByTestId(`${form}-form`)).toHaveCount(0);
        await page.unroute('**/api/me');
        await page.getByTestId('form-load-retry').click();
        await change();
        await page.getByTestId(`${form}-submit`).click();
        await expect(page.getByTestId(`${form}-success`)).toBeVisible();
        expect(await read('/api/me')).toMatchObject(before);
      }
      expect(await read('/api/me')).toMatchObject({ searchResultsDisplayMode: 'list', currency: 'USD' });
      await expect(page.getByTestId('profile-timezone-select')).toHaveValue('Asia/Dubai');
    });

    test('no edit form opens after a failed load @ui-form-safety', async ({ page }) => {
      const template = await create('/api/templates', { name: 'Book' });
      const wishlist = await create('/api/wishlists', { name: 'Wanted' });
      const album = await create('/api/albums', { title: 'Trips' });
      const category = await create('/api/tag_categories', { label: 'Genre' });
      const choiceList = await create('/api/choice_lists', { name: 'State', choices: ['Mint'] });
      const scraper = await create('/api/scrapers', {
        name: 'Shop',
        type: 'item',
        contentType: 'html',
        dataPaths: [],
      });
      const id = (path: string) => path.split('/').pop();
      const forms = [
        { url: editPage(collection), api: collection, form: 'collection-form' },
        { url: editPage(collection), api: `${collection}/data?*`, form: 'collection-form' },
        { url: editPage(template), api: template, form: 'template-form' },
        { url: editPage(template), api: `${template}/fields?*`, form: 'template-form' },
        { url: `/choice-lists/${id(choiceList)}/edit`, api: choiceList, form: 'choice-list-form' },
        { url: `/tag-categories/${id(category)}/edit`, api: category, form: 'tag-category-form' },
        ...['tag', 'wishlist', 'wish', 'album', 'photo'].map((form) => ({ form: `${form}-form` })),
        { url: editPage(scraper), api: scraper, form: 'scraper-form' },
        { url: `/admin/users/${userId}/edit`, api: `/api/admin/users/${userId}`, form: 'admin-user-form' },
        { url: '/admin/configuration', api: '/api/admin/configuration', form: 'admin-config-form' },
      ];
      const others: Record<string, string> = {
        'tag-form': await create('/api/tags', { label: 'space' }),
        'wishlist-form': wishlist,
        'wish-form': await create('/api/wishes', { name: 'Vinyl', wishlist }),
        'album-form': album,
        'photo-form': await create('/api/photos', { title: 'Forum', album }),
      };

      for (const entry of forms) {
        const api = 'api' in entry ? entry.api : others[entry.form];
        const url = 'url' in entry ? entry.url : editPage(api);
        await page.route(`**${api}`, fail);
        await page.goto(url);
        await expect(page.getByTestId('form-load-error'), api).toContainText('Disk is on fire');
        await expect(page.getByTestId(entry.form)).toHaveCount(0);
        await page.unroute(`**${api}`);
        await page.getByTestId('form-load-retry').click();
        await expect(page.getByTestId(entry.form)).toBeVisible();
      }
    });

    test('failed image uploads are shown and can be retried @ui-form-safety', async ({ page }) => {
      const png = { name: 'cover.png', mimeType: 'image/png', buffer: createTestPng(40, 40) };
      const wishlist = await create('/api/wishlists', { name: 'Wanted' });
      const forms = [
        { form: 'collection', route: 'collections', list: '/api/collections', name: 'title', url: '/collections/add' },
        { form: 'tag', route: 'tags', list: '/api/tags', name: 'label', url: '/tags/add' },
        { form: 'wishlist', route: 'wishlists', list: '/api/wishlists', name: 'name', url: '/wishlists/add' },
        {
          form: 'wish',
          route: 'wishes',
          list: `${wishlist}/wishes`,
          name: 'name',
          url: `${wishlist.replace('/api', '')}/wishes/add`,
        },
        { form: 'album', route: 'albums', list: '/api/albums', name: 'title', url: '/albums/add' },
      ];

      for (const { form, route, list, name, url } of forms) {
        await page.goto(url);
        await page.getByTestId(`${form}-${name}-input`).fill('New');
        await page.getByTestId(`${form}-image-input`).setInputFiles(png);
        await page.route(`**/api/${route}/*/image`, fail);
        await page.getByTestId(`${form}-submit`).click();
        await expect(page.getByTestId(`${form}-form-error`)).toContainText('Disk is on fire');

        await page.unroute(`**/api/${route}/*/image`);
        await page.getByTestId(`${form}-submit`).click();
        await expect(page.getByTestId(`${form}-form`)).toHaveCount(0);
        const created = (await read(list)).filter((e: Record<string, string>) => e[name] === 'New');
        expect(created, form).toHaveLength(1);
        expect(created[0].image, form).toBeTruthy();
      }
    });
  });
}
