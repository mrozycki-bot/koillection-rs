import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other forms with other ways to add and check fields.
test.describe('@ui-entry-forms The forms of items and collections', () => {
  let client: ApiClient;
  let collection: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Records' });
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  const read = async (path: string) => (await client.get(path, 'application/json')).json();
  const pageOf = (path: string) => path.replace('/api', '');

  async function addField(page: Page, type: string) {
    await page.getByTestId('datum-add-btn').click();
    await page.getByTestId(`datum-add-${type}`).click();
  }

  async function expectNoSidewaysScrolling(page: Page) {
    const width = await page.locator('html').evaluate((html) => html.scrollWidth);
    expect(width).toBeLessThanOrEqual(page.viewportSize()!.width);
  }

  test('an item with all types of fields is made and changed on a phone @ui-entry-forms', async ({
    page,
  }) => {
    test.slow();
    await create('/api/choice_lists', { name: 'Condition', choices: ['Mint', 'Good'] });
    const png = { name: 'front.png', mimeType: 'image/png', buffer: createTestPng(60, 40) };
    const file = { name: 'notes.txt', mimeType: 'text/plain', buffer: Buffer.from('notes') };
    const video = {
      name: 'clip.mp4',
      mimeType: 'video/mp4',
      buffer: Buffer.concat([
        Buffer.from([0, 0, 0, 24]),
        Buffer.from('ftypisom'),
        Buffer.from([0, 0, 2, 0]),
        Buffer.from('isomiso2'),
      ]),
    };
    await page.setViewportSize({ width: 360, height: 760 });
    await page.goto(`${pageOf(collection)}/items/add`);
    await page.getByTestId('item-name-input').fill('Slow Weather');

    const fill = (i: number, value: string) => page.getByTestId(`datum-value-${i}`).fill(value);
    const upload = (i: number, chosen: typeof png) =>
      page.getByTestId(`datum-file-${i}`).setInputFiles(chosen);
    const fields: [string, ((i: number) => Promise<unknown>) | null, object][] = [
      ['text', (i) => fill(i, 'Nine Bridges'), { value: 'Nine Bridges' }],
      ['textarea', (i) => fill(i, 'One\nTwo'), { value: 'One\nTwo' }],
      ['markdown', (i) => fill(i, '**Bold**'), { value: '**Bold**' }],
      [
        'country',
        (i) => page.getByTestId(`datum-value-${i}`).selectOption('PL'),
        { value: 'PL' },
      ],
      ['date', (i) => fill(i, '2024-03-01'), { value: '2024-03-01' }],
      ['rating', (i) => fill(i, '8'), { value: '8' }],
      ['number', (i) => fill(i, '1961'), { value: '1961' }],
      [
        'price',
        async (i) => {
          await fill(i, '8.50');
          await page.getByTestId(`datum-currency-${i}`).fill('eur');
        },
        { value: '8.50', currency: 'EUR' },
      ],
      ['link', (i) => fill(i, 'https://example.com/a'), { value: 'https://example.com/a' }],
      [
        'list',
        async (i) => {
          await page.getByTestId(`datum-list-add-${i}`).click();
          await page.getByTestId(`datum-value-${i}-0`).fill('Opening, live');
        },
        { value: '["Opening, live"]' },
      ],
      [
        'choice-list',
        async (i) => {
          await page.getByTestId(`datum-choice-list-${i}`).selectOption({ label: 'Condition' });
          await page.getByLabel('Mint').check();
        },
        { value: '["Mint"]' },
      ],
      ['checkbox', (i) => page.getByTestId(`datum-value-${i}`).check(), { value: '1' }],
      ['image', (i) => upload(i, png), { image: expect.stringMatching(/\w/) }],
      ['file', (i) => upload(i, file), { file: expect.stringMatching(/\w/) }],
      ['sign', (i) => upload(i, png), { image: expect.stringMatching(/\w/) }],
      ['video', (i) => upload(i, video), { video: expect.stringMatching(/\w/) }],
      ['blank-line', null, {}],
      ['section', null, {}],
    ];
    for (const [i, [type, fillIn]] of fields.entries()) {
      await addField(page, type);
      if (type !== 'blank-line') {
        const label = page.getByTestId(`datum-label-${i}`);
        await expect(label, type).toBeFocused();
        await label.fill(`My ${type}`);
      }
      await fillIn?.(i);
    }
    await expectNoSidewaysScrolling(page);

    await page.getByTestId('item-submit').click();
    await expect(page.getByTestId('item-detail')).toBeVisible();
    await expectNoSidewaysScrolling(page);
    const [item] = await read('/api/items');
    const data = await read(`/api/items/${item.id}/data?itemsPerPage=100`);
    expect(data).toMatchObject(
      fields.map(([type, , saved]) => ({
        type,
        ...(type !== 'blank-line' && { label: `My ${type}` }),
        ...saved,
      }))
    );

    await page.getByTestId('edit-item-btn').click();
    await expect(page.getByTestId('datum-row-17')).toBeVisible();
    await expectNoSidewaysScrolling(page);
    await fill(0, 'Ada Vale Trio');
    await fill(5, '0');
    await page.getByTestId('item-submit').click();
    await expect(page.getByTestId('item-detail')).toBeVisible();
    const changed = await read(`/api/items/${item.id}/data?itemsPerPage=100`);
    const values = (all: { value: string | null }[]) => all.map((datum) => datum.value ?? '');
    const expected = values(data);
    expected[0] = 'Ada Vale Trio';
    expected[5] = '';
    expect(values(changed)).toEqual(expected);
    expect(changed[12].image).toBe(data[12].image);
  });

  test('errors stay at their fields, and the page goes to the first @ui-entry-forms', async ({
    page,
  }) => {
    const writes: string[] = [];
    page.on('request', (request) => {
      if (request.method() !== 'GET') writes.push(request.url());
    });
    await page.goto(`${pageOf(collection)}/items/add`);
    await addField(page, 'text');
    await addField(page, 'link');
    await page.getByTestId('datum-label-1').fill('Shop');
    await page.getByTestId('datum-value-1').fill('not an address');
    await page.getByTestId('item-submit').click();

    const name = page.getByTestId('item-name-input');
    await expect(name).toBeFocused();
    await expect(name).toHaveAccessibleDescription(/Fill in this field\./);
    await expect(name).toHaveAttribute('aria-invalid', 'true');
    await expect(page.getByTestId('datum-label-0')).toHaveAccessibleDescription(
      /Fill in this field\./
    );
    await expect(page.getByTestId('datum-value-1')).toHaveAttribute('aria-invalid', 'true');
    await expect(page.locator('.err')).toHaveCount(3);

    await name.fill('Slow Weather');
    await expect(name).not.toHaveAttribute('aria-invalid');
    await page.getByTestId('item-submit').click();
    await expect(page.getByTestId('datum-label-0')).toBeFocused();
    expect(writes).toEqual([]);

    await page.getByTestId('datum-remove-0').click();
    await page.getByTestId('datum-value-0').fill('https://example.com');
    await page.getByTestId('item-submit').click();
    await expect(page.getByTestId('item-detail')).toBeVisible();

    await page.goto('/collections/add');
    await page.getByTestId('collection-submit').click();
    await expect(page.getByTestId('collection-title-input')).toBeFocused();
    await expect(page.getByTestId('collection-title-input')).toHaveAttribute('aria-invalid', 'true');
  });

  test('a field can be moved several times in a row @ui-entry-forms', async ({ page }) => {
    const item = await create('/api/items', { name: 'Slow Weather', collection });
    for (const [position, label] of ['Artist', 'Year', 'Label'].entries()) {
      await create('/api/data', { item, type: 'text', label, value: label, position });
    }
    await page.goto(`${pageOf(item)}/edit`);
    const move = page.getByRole('button', { name: 'Move Artist down' });
    await move.focus();
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('datum-label-1')).toHaveValue('Artist');
    await expect(move).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('datum-label-2')).toHaveValue('Artist');

    await page.getByTestId('item-submit').click();
    await expect(page.getByTestId('item-detail')).toBeVisible();
    const data = await read(`${item}/data`);
    expect(data.map((datum: { label: string }) => datum.label)).toEqual(['Year', 'Label', 'Artist']);
  });

  test('the forms say where they belong and lead back @ui-entry-forms', async ({ page }) => {
    const child = await create('/api/collections', { title: 'Jazz', parent: collection });
    const item = await create('/api/items', { name: 'Slow Weather', collection: child });
    const crumbs = page.getByRole('navigation', { name: 'Breadcrumb' });
    const cancel = page.getByRole('link', { name: 'Cancel', exact: true });

    await page.goto(`${pageOf(item)}/edit`);
    for (const name of ['Records', 'Jazz', 'Slow Weather']) {
      await expect(crumbs.getByRole('link', { name, exact: true })).toBeVisible();
    }
    await cancel.click();
    await expect(page).toHaveURL(new RegExp(`${pageOf(item)}$`));

    for (const path of [`${pageOf(child)}/edit`, `${pageOf(child)}/items/add`]) {
      await page.goto(path);
      await expect(crumbs.getByRole('link', { name: 'Jazz', exact: true })).toBeVisible();
      await cancel.click();
      await expect(page).toHaveURL(new RegExp(`${pageOf(child)}$`));
    }
  });

  test('the bar with the buttons never covers the field in use @ui-entry-forms', async ({
    page,
  }) => {
    const item = await create('/api/items', { name: 'Slow Weather', collection });
    for (let position = 0; position < 8; position++) {
      await create('/api/data', { item, type: 'text', label: `F${position}`, position });
    }
    await page.setViewportSize({ width: 360, height: 600 });
    await page.goto(`${pageOf(item)}/edit`);
    await expect(page.getByTestId('item-submit')).toBeInViewport();
    await page.getByTestId('item-name-input').focus();
    for (let i = 0; i < 40; i++) {
      await page.keyboard.press('Tab');
      const covered = await page.evaluate(() => {
        const bar = document.querySelector('.save')!;
        const field = document.activeElement!;
        if (bar.contains(field) || !field.matches('input, select, textarea')) return null;
        const overlap = field.getBoundingClientRect().bottom - bar.getBoundingClientRect().top;
        return overlap > 0 ? `${field.outerHTML} ${overlap}` : null;
      });
      expect(covered, `after ${i + 1} steps`).toBeNull();
    }
  });
});
