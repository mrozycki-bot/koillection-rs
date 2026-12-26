import { test, expect, Locator, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP also has this list mode, but other forms and markup. It shows "-" for a missing field.
test.describe('@ui-list-columns Tables show the chosen columns', () => {
  let alice: SeededUser;
  let bob: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    bob = await seedUser({ username: 'bob' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  const field = (
    parent: { item: string } | { collection: string },
    label: string,
    value: string,
    extra = {}
  ) => create('/api/data', { ...parent, label, value, type: 'text', visibility: 'public', ...extra });

  async function logIn(page: Page, user: SeededUser) {
    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();
  }

  const list = (columns: string[], extra = {}) => ({ displayMode: 'list', columns, ...extra });
  // Without the picture
  const heads = (table: Locator) => table.locator('th:not(.im)');
  const cells = (page: Page, row: string) => page.getByTestId(row).locator('td:not(.im)');
  const deleteRow = async (page: Page, name: string) => {
    await page.getByRole('button', { name: `Actions for ${name}` }).click();
    await page.locator('.menu-list').getByRole('button', { name: 'Delete' }).click();
  };
  const choices = (picker: Locator) => picker.locator('li');

  const noCounters = { showNumberOfChildren: false, showNumberOfItems: false };

  /** The settings of one list in the dialog. */
  async function displaySettings(page: Page, list: 'Items' | 'Subcollections') {
    const form = page.getByTestId('collection-display-config-form');
    await form.getByRole('button', { name: list, exact: true }).click();
    return form;
  }

  /** A collection with a subcollection and two items, of which only the first has fields. */
  async function addShelf(items = {}, children = {}) {
    const root = await create('/api/collections', {
      title: 'Books',
      visibility: 'public',
      itemsDisplayConfiguration: items,
      childrenDisplayConfiguration: children,
    });
    const child = await create('/api/collections', { title: 'Shelf', parent: root });
    const first = await create('/api/items', { name: 'Dune', quantity: 3, collection: root });
    const second = await create('/api/items', { name: 'Emma', collection: root });
    await field({ item: first }, 'Author', 'Frank Herbert');
    await field({ item: first }, 'Pages', '412', { type: 'number' });
    await field({ collection: child }, 'Room', 'Attic');
    await field({ collection: child }, 'Lamp', '1', { type: 'checkbox' });
    return { root, child, first, second };
  }

  test('lists with numbers show their entries, on pages and in tables @ui-list-columns', async ({
    page,
  }) => {
    const { root, first, second } = await addShelf(list(['Tags']));
    const values = [
      [first, '["Red, dark",2.50,-1]', ['Red, dark', '2.50', '-1']],
      [second, '["Red",null]', ['["Red",null]']],
    ] as const;
    const badges = (parent: Locator) => parent.locator('.entry-list li');
    const ids: string[] = [];
    for (const [item, value] of values) {
      const id = await field({ item }, 'Tags', '["Red"]', { type: 'list' });
      // The API does not accept such values
      await getPool().query('UPDATE koi_datum SET value = $2 WHERE id = $1', [id, value]);
      ids.push(id);
    }
    await logIn(page, alice);
    await page.goto(`/collections/${root}`);
    for (const [item, , entries] of values) {
      await expect(badges(page.getByTestId(`item-row-${item}`))).toHaveText([...entries]);
    }
    for (const [i, [item, , entries]] of values.entries()) {
      await page.goto(`/items/${item}`);
      await expect(badges(page.getByTestId(`datum-${ids[i]}`))).toHaveText([...entries]);
    }
  });

  test('columns are chosen and ordered with the keyboard @ui-list-columns', async ({ page }) => {
    const { root, child, first, second } = await addShelf(list(['Gone']), list([], noCounters));
    await logIn(page, alice);
    await page.goto(`/collections/${root}`);
    const items = page.getByTestId('items-list');
    // A chosen field that does not exist anymore stays, as in PHP
    await expect(heads(items)).toHaveText(['Name', 'Gone', 'Actions']);

    await page.getByTestId('collection-display-config-btn').click();
    const section = await displaySettings(page, 'Items');
    const picker = section.getByTestId('column-picker');
    await expect(choices(picker).locator('label')).toHaveText(['Gone', 'Author', 'Pages']);
    await picker.getByLabel('Pages', { exact: true }).focus();
    await page.keyboard.press('Space');
    await picker.getByLabel('Author', { exact: true }).focus();
    await page.keyboard.press('Space');
    await expect(choices(picker).locator('label')).toHaveText(['Gone', 'Pages', 'Author']);
    await expect(picker.getByLabel('Author', { exact: true })).toBeFocused();

    // The focus follows the column, and changes to the other button at the end of the list
    await picker.getByRole('button', { name: 'Move Author up' }).focus();
    await page.keyboard.press('Enter');
    await expect(choices(picker).locator('label')).toHaveText(['Gone', 'Author', 'Pages']);
    await expect(picker.getByRole('button', { name: 'Move Author up' })).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(choices(picker).locator('label')).toHaveText(['Author', 'Gone', 'Pages']);
    await expect(picker.getByRole('button', { name: 'Move Author up' })).toBeDisabled();
    await expect(picker.getByRole('button', { name: 'Move Author down' })).toBeFocused();
    await picker.getByRole('button', { name: 'Move Author down' }).click();
    await picker.getByRole('button', { name: 'Move Author down' }).click();
    await picker.getByLabel('Gone', { exact: true }).click();

    const children = await displaySettings(page, 'Subcollections');
    await children.getByLabel('Room').click();
    await children.getByLabel('Lamp').click();
    await page.getByRole('button', { name: 'Save display' }).click();

    await expect(heads(items)).toHaveText(['Name', 'Pages', 'Author', 'Actions']);
    await expect(cells(page, `item-row-${first}`)).toHaveText([
      'Dune', '412', 'Frank Herbert', 'Actions for Dune',
    ]);
    await expect(cells(page, `item-row-${second}`)).toHaveText([
      'Emma', '', '', 'Actions for Emma',
    ]);
    await expect(heads(page.getByTestId('collections-list'))).toHaveText([
      'Name', 'Room', 'Lamp', 'Visibility', 'Actions',
    ]);
    await expect(cells(page, `collection-row-${child}`)).toHaveText([
      'Shelf', 'Attic', 'Yes', 'Public', 'Actions for Shelf',
    ]);

    const { rows } = await getPool().query(
      `SELECT columns::text FROM koi_display_configuration WHERE display_mode = 'list'`
    );
    expect(rows.map((r) => r.columns).sort()).toEqual(['["Pages","Author"]', '["Room","Lamp"]']);
  });

  test('each switch hides its part @ui-list-columns', async ({ page }) => {
    const { root, first, second } = await addShelf(list([]), list([]));
    await client.patch(`/api/items/${second}`, { visibility: 'private' });
    await logIn(page, alice);
    await page.goto(`/collections/${root}`);
    const settings = page.getByTestId('collection-display-config-btn');
    const items = heads(page.getByTestId('items-list'));
    const children = heads(page.getByTestId('collections-list'));

    async function flip(list: 'Items' | 'Subcollections', label: string) {
      await settings.click();
      await (await displaySettings(page, list)).getByLabel(label, { exact: true }).click();
      await page.getByRole('button', { name: 'Save display' }).click();
    }
    await expect(items).toHaveText(['Name', 'Actions']);
    await flip('Items', 'Quantities');
    await expect(items).toHaveText(['Name', 'Quantity', 'Actions']);
    await expect(cells(page, `item-row-${first}`).nth(1)).toHaveText('3');
    // The visibility of an item is an icon next to its name
    const privateMark = page.getByTestId(`item-row-${second}`).getByText('Private');
    await expect(privateMark).toHaveCount(1);
    await flip('Items', 'Visibility');
    await expect(privateMark).toHaveCount(0);
    await flip('Items', 'Actions');
    await expect(items).toHaveText(['Name', 'Quantity']);

    await flip('Subcollections', 'Actions');
    await expect(children).toHaveText(['Name', 'Items', 'Subcollections', 'Visibility']);
    await flip('Subcollections', 'Visibility');
    await expect(children).toHaveText(['Name', 'Items', 'Subcollections']);

    await flip('Subcollections', 'Number of subcollections');
    await expect(children).toHaveText(['Name', 'Items']);
    await flip('Subcollections', 'Number of items');
    await expect(children).toHaveText(['Name']);
    const res = await client.get(`/api/collections/${root}`);
    expect(await res.json()).toMatchObject({
      childrenDisplayConfiguration: { showNumberOfChildren: false, showNumberOfItems: false },
    });
  });

  test('cards show the quantity only if it is switched on @ui-list-columns', async ({ page }) => {
    const { root, first } = await addShelf({ showItemQuantities: true });
    await logIn(page, alice);
    await page.goto(`/collections/${root}`);
    await expect(page.getByTestId(`item-card-${first}`)).toContainText('3 copies');
    await client.patch(`/api/collections/${root}`, {
      itemsDisplayConfiguration: { showItemQuantities: false },
    });
    await page.reload();
    await expect(page.getByTestId(`item-card-${first}`)).toContainText('Dune');
    await expect(page.getByTestId(`item-card-${first}`)).not.toContainText('3 copies');
  });

  test('root collections have columns and actions @ui-list-columns', async ({ page }) => {
    const { root } = await addShelf();
    await field({ collection: root }, 'Room', 'Cellar');
    // As older versions of PHP stored it
    await getPool().query(
      `UPDATE koi_display_configuration SET display_mode = 'list', columns = '{"3": "Room", "0": null}',
           show_number_of_children = false, show_number_of_items = false
       WHERE id = (SELECT collections_display_configuration_id FROM koi_user WHERE username = 'alice')`
    );
    await logIn(page, alice);
    await page.goto('/collections');
    await expect(cells(page, `collection-row-${root}`)).toHaveText([
      'Books', 'Cellar', 'Public', 'Actions for Books',
    ]);
    await page.getByRole('button', { name: 'Actions for Books' }).click();
    await expect(page.locator('.menu-list').getByRole('link', { name: 'Edit' })).toHaveAttribute(
      'href',
      `/collections/${root}/edit`
    );
    await page.getByTestId('root-display-config-btn').click();
    await expect(page.getByTestId('column-picker').getByLabel('Room', { exact: true })).toBeChecked();
    await page.getByRole('button', { name: 'Cancel' }).click();

    await deleteRow(page, 'Books');
    const dialog = page.getByTestId('confirm-dialog');
    await expect(dialog).toContainText('1 subcollection and 2 items');
    await dialog.getByRole('button', { name: 'Delete' }).click();
    await expect(page.getByTestId('collections-empty')).toBeVisible();
  });

  test('an item is deleted from the table @ui-list-columns', async ({ page }) => {
    const { root, first, second } = await addShelf(list([]));
    await logIn(page, alice);
    await page.goto(`/collections/${root}`);
    await deleteRow(page, 'Dune');
    await page.getByTestId('confirm-dialog').getByRole('button', { name: 'Delete' }).click();
    await expect(page.getByTestId(`item-row-${first}`)).toHaveCount(0);
    await expect(page.getByTestId(`item-row-${second}`)).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`/collections/${root}$`));
  });

  test('values have the format of their type @ui-list-columns', async ({ page }) => {
    const { root, first } = await addShelf();
    const choiceList = await create('/api/choice_lists', { name: 'State', choices: ['Mint'] });
    const values: [string, string, string | RegExp, object?][] = [
      ['date', '2026-03-09', '09/03/2026'],
      ['price', '1234.5', '€1,234.50', { currency: 'EUR' }],
      ['country', 'FR', /France/],
      ['rating', '7', ''],
      ['checkbox', '0', 'No'],
      ['list', '["Red, dark","Blue"]', 'Red, darkBlue'],
      ['choice-list', '["Mint"]', 'Mint', { choiceList }],
      ['link', 'https://example.com/a', 'https://example.com/a'],
      ['markdown', '**bold** <b>', 'bold <b>'],
      ['textarea', 'one\ntwo', /one\s+two/],
    ];
    for (const [type, value, , extra] of values) {
      await field({ item: first }, type, value, { type, ...extra });
    }
    // Legacy PHP accepts any link
    await insertMany('koi_datum', alice.id, 1, () => ({
      item_id: first,
      type: 'link',
      label: 'unsafe',
      value: 'javascript:alert(1)',
      visibility: 'public',
      final_visibility: 'public',
    }));
    const columns = [...values.map(([type]) => type), 'unsafe'];
    await client.patch(`/api/collections/${root}`, {
      itemsDisplayConfiguration: list(columns, { showVisibility: false, showActions: false }),
    });
    await client.patch('/api/me', { dateFormat: 'd/m/Y' });
    await logIn(page, alice);
    await page.goto(`/collections/${root}`);
    const row = cells(page, `item-row-${first}`);
    await expect(row).toHaveText(['Dune', ...values.map(([, , text]) => text), 'javascript:alert(1)']);
    await expect(row.nth(columns.indexOf('rating') + 1).getByRole('img')).toHaveAccessibleName(
      '7 of 10'
    );
    await expect(row.nth(columns.indexOf('link') + 1).locator('a')).toHaveAttribute(
      'href',
      'https://example.com/a'
    );
    await expect(row.nth(columns.indexOf('unsafe') + 1).locator('a')).toHaveCount(0);
    await expect(row.nth(columns.indexOf('markdown') + 1).locator('strong')).toHaveText('bold');
  });

  test('values arrive with each page of a long list @ui-list-columns', async ({ page }) => {
    const root = await create('/api/collections', {
      title: 'Books',
      itemsDisplayConfiguration: list(['Number']),
    });
    const items = await insertMany('koi_item', alice.id, 201, (i) => ({
      name: numbered('Entry', i),
      collection_id: root,
    }));
    await insertMany('koi_datum', alice.id, 201, (i) => ({
      item_id: items[i],
      type: 'number',
      label: 'Number',
      value: String(1000 + i),
      visibility: 'public',
      final_visibility: 'public',
    }));
    await logIn(page, alice);
    const requests: string[] = [];
    page.on('request', (r) => {
      if (/\/api\/(items|data|collections\/[^/]+\/items)/.test(r.url())) requests.push(r.url());
    });
    await page.goto(`/collections/${root}`);
    await expect(cells(page, `item-row-${items[199]}`).nth(1)).toHaveText('1199');
    expect(requests).toHaveLength(1);
    await page.getByTestId('items-load-more').click();
    await expect(cells(page, `item-row-${items[200]}`).nth(1)).toHaveText('1200');
    expect(requests).toHaveLength(2);
  });

  test('public pages show the table without private fields @ui-list-columns', async ({
    page,
    browser,
  }) => {
    const all = list(['Price paid', 'Author', 'For members'], { showItemQuantities: true });
    const { root, child, first } = await addShelf(all, all);
    for (const parent of [{ item: first }, { collection: child }]) {
      await field(parent, 'Price paid', 'Secret price', { visibility: 'private' });
      await field(parent, 'For members', 'Members value', { visibility: 'internal' });
    }
    await field({ collection: child }, 'Author', 'Various');

    async function check(visitor: Page, member: boolean) {
      const answer = visitor.waitForResponse(`**/api/shared/alice/collections/${root}`);
      await visitor.goto(`/user/alice/collections/${root}`);
      const body = await (await answer).text();
      expect(body).not.toMatch(/Secret price|Price paid/);
      expect(/Members value|For members/.test(body)).toBe(member);

      const names = ['Author', ...(member ? ['For members'] : [])];
      const values = member ? ['Members value'] : [];
      // Visitors see neither the visibility nor actions
      await expect(heads(visitor.getByTestId('items-list'))).toHaveText(['Name', ...names, 'Quantity']);
      await expect(cells(visitor, `item-row-${first}`)).toHaveText(['Dune', 'Frank Herbert', ...values, '3']);
      await expect(heads(visitor.getByTestId('collections-list'))).toHaveText(['Name', ...names]);
      await expect(cells(visitor, `collection-row-${child}`)).toHaveText(['Shelf', 'Various', ...values]);
      await visitor.getByRole('link', { name: 'Dune' }).click();
      await expect(visitor).toHaveURL(new RegExp(`/user/alice/items/${first}$`));
    }
    await check(page, false);
    const context = await browser.newContext();
    const member = await context.newPage();
    await logIn(member, bob);
    await check(member, true);
    await context.close();
  });

  test('the public start page follows the settings of its owner @ui-list-columns', async ({ page }) => {
    const { root } = await addShelf();
    await field({ collection: root }, 'Room', 'Cellar');
    await field({ collection: root }, 'Safe', 'Secret', { visibility: 'private' });
    const roots = await (await client.get('/api/me/display-configurations', 'application/json')).json();
    await client.patch(`/api/display-configurations/${roots.collections.id}`, list(['Safe', 'Room']));
    await page.goto('/user/alice');
    await expect(heads(page.getByTestId('collections-list'))).toHaveText(['Name', 'Room']);
    await page.getByRole('link', { name: 'Books' }).click();
    await expect(page.getByTestId('shared-collection-title')).toHaveText('Books');
  });

  test('a wide table scrolls on its own @ui-list-columns', async ({ page }) => {
    const columns = Array.from({ length: 10 }, (_, i) => `Long column ${i}`);
    const { root, first } = await addShelf(list(columns));
    for (const label of columns) {
      await field({ item: first }, label, 'x'.repeat(200));
    }
    await logIn(page, alice);
    const pageWidth = () => page.locator('html').evaluate((html) => html.scrollWidth);
    // A phone shows the values below each other instead
    for (const [width, scrolls] of [
      [900, true],
      [375, false],
    ] as const) {
      await page.setViewportSize({ width, height: 700 });
      for (const path of [`/collections/${root}`, `/user/alice/collections/${root}`]) {
        await client.patch(`/api/collections/${root}`, { itemsDisplayConfiguration: { columns } });
        await page.goto(path);
        const table = page.getByTestId('items-list');
        await expect(heads(table).nth(columns.length)).toBeAttached();
        const [content, visible] = await table.evaluate((t) => {
          const box = t.parentElement!;
          return [box.scrollWidth, box.clientWidth];
        });
        expect(content > visible, `${path} at ${width}`).toBe(scrolls);
        const wide = await pageWidth();

        await client.patch(`/api/collections/${root}`, {
          itemsDisplayConfiguration: { columns: [] },
        });
        await page.reload();
        await expect(table).toBeVisible();
        expect(wide).toBe(await pageWidth());
      }
    }
  });
});
