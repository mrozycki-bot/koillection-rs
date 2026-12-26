import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

const EXECUTE = '/api/advanced-searches/execute';

// These use the page of the web app of koillection-rs.
test.describe('@ui-advanced-search Form of the advanced search', () => {
  let client: ApiClient;
  let collection: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Books' });
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  /** Adds an item with one field. */
  async function addItem(name: string, type: string, label: string, value: string) {
    const item = await create('/api/items', { name, collection });
    await create('/api/data', { item, type, label, value });
  }

  /** Saves a search with one condition and returns its id. */
  async function saveSearch(filter: Record<string, string>): Promise<string> {
    const res = await client.post('/api/advanced-searches', {
      name: 'Saved',
      blocks: [{ filters: [filter] }],
    });
    expect(res.ok(), await res.text()).toBe(true);
    return (await res.json()).id;
  }

  const savedFilter = async (id: string) =>
    (await (await client.get(`/api/advanced-searches/${id}`)).json()).blocks[0].filters[0];

  /** A list of the first condition: what it searches in, the operator, the value. */
  const select = (page: Page, index: number) =>
    page.locator('.search-filter-row').first().locator('select').nth(index);
  const results = (page: Page) =>
    page.getByTestId('advanced-search-results').locator('.items b');

  /** Presses "Search" and returns the value of the first condition that was sent. */
  async function search(page: Page): Promise<string> {
    const [request] = await Promise.all([
      page.waitForRequest((r) => r.url().includes(EXECUTE)),
      page.getByTestId('advanced-search-run-btn').click(),
    ]);
    return request.postDataJSON().blocks[0].filters[0].value;
  }

  /** Presses "Save and search" and waits until the search is stored. */
  async function save(page: Page) {
    await page.getByTestId('advanced-search-save-btn').click();
    await expect(page.getByText('Saved search "Saved".')).toBeVisible();
  }

  test('a checkbox condition searches for what it shows @ui-advanced-search', async ({ page }) => {
    await addItem('Dune', 'checkbox', 'Signed', '1');
    await addItem('Solaris', 'checkbox', 'Signed', '0');
    await page.goto('/advanced-item-search');
    await select(page, 0).selectOption({ label: 'Signed (checkbox)' });
    await expect(select(page, 2)).toHaveValue('0');
    expect(await search(page)).toBe('0');
    await expect(results(page)).toHaveText(['Solaris']);

    await select(page, 2).selectOption({ label: 'Checked' });
    expect(await search(page)).toBe('1');
    await expect(results(page)).toHaveText(['Dune']);
  });

  test('a saved checkbox condition without a value means unchecked @ui-advanced-search', async ({
    page,
  }) => {
    await addItem('Dune', 'checkbox', 'Signed', '1');
    await addItem('Solaris', 'checkbox', 'Signed', '0');
    const id = await saveSearch({
      type: 'datum',
      datumLabel: 'Signed',
      datumType: 'checkbox',
      operator: 'equal',
      value: '',
    });
    await page.goto(`/advanced-item-search/${id}`);
    await expect(select(page, 2)).toHaveValue('0');
    await expect(results(page)).toHaveText(['Solaris']);
    await save(page);
    expect((await savedFilter(id)).value).toBe('0');
  });

  test('a country is chosen by name @ui-advanced-search', async ({ page }) => {
    await addItem('Dune', 'country', 'Printed in', 'FR');
    await addItem('Solaris', 'country', 'Printed in', 'PL');
    await page.goto('/advanced-item-search');
    await select(page, 0).selectOption({ label: 'Printed in (country)' });
    await expect(select(page, 2)).toHaveValue('');
    await select(page, 2).selectOption({ label: '🇵🇱 Poland' });
    expect(await search(page)).toBe('PL');
    await expect(results(page)).toHaveText(['Solaris']);
  });

  test('a saved unknown country is kept @ui-advanced-search', async ({ page }) => {
    await addItem('Dune', 'country', 'Printed in', 'FR');
    const id = await saveSearch({
      type: 'datum',
      datumLabel: 'Printed in',
      datumType: 'country',
      operator: 'not-equal',
      value: 'QX',
    });
    await page.goto(`/advanced-item-search/${id}`);
    await expect(select(page, 2)).toHaveValue('QX');
    await expect(select(page, 2).locator('option:checked')).toHaveText('QX');
    await expect(results(page)).toHaveText(['Dune']);
    await save(page);
    expect(await savedFilter(id)).toMatchObject({ operator: 'not-equal', value: 'QX' });
  });

  test('every operator can be chosen, with a control that fits @ui-advanced-search', async ({
    page,
  }) => {
    test.slow();
    const types: [string, string, string][] = [
      ['text', 'Dune', 'text'],
      ['number', '412', 'number'],
      ['price', '9.5', 'number'],
      ['rating', '8', 'number'],
      ['date', '2024-03-01', 'date'],
      ['country', 'PL', 'select'],
      ['checkbox', '1', 'select'],
      ['choice-list', '["Mint"]', 'text'],
      ['list', '["One"]', 'text'],
    ];
    const choiceList = await create('/api/choice_lists', { name: 'Condition', choices: ['Mint'] });
    for (const [type, value] of types) {
      const item = await create('/api/items', { name: `Item ${type}`, collection });
      const list = type === 'choice-list' ? { choiceList } : {};
      await create('/api/data', { item, type, label: `My ${type}`, value, ...list });
    }
    await page.setViewportSize({ width: 360, height: 760 });
    await page.goto('/advanced-item-search');
    const row = page.locator('.search-filter-row').first();
    const targets: [string, string][] = [
      ['Item name', 'text'],
      ['Collection', 'select'],
      ['Tag', 'select'],
      ...types.map(([type, , control]): [string, string] => [`My ${type} (${type})`, control]),
    ];
    for (const [target, control] of targets) {
      await select(page, 0).selectOption({ label: target });
      const operators = await select(page, 1)
        .locator('option')
        .evaluateAll((all) => all.map((option) => (option as HTMLOptionElement).value));
      expect(operators.length, target).toBeGreaterThan(1);
      for (const operator of operators) {
        await select(page, 1).selectOption(operator);
        const field = row.getByLabel('Value', { exact: true });
        if (/empty|exist/.test(operator)) {
          await expect(field, `${target} ${operator}`).toHaveCount(0);
        } else if (control === 'select') {
          await expect(field.locator('option').first(), target).toBeAttached();
        } else {
          await expect(field, target).toHaveAttribute('type', control);
          await field.fill(control === 'date' ? '2024-03-01' : '1');
        }
        const answer = page.waitForResponse((r) => r.url().includes(EXECUTE));
        await page.getByTestId('advanced-search-run-btn').click();
        expect((await answer).status(), `${target} ${operator}`).toBe(200);
      }
    }
    const width = await page.locator('html').evaluate((html) => html.scrollWidth);
    expect(width).toBeLessThanOrEqual(360);
  });

  test('blocks and conditions are joined as chosen @ui-advanced-search', async ({ page }) => {
    for (const name of ['Dune', 'Solaris', 'Emma']) await create('/api/items', { name, collection });
    await page.goto('/advanced-item-search');
    const block = (index: number) => page.getByTestId(`search-block-${index}`);
    await block(0).getByLabel('Value').fill('Dune');
    await block(0).getByRole('button', { name: 'Add condition' }).click();
    await block(0).getByLabel('Before this condition').selectOption('or');
    await block(0).getByRole('group', { name: 'Condition 2' }).getByLabel('Value').fill('Solaris');
    await search(page);
    await expect(results(page)).toHaveText(['Dune', 'Solaris']);

    await page.getByTestId('add-block-btn').click();
    await block(1).getByLabel('Value').fill('Sol');
    await search(page);
    await expect(results(page)).toHaveText(['Solaris']);
    await page.getByLabel('Between the blocks').selectOption('or');
    await block(1).getByLabel('Value').fill('Emma');
    await search(page);
    await expect(results(page)).toHaveText(['Dune', 'Emma', 'Solaris']);

    await block(1).getByRole('button', { name: 'Remove block' }).click();
    await block(0).getByRole('button', { name: 'Remove condition' }).last().click();
    await search(page);
    await expect(results(page)).toHaveText(['Dune']);
    await block(0).getByLabel('Value').fill('Nothing like this');
    await search(page);
    await expect(page.getByTestId('advanced-search-results')).toContainText('No items match');
  });

  test('a search needs a name only to be saved @ui-advanced-search', async ({ page }) => {
    await create('/api/items', { name: 'Dune', collection });
    await page.goto('/advanced-item-search');
    await search(page);
    await expect(results(page)).toHaveText(['Dune']);
    await page.getByTestId('advanced-search-save-btn').click();
    const name = page.getByTestId('advanced-search-name-input');
    await expect(name).toBeFocused();
    await expect(name).toHaveAccessibleDescription(/Enter a name to save the search\./);
    await name.fill('Saved');
    await save(page);
    const saved = page.getByTestId('saved-searches-panel');
    await expect(saved.getByRole('link', { name: 'Saved' })).toHaveAttribute('aria-current', 'page');
    await expect(page.getByRole('navigation', { name: 'Breadcrumb' })).toContainText('Saved');

    await saved.getByRole('link', { name: 'New search' }).click();
    await expect(name).toHaveValue('');
    await expect(page.getByTestId('delete-saved-search-btn')).toHaveCount(0);
  });
});
