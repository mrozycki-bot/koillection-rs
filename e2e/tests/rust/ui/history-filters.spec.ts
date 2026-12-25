import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, setUserFeatures, closePool } from '../../../fixtures/shared/db';
import { insertMany } from '../../../fixtures/shared/bulk';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has the same filters in a form with other names.
test.describe('@ui-history-filters Filters of the history', () => {
  test.beforeEach(async ({ page }) => {
    await resetDatabase();
    const { id } = await seedUser({ username: 'alice' });
    const add = (count: number, object_label: string, type: string, name: string) =>
      insertMany('koi_log', id, count, (i) => ({
        object_id: '01950000-0000-7000-8000-000000000001',
        object_label: count > 1 ? `${object_label} ${i}` : object_label,
        object_class: `App\\Entity\\${name}`,
        type,
        logged_at: '2026-01-15T12:00:00',
      }));
    await add(60, 'Dune', 'create', 'Item');
    await add(1, 'Dune', 'delete', 'Collection');
    await add(1, 'Dune', 'create', 'Tag');
    await add(1, 'Wool 100%', 'create', 'Item');
    await add(1, 'Wool 1000', 'delete', 'Item');
    const app = createAdapter(page);
    await app.login('alice', 'Password123!');
    await app.expectLoggedIn();
  });

  const rows = (page: Page) => page.getByTestId('history-row');
  const box = (page: Page, name: string) => page.getByTestId(`history-${name}`);

  test('text, types and actions are combined @ui-history-filters', async ({ page }) => {
    await page.goto('/history');
    await expect(rows(page)).toHaveCount(50);

    await box(page, 'class-collection').check();
    await expect(rows(page)).toHaveCount(1);
    await box(page, 'class-tag').check();
    await expect(rows(page)).toHaveCount(2);
    await box(page, 'type-delete').check();
    await expect(rows(page)).toHaveCount(1);
    await expect(rows(page)).toContainText('Collection');
    await box(page, 'type-create').check();
    await expect(rows(page)).toHaveCount(2);

    await box(page, 'class-collection').uncheck();
    await box(page, 'class-tag').uncheck();
    await box(page, 'term').fill('wool 100%');
    await expect(rows(page)).toHaveCount(1);
    await expect(rows(page)).toContainText('Wool 100%');
    await box(page, 'term').fill('nothing like this');
    await expect(page.getByText('No history entries found.')).toBeVisible();
  });

  test('filters are kept on other pages and in the address @ui-history-filters', async ({
    page,
  }) => {
    await page.goto('/history');
    await box(page, 'term').fill('dune');
    await box(page, 'class-item').check();
    await box(page, 'class-tag').check();
    await box(page, 'type-create').check();
    await expect(page).toHaveURL(/term=dune/);
    await expect(rows(page)).toHaveCount(50);
    await page.getByTestId('page-2').click();
    await expect(rows(page)).toHaveCount(11);

    const expectFilters = async () => {
      await expect(rows(page)).toHaveCount(11);
      await expect(box(page, 'term')).toHaveValue('dune');
      for (const name of ['class-item', 'class-tag', 'type-create']) {
        await expect(box(page, name)).toBeChecked();
      }
      await expect(box(page, 'type-delete')).not.toBeChecked();
      await expect(page.getByTestId('page-2')).toHaveAttribute('aria-current', 'page');
    };
    await expectFilters();
    await page.reload();
    await expectFilters();

    // Another filter starts on the first page, and the browser goes back to the second
    await box(page, 'type-delete').check();
    await expect(rows(page)).toHaveCount(50);
    await expect(page.getByTestId('page-1')).toHaveAttribute('aria-current', 'page');
    await expect(page).not.toHaveURL(/page=/);
    await page.goBack();
    await expectFilters();

    await page.getByTestId('nav-history').click();
    await expect(page).toHaveURL(/\/history$/);
    await expect(box(page, 'term')).toHaveValue('');
    await expect(box(page, 'class-item')).not.toBeChecked();
  });

  test('addresses with single, unknown and hidden values work @ui-history-filters', async ({
    page,
  }) => {
    await page.goto('/history?type=delete&objectClass=collection');
    await expect(rows(page)).toHaveCount(1);
    await expect(box(page, 'class-collection')).toBeChecked();
    await expect(box(page, 'type-delete')).toBeChecked();

    // A page that does not exist shows the last one
    await page.goto('/history?type=create,nonsense&objectClass=item&page=99');
    await expect(rows(page)).toHaveCount(11);
    await expect(page).toHaveURL(/page=2/);

    await setUserFeatures('alice', ['tags'], false);
    await page.goto('/history');
    await expect(box(page, 'class-item')).toBeVisible();
    await expect(box(page, 'class-tag')).toHaveCount(0);
    await page.goto('/history?objectClass=tag');
    await expect(rows(page)).toHaveCount(1);
    await box(page, 'class-tag').uncheck();
    await expect(rows(page)).toHaveCount(50);
    await expect(box(page, 'class-tag')).toHaveCount(0);
  });
});
