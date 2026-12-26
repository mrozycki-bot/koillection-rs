import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

const ITEMS_SETTINGS = {
  label: 'Novels',
  displayMode: 'grid',
  sortingProperty: 'Pages',
  sortingType: 'number',
  sortingDirection: 'DESC',
  columns: ['Author', 'Pages'],
};
const CHILDREN_SETTINGS = {
  label: 'Shelves',
  displayMode: 'grid',
  sortingProperty: 'Room',
  sortingType: 'country',
  sortingDirection: 'DESC',
  columns: ['Room'],
};

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other forms and no display settings panel, so these run against koillection-rs only.
test.describe('@ui-partial-updates Saving a form changes only its own fields', () => {
  let client: ApiClient;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(user.username, user.password);
    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();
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

  /** Runs `action` and waits until the server has answered the update that it sends to `path`. */
  async function saveAndWait(page: Page, path: string, action: () => Promise<void>) {
    const [res] = await Promise.all([
      page.waitForResponse(
        (r) => r.url().endsWith(path) && ['PUT', 'PATCH'].includes(r.request().method())
      ),
      action(),
    ]);
    expect(res.status()).toBe(200);
  }

  async function createSubcollection() {
    const parent = await create('/api/collections', { title: 'Books' });
    const template = await create('/api/templates', { name: 'Book' });
    const collection = await create('/api/collections', {
      title: 'Sci-Fi',
      parent,
      itemsDefaultTemplate: template,
      childrenDisplayConfiguration: CHILDREN_SETTINGS,
      itemsDisplayConfiguration: ITEMS_SETTINGS,
    });
    return { parent, template, collection };
  }

  async function openSettings(page: Page, path: string, prefix: string) {
    await page.goto(path);
    await page.getByTestId(`${prefix}-display-config-btn`).click();
  }

  /** The form control next to a label that is not tied to it. */
  const field = (page: Page, label: string) =>
    page
      .locator('.form-group')
      .filter({ has: page.getByText(label, { exact: true }) })
      .locator('input, select');

  /** The settings of one list in the dialog of a collection. */
  async function dialogPart(page: Page, list: 'Items' | 'Subcollections') {
    const form = page.getByTestId('collection-display-config-form');
    await form.getByRole('button', { name: list, exact: true }).click();
    return form;
  }

  test('display settings of a subcollection keep its parent, template, columns and sorting @ui-partial-updates', async ({
    page,
  }) => {
    const { parent, template, collection } = await createSubcollection();

    await openSettings(page, collection.replace('/api', ''), 'collection');
    const items = await dialogPart(page, 'Items');
    await expect(items.getByLabel('Heading')).toHaveValue('Novels');
    await items.getByLabel('Show as').selectOption('list');
    await saveAndWait(page, collection, () =>
      page.getByRole('button', { name: 'Save display' }).click()
    );

    expect(await read(collection)).toMatchObject({
      parent,
      itemsDefaultTemplate: template,
      childrenDisplayConfiguration: CHILDREN_SETTINGS,
      itemsDisplayConfiguration: { ...ITEMS_SETTINGS, displayMode: 'list' },
    });
  });

  test('display settings of a collection clear headings and sorting @ui-partial-updates', async ({
    page,
  }) => {
    const { collection } = await createSubcollection();

    await openSettings(page, collection.replace('/api', ''), 'collection');
    const items = await dialogPart(page, 'Items');
    await expect(items.getByLabel('Heading')).toHaveValue('Novels');
    await items.getByLabel('Heading').fill('');
    await items.getByLabel('Sort by').selectOption('createdAt');
    await items.getByLabel('Sort by').selectOption('');
    await (await dialogPart(page, 'Subcollections')).getByLabel('Heading').fill('');
    await saveAndWait(page, collection, () =>
      page.getByRole('button', { name: 'Save display' }).click()
    );

    expect(await read(collection)).toMatchObject({
      childrenDisplayConfiguration: { ...CHILDREN_SETTINGS, label: null },
      // The type described the values of the old sorting property
      itemsDisplayConfiguration: {
        ...ITEMS_SETTINGS,
        label: null,
        sortingProperty: null,
        sortingType: null,
      },
    });
  });

  test('editing a collection keeps labels, sorting and columns @ui-partial-updates', async ({
    page,
  }) => {
    const { parent, template, collection } = await createSubcollection();

    await page.goto(`${collection.replace('/api', '')}/edit`);
    await expect(page.getByTestId('collection-title-input')).toHaveValue('Sci-Fi');
    await page.getByTestId('collection-title-input').fill('Science fiction');
    await page.getByTestId('collection-submit').click();
    await expect(page.getByTestId('collection-title')).toContainText('Science fiction');
    expect(await read(collection)).toMatchObject({
      title: 'Science fiction',
      parent,
      itemsDefaultTemplate: template,
      childrenDisplayConfiguration: CHILDREN_SETTINGS,
      itemsDisplayConfiguration: ITEMS_SETTINGS,
    });

    // The mode in this form is the mode of the items only
    await page.goto(`${collection.replace('/api', '')}/edit`);
    await expect(page.getByTestId('collection-title-input')).toHaveValue('Science fiction');
    await page.getByTestId('collection-display-mode-select').selectOption('list');
    await page.getByTestId('collection-submit').click();
    await expect(page.getByTestId('collection-title')).toBeVisible();
    expect(await read(collection)).toMatchObject({
      childrenDisplayConfiguration: CHILDREN_SETTINGS,
      itemsDisplayConfiguration: { ...ITEMS_SETTINGS, displayMode: 'list' },
    });
  });

  test('a new collection keeps the default settings apart from the items mode @ui-partial-updates', async ({
    page,
  }) => {
    const id = await createAdapter(page).createCollection({ title: 'Games', displayMode: 'list' });
    const defaults = { sortingType: 'text', columns: [] };
    expect(await read(`/api/collections/${id}`)).toMatchObject({
      childrenDisplayConfiguration: { ...defaults, displayMode: 'grid' },
      itemsDisplayConfiguration: { ...defaults, displayMode: 'list' },
    });
  });

  test('root and tag display settings keep columns and sorting, and can clear them @ui-partial-updates', async ({
    page,
  }) => {
    const tag = await create('/api/tags', { label: 'space' });
    const roots = await read('/api/me/display-configurations');
    const tagSettings = await read(`${tag}/display-configuration`);
    const labels = { heading: 'Heading', mode: 'Show as', sorting: 'Sort by' };
    const pages = [
      { path: '/collections', prefix: 'root', id: roots.collections.id, labels },
      { path: '/wishlists', prefix: 'wishlists', id: roots.wishlists.id, labels },
      { path: '/albums', prefix: 'albums', id: roots.albums.id, labels },
      { path: tag.replace('/api', ''), prefix: 'tag', id: tagSettings.id },
    ];

    const oldLabels = { heading: 'Section Heading', mode: 'Display Mode', sorting: 'Sort By' };
    for (const { path, prefix, id, labels } of pages) {
      const { heading, mode, sorting } = labels ?? oldLabels;
      const control = (label: string) =>
        labels
          ? page.getByTestId(`${prefix}-display-config-form`).getByLabel(label)
          : field(page, label);
      const config = `/api/display-configurations/${id}`;
      expect((await client.patch(config, ITEMS_SETTINGS)).status()).toBe(200);

      await openSettings(page, path, prefix);
      await expect(control(heading)).toHaveValue('Novels');
      await control(mode).selectOption('list');
      await saveAndWait(page, config, () =>
        page.getByRole('button', { name: /^Save/ }).click()
      );
      expect(await read(config), `${path} keeps`).toMatchObject({
        ...ITEMS_SETTINGS,
        displayMode: 'list',
      });

      await openSettings(page, path, prefix);
      await expect(control(heading)).toHaveValue('Novels');
      await control(heading).fill('');
      await control(sorting).selectOption({ index: 1 });
      await control(sorting).selectOption('');
      await saveAndWait(page, config, () =>
        page.getByRole('button', { name: /^Save/ }).click()
      );
      expect(await read(config), `${path} clears`).toMatchObject({
        ...ITEMS_SETTINGS,
        displayMode: 'list',
        label: null,
        sortingProperty: null,
        sortingType: null,
      });
    }
  });

  test('emptying optional fields in the edit forms clears them @ui-partial-updates', async ({
    page,
  }) => {
    const parentCollection = await create('/api/collections', { title: 'Books' });
    const template = await create('/api/templates', { name: 'Book' });
    const category = await create('/api/tag_categories', {
      label: 'Genre',
      description: 'Kinds of books',
    });
    const wishlist = await create('/api/wishlists', { name: 'Wanted' });
    const album = await create('/api/albums', { title: 'Trips' });
    const forms = [
      {
        path: await create('/api/collections', {
          title: 'Sci-Fi',
          parent: parentCollection,
          itemsDefaultTemplate: template,
        }),
        route: 'collections',
        form: 'collection',
        selects: { parent: 'parent', itemsDefaultTemplate: 'template' },
        inputs: {},
      },
      {
        path: await create('/api/items', {
          name: 'Dune',
          collection: parentCollection,
          description: 'A novel',
        }),
        route: 'items',
        form: 'item',
        selects: {},
        inputs: { description: 'description' },
      },
      {
        path: await create('/api/tags', { label: 'space', description: 'In space', category }),
        route: 'tags',
        form: 'tag',
        selects: { category: 'category' },
        inputs: { description: 'description' },
      },
      {
        path: category,
        route: 'tag-categories',
        form: 'tag-category',
        selects: {},
        inputs: { description: 'description' },
      },
      {
        path: await create('/api/wishlists', { name: 'Soon', parent: wishlist }),
        route: 'wishlists',
        form: 'wishlist',
        selects: { parent: 'parent' },
        inputs: {},
      },
      {
        path: await create('/api/wishes', {
          name: 'Vinyl',
          wishlist,
          url: 'https://example.com/vinyl',
          price: '45.00',
          currency: 'EUR',
          comment: 'First pressing',
        }),
        route: 'wishes',
        form: 'wish',
        selects: {},
        inputs: { url: 'url', price: 'price', currency: 'currency', comment: 'comment' },
      },
      {
        path: await create('/api/albums', { title: 'Rome', parent: album }),
        route: 'albums',
        form: 'album',
        selects: { parent: 'parent' },
        inputs: {},
      },
      {
        path: await create('/api/photos', {
          title: 'Forum',
          album,
          comment: 'At noon',
          place: 'Rome',
          takenAt: '2024-05-01',
        }),
        route: 'photos',
        form: 'photo',
        selects: {},
        inputs: { comment: 'comment', place: 'place', takenAt: 'taken-at' },
      },
    ];

    for (const { path, route, form, selects, inputs } of forms) {
      await page.goto(`/${route}/${path.split('/').pop()}/edit`);
      for (const name of Object.values(selects)) {
        const select = page.getByTestId(`${form}-${name}-select`);
        await expect(select).not.toHaveValue('');
        await select.selectOption('');
      }
      for (const name of Object.values(inputs)) {
        const input = page.getByTestId(`${form}-${name}-input`);
        await expect(input).not.toHaveValue('');
        await input.fill('');
      }
      await saveAndWait(page, path, () => page.getByTestId(`${form}-submit`).click());

      const cleared = [...Object.keys(selects), ...Object.keys(inputs)].map((key) => [key, null]);
      expect(await read(path), path).toMatchObject(Object.fromEntries(cleared));
    }
  });
});
