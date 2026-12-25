import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other forms.
test.describe('@ui-autocomplete Suggestions while typing', () => {
  let client: ApiClient;
  let collection: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Papers' });
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  async function expectSuggestions(page: Page, input: string, suggestions: string) {
    for (const [typed, found] of [
      ['R&D', ['R&D #1', 'R&D #2']],
      ['R&D #1', ['R&D #1']],
      ['100% + m', ['100% + more']],
    ] as const) {
      await page.getByTestId(input).fill(typed);
      await expect(page.getByTestId(suggestions).getByRole('button'), typed).toHaveText(found);
    }
  }

  const NAMES = ['R&D #1', 'R&D #2', 'Rust', '100% + more', '100% less'];

  test('tags with special characters are found @ui-autocomplete', async ({ page }) => {
    for (const label of NAMES) {
      await create('/api/tags', { label });
    }
    const path = collection.replace('/api', '');
    await page.goto(`${path}/items/add`);
    await expectSuggestions(page, 'item-tags-input', 'item-tag-suggestions');
    await page.goto(`${path}/batch-tagging`);
    await expectSuggestions(page, 'batch-tag-input', 'batch-tag-suggestions');
  });

  test('related items with special characters are found @ui-autocomplete', async ({ page }) => {
    for (const name of NAMES) {
      await create('/api/items', { name, collection });
    }
    await page.goto(`${collection.replace('/api', '')}/items/add`);
    await expectSuggestions(page, 'item-related-input', 'item-related-suggestions');
  });
});
