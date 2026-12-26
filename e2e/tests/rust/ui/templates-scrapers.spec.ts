import { readFile } from 'node:fs/promises';
import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other pages and forms for these.
test.describe('@ui-templates-lists Templates, choice lists and scrapers', () => {
  let client: ApiClient;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  const read = async (path: string) => {
    const res = await client.get(path, 'application/json');
    expect(res.status()).toBe(200);
    return res.json();
  };

  const cells = (page: Page, testId: string) => page.getByTestId(testId).locator('td:not(.ac)');

  test('the lists show what an entry contains @ui-templates-lists', async ({ page }) => {
    const template = await create('/api/templates', { name: 'Record' });
    for (const [position, name] of ['Artist', 'Year', 'Rating', 'Paid', 'Country', 'Label', 'Notes'].entries()) {
      await create('/api/fields', {
        name,
        type: 'text',
        position,
        template: `/api/templates/${template}`,
      });
    }
    const list = await create('/api/choice_lists', { name: 'State', choices: ['Mint', 'Good'] });
    await page.goto('/templates');
    await expect(cells(page, `template-row-${template}`)).toHaveText([
      'Record',
      'Artist, Year, Rating, Paid, Country and 2 more',
    ]);
    await page.getByTestId('nav-choice-lists').click();
    await expect(cells(page, `choice-list-row-${list}`)).toHaveText(['State', 'Mint, Good']);
    await page.getByRole('link', { name: 'State' }).click();
    await expect(page.getByTestId('choice-list-name-input')).toHaveValue('State');
  });

  test('a template is made from rows, in the order of the form @ui-templates-lists', async ({
    page,
  }) => {
    const list = await create('/api/choice_lists', { name: 'State', choices: ['Mint'] });
    await page.goto('/templates/add');
    await page.getByTestId('template-name-input').fill('Record');
    const add = page.getByTestId('add-field-btn');
    for (const [i, name] of ['Artist', 'Year', 'State'].entries()) {
      await add.click();
      // Ready to be filled in
      await expect(page.getByTestId(`field-name-input-${i}`)).toBeFocused();
      await page.keyboard.type(name);
    }
    await page.getByTestId('field-type-select-1').selectOption('number');
    await page.getByTestId('field-type-select-2').selectOption('choice-list');
    await page.getByTestId('field-visibility-1').selectOption('private');

    await page.getByTestId('template-submit').click();
    await expect(page.getByTestId('template-field-row-2')).toContainText('Fill in this field.');
    await page.getByTestId('field-choice-list-select-2').selectOption({ label: 'State' });

    // The row keeps the focus, so that it can be moved further
    await page.getByRole('button', { name: 'Move State up' }).click();
    await expect(page.getByRole('button', { name: 'Move State up' })).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(page.getByTestId('field-name-input-0')).toHaveValue('State');
    await expect(page.getByTestId('field-up-0')).toBeDisabled();
    await page.getByRole('button', { name: 'Remove Artist' }).click();
    await page.getByTestId('template-submit').click();
    await expect(page.getByTestId('templates-list')).toContainText('State, Year');

    const [template] = await read('/api/templates');
    const fields = await read(`/api/templates/${template.id}/fields`);
    expect(
      fields.map((f: Record<string, string>) => [f.name, f.type, f.choiceList ?? null, f.visibility])
    ).toEqual([
      ['State', 'choice-list', `/api/choice_lists/${list}`, 'public'],
      ['Year', 'number', null, 'private'],
    ]);
  });

  test('choices are added and removed @ui-templates-lists', async ({ page }) => {
    const list = await create('/api/choice_lists', {
      name: 'State',
      choices: ['Mint', 'Good', 'Poor'],
    });
    await page.goto(`/choice-lists/${list}/edit`);
    await page.getByRole('button', { name: 'Remove Good' }).click();
    await page.getByTestId('add-choice-btn').click();
    await expect(page.getByTestId('choice-input-2')).toBeFocused();
    await page.keyboard.type('Broken');
    await page.getByTestId('choice-list-submit').click();
    await expect(cells(page, `choice-list-row-${list}`)).toHaveText(['State', 'Mint, Poor, Broken']);
    expect((await read(`/api/choice_lists/${list}`)).choices).toEqual(['Mint', 'Poor', 'Broken']);
  });

  test('a scraper keeps every setting, also through a file @ui-templates-lists', async ({ page }) => {
    await page.goto('/scrapers/add');
    await page.getByTestId('scraper-name-input').fill('Gift shop');
    await page.getByTestId('scraper-type-select').selectOption({ label: 'Wishes' });
    await page.getByTestId('scraper-content-type-select').selectOption('json');
    await page.getByTestId('scraper-url-pattern-input').fill('https://gifts.example.test/*');
    await page.getByTestId('scraper-name-path-input').fill('#title#');
    await page.getByTestId('scraper-image-path-input').fill('#picture#');
    await page.getByTestId('scraper-price-path-input').fill('#price#');
    await page.getByTestId('add-path-btn').click();
    await expect(page.getByTestId('path-name-0')).toBeFocused();
    await page.getByTestId('path-name-0').fill('Maker');
    await page.getByTestId('path-type-0').selectOption({ label: 'Text' });
    await page.getByTestId('path-expr-0').fill('#maker#');
    await page.getByTestId('add-header-btn').click();
    await page.getByTestId('header-name-0').fill('X-Shop');
    await page.getByTestId('header-value-0').fill('gifts');
    await page.getByTestId('scraper-submit').click();

    const row = page.getByRole('row', { name: /^Gift shop/ });
    await expect(row.locator('td:not(.ac)')).toHaveText([
      'Gift shop',
      'Wishes',
      'https://gifts.example.test/*',
      'JSON',
    ]);
    const [saved] = await read('/api/scrapers');
    expect(saved).toMatchObject({
      name: 'Gift shop',
      type: 'wish',
      contentType: 'json',
      urlPattern: 'https://gifts.example.test/*',
      namePath: '#title#',
      imagePath: '#picture#',
      pricePath: '#price#',
      headers: [{ header: 'X-Shop', value: 'gifts' }],
      dataPaths: [{ name: 'Maker', type: 'text', path: '#maker#', position: 0 }],
    });
    // The list never shows the headers, which can hold secrets
    await expect(page.getByTestId('scrapers-page')).not.toContainText('X-Shop');

    await row.getByTestId('scraper-menu').click();
    const download = page.waitForEvent('download');
    await page.getByTestId('export-scraper-btn').click();
    const file = await download;
    expect(file.suggestedFilename()).toBe('wish-scraper-gift-shop.json');
    const buffer = await readFile(await file.path());

    await page.getByTestId('import-scraper-btn').click();
    const dialog = page.getByTestId('scraper-import-dialog');
    await dialog.getByTestId('scraper-import-submit').click();
    await expect(dialog).toContainText('Fill in this field.');
    await dialog
      .getByTestId('scraper-import-file')
      .setInputFiles({ name: 'broken.json', mimeType: 'application/json', buffer: Buffer.from('{') });
    await dialog.getByTestId('scraper-import-submit').click();
    await expect(dialog.getByTestId('scraper-import-error')).toBeVisible();
    await dialog
      .getByTestId('scraper-import-file')
      .setInputFiles({ name: 'shop.json', mimeType: 'application/json', buffer });
    await dialog.getByTestId('scraper-import-type').selectOption({ label: 'Wishes' });
    await dialog.getByTestId('scraper-import-submit').click();
    await expect(dialog).toBeHidden();
    await expect(page.getByTestId('scrapers-table').locator('tbody tr')).toHaveCount(2);
    const { id: _, dataPaths: [path], ...rest } = saved;
    for (const copy of await read('/api/scrapers')) {
      const { headers, contentType, urlPattern, namePath, imagePath, pricePath } = rest;
      expect(copy).toMatchObject({ headers, contentType, urlPattern, namePath, imagePath, pricePath });
      expect(copy.dataPaths).toMatchObject([{ name: path.name, type: path.type, path: path.path }]);
    }

    await page.getByRole('button', { name: 'Items', exact: true }).click();
    await expect(page.getByText('No scraper fills these in.')).toBeVisible();
    await page.getByRole('button', { name: 'Wishes', exact: true }).click();
    await expect(page.getByTestId('scrapers-table').locator('tbody tr')).toHaveCount(2);
  });

  test('a scraper keeps a type that its new kind does not offer @ui-templates-lists', async ({
    page,
  }) => {
    const scraper = await create('/api/scrapers', {
      name: 'Shop',
      type: 'item',
      contentType: 'html',
      dataPaths: [{ name: 'Paid', type: 'price', path: '#//b#', position: 0 }],
    });
    await page.goto(`/scrapers/${scraper}/edit`);
    await page.getByTestId('scraper-type-select').selectOption({ label: 'Collections' });
    // The select shows what is stored instead of the first type it offers
    await expect(page.getByTestId('path-type-0')).toHaveValue('price');
  });
});
