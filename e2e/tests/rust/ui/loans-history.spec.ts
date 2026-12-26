import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other pages for these, and no dialog.
test.describe('@ui-loans-history Loans and history', () => {
  let alice: SeededUser;
  let client: ApiClient;
  let collection: string;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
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
    return (await res.json()).id;
  }

  const createItem = (name: string) =>
    create('/api/items', { name, collection: `/api/collections/${collection}` });

  async function lendTo(page: Page, person: string): Promise<void> {
    const dialog = page.getByTestId('lend-dialog');
    await expect(dialog).toBeVisible();
    await dialog.getByTestId('loan-lent-to-input').fill(person);
    await dialog.getByTestId('loan-submit').click();
    await expect(dialog).toBeHidden();
  }

  test('an item is lent in a dialog on its page @ui-loans-history', async ({ page }) => {
    const item = await createItem('Folk');
    await page.goto(`/items/${item}`);
    await page.getByTestId('lend-item-btn').click();
    // Spaces are no name. Nothing is saved, and the dialog stays.
    await page.getByTestId('loan-lent-to-input').fill('  ');
    await page.getByTestId('loan-submit').click();
    await expect(page.getByTestId('lend-dialog')).toBeVisible();
    await lendTo(page, 'Bob');
    await expect(page).toHaveURL(`/items/${item}`);
    await expect(page.getByTestId('item-open-loan')).toContainText('Lent to Bob');
  });

  test('loans show their items, can be filtered and end @ui-loans-history', async ({ page }) => {
    for (const [name, person] of [
      ['Folk', 'Bob'],
      ['Jazz', 'Marta'],
    ]) {
      const item = `/api/items/${await createItem(name)}`;
      await create('/api/loans', { item, lentTo: person, lentAt: '2026-01-15' });
    }
    await page.goto('/loans');
    const active = page.getByTestId('loan-row-active');
    const returned = page.getByTestId('returned-loans-section');
    await expect(page.getByTestId('loans-page')).toContainText('2 lent out');
    await expect(returned).toHaveCount(0);
    await expect(active.filter({ hasText: 'Marta' })).toContainText('Jazz');

    // By item and by person, without counting the hidden ones as returned
    for (const [text, item] of [
      ['fol', 'Folk'],
      ['mart', 'Jazz'],
    ]) {
      await page.getByPlaceholder('Filter by item or person').fill(text);
      await expect(active).toHaveCount(1);
      await expect(active).toContainText(item);
      await expect(page.getByTestId('loans-page')).toContainText('2 lent out');
    }
    await page.getByPlaceholder('Filter by item or person').fill('');
    await expect(active).toHaveCount(2);

    await active.filter({ hasText: 'Folk' }).getByTestId('mark-loan-returned-btn').click();
    await expect(active).toHaveCount(1);
    await expect(returned.getByRole('heading')).toHaveText('Returned (1)');
    await expect(returned).toContainText('Folk');
  });

  test('the history is grouped by day @ui-loans-history', async ({ page }) => {
    const item = await createItem('Folk');
    await createItem('Jazz');
    await client.delete(`/api/items/${item}`);
    await getPool().query('UPDATE koi_user SET timezone = $1', ['Asia/Tokyo']);
    // Tomorrow in Tokyo already, where it is nine hours later
    await page.clock.setFixedTime('2026-03-09T20:00:00Z');
    const setTime = (label: string, type: string, time: string) =>
      getPool().query('UPDATE koi_log SET logged_at = $3 WHERE object_label = $1 AND type = $2', [
        label,
        type,
        time,
      ]);
    await setTime('Folk', 'delete', '2026-03-09 19:30:00');
    await setTime('Jazz', 'create', '2026-03-09 14:00:00');
    await setTime('Folk', 'create', '2026-03-08 16:00:00');
    await setTime('Records', 'create', '2026-03-01 00:00:00');
    await page.goto('/history');
    const days = page.getByTestId('history-day');
    await expect(days.getByRole('heading')).toHaveText([
      'Today, 2026-03-10',
      'Yesterday, 2026-03-09',
      '2026-03-01',
    ]);
    await expect(days.nth(0).getByTestId('history-row')).toHaveText(['04:30Folk deletedItem']);
    await expect(days.nth(1).getByTestId('history-row')).toHaveText([
      '23:00Jazz addedItem',
      '01:00Folk added, deleted since thenItem',
    ]);
    // Only what still exists has a page
    await expect(days.getByRole('link')).toHaveText(['Jazz', 'Records']);
  });
});
