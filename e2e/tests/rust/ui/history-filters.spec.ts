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
  /** Opens the menu with the kinds or the one with the actions. It closes the other one. */
  const open = async (page: Page, menu: 'classes' | 'types') => {
    const button = box(page, menu);
    if ((await button.getAttribute('aria-expanded')) !== 'true') await button.click();
  };

  test('text, types and actions are combined @ui-history-filters', async ({ page }) => {
    await page.goto('/history');
    await expect(rows(page)).toHaveCount(50);

    await open(page, 'classes');
    await box(page, 'class-collection').check();
    await expect(rows(page)).toHaveCount(1);
    await open(page, 'classes');
    await box(page, 'class-tag').check();
    await expect(rows(page)).toHaveCount(2);
    await open(page, 'types');
    await box(page, 'type-delete').check();
    await expect(rows(page)).toHaveCount(1);
    await expect(rows(page)).toContainText('Collection');
    await open(page, 'types');
    await box(page, 'type-create').check();
    await expect(rows(page)).toHaveCount(2);

    await open(page, 'classes');
    await box(page, 'class-collection').uncheck();
    await open(page, 'classes');
    await box(page, 'class-tag').uncheck();
    await box(page, 'term').fill('wool 100%');
    await expect(rows(page)).toHaveCount(1);
    await expect(rows(page)).toContainText('Wool 100%');
    await box(page, 'term').fill('nothing like this');
    await expect(page.getByTestId('name-filter-empty')).toBeVisible();
  });

  test('filters are kept on other pages and in the address @ui-history-filters', async ({
    page,
  }) => {
    await page.goto('/history');
    await box(page, 'term').fill('dune');
    await open(page, 'classes');
    await box(page, 'class-item').check();
    await open(page, 'classes');
    await box(page, 'class-tag').check();
    await open(page, 'types');
    await box(page, 'type-create').check();
    await expect(page).toHaveURL(/term=dune/);
    await expect(rows(page)).toHaveCount(50);
    await page.getByTestId('page-2').click();
    await expect(rows(page)).toHaveCount(11);

    const expectFilters = async () => {
      await expect(rows(page)).toHaveCount(11);
      await expect(box(page, 'term')).toHaveValue('dune');
      await open(page, 'classes');
      for (const name of ['class-item', 'class-tag']) await expect(box(page, name)).toBeChecked();
      await open(page, 'types');
      await open(page, 'types');
      await expect(box(page, 'type-create')).toBeChecked();
      await open(page, 'types');
      await expect(box(page, 'type-delete')).not.toBeChecked();
      await expect(page.getByTestId('page-2')).toHaveAttribute('aria-current', 'page');
    };
    await expectFilters();
    await page.reload();
    await expectFilters();

    // Another filter starts on the first page, and the browser goes back to the second
    await open(page, 'types');
    await box(page, 'type-delete').check();
    await expect(rows(page)).toHaveCount(50);
    await expect(page.getByTestId('page-1')).toHaveAttribute('aria-current', 'page');
    await expect(page).not.toHaveURL(/page=/);
    await page.goBack();
    await expectFilters();

    await page.getByTestId('nav-history').click();
    await expect(page).toHaveURL(/\/history$/);
    await expect(box(page, 'term')).toHaveValue('');
    await open(page, 'classes');
    await expect(box(page, 'class-item')).not.toBeChecked();
  });

  test('addresses with single, unknown and hidden values work @ui-history-filters', async ({
    page,
  }) => {
    await page.goto('/history?type=delete&objectClass=collection');
    await expect(rows(page)).toHaveCount(1);
    await open(page, 'classes');
    await expect(box(page, 'class-collection')).toBeChecked();
    await open(page, 'types');
    await expect(box(page, 'type-delete')).toBeChecked();

    // A page that does not exist shows the last one
    await page.goto('/history?type=create,nonsense&objectClass=item&page=99');
    await expect(rows(page)).toHaveCount(11);
    await expect(page).toHaveURL(/page=2/);

    await setUserFeatures('alice', ['tags'], false);
    await page.goto('/history');
    await open(page, 'classes');
    await expect(box(page, 'class-item')).toBeVisible();
    await open(page, 'classes');
    await expect(box(page, 'class-tag')).toHaveCount(0);
    await page.goto('/history?objectClass=tag');
    await expect(rows(page)).toHaveCount(1);
    await open(page, 'classes');
    await box(page, 'class-tag').uncheck();
    await expect(rows(page)).toHaveCount(50);
    await open(page, 'classes');
    await expect(box(page, 'class-tag')).toHaveCount(0);
  });
});
