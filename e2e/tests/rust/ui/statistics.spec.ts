import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP draws its charts in a canvas.
test.describe('@ui-statistics-charts Charts of the statistics', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function logIn(page: Page): Promise<void> {
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  }

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  async function addItems(collection_id: string, count: number, created_at: string) {
    const ids = await insertMany('koi_item', alice.id, count, (n) => ({
      name: `Entry ${n}`,
      collection_id,
      created_at,
    }));
    await insertMany('koi_log', alice.id, count, (n) => ({
      logged_at: created_at,
      object_id: ids[n],
      object_label: `Entry ${n}`,
      object_class: 'App\\Entity\\Item',
      type: 'create',
    }));
  }

  const titleOf = (page: Page, chart: string, name: string) =>
    page.getByTestId(chart).locator(`[title^="${name}:"]`);

  test('every chart has its numbers @ui-statistics-charts', async ({ page }) => {
    const records = await create('/api/collections', { title: 'Records' });
    const singles = await create('/api/collections', {
      title: 'Singles with a rather long title',
      parent: `/api/collections/${records}`,
    });
    const books = await create('/api/collections', { title: 'Books' });
    await getPool().query('DELETE FROM koi_log');
    // A Tuesday and a Wednesday
    await addItems(books, 1, '2025-12-30T08:15:00');
    await addItems(records, 2, '2026-03-11T21:00:00');
    await addItems(singles, 3, '2026-03-11T21:00:00');
    await logIn(page);
    await page.goto('/statistics');

    await expect(page.getByTestId('statistics-items')).toHaveText('6items');
    await expect(page.getByTestId('statistics-collections')).toHaveText('3collections');
    const evolution = page.getByTestId('statistics-evolution');
    await expect(evolution.getByTestId('chart-value')).toHaveText('2026-03-11: 6 items');
    const line = (await evolution.getByRole('img').boundingBox())!;
    await page.mouse.move(line.x + 3, line.y + 40);
    await expect(evolution.getByTestId('chart-value')).toHaveText('2025-12-30: 1 item');

    // The longest bar first, with everything below a collection
    const bars = page.getByTestId('statistics-collection');
    await expect(bars).toHaveText([/^Records5$/, /^Books1$/]);
    await page.getByRole('button', { name: 'Subcollections of Records' }).click();
    await expect(bars).toHaveCount(3);
    await expect(bars.nth(1)).toHaveText('Singles with a rather long title3');
    await expect(bars.nth(1).getByRole('link')).toHaveAttribute('href', `/collections/${singles}`);

    const calendar = page.getByTestId('statistics-calendar');
    await expect(calendar.getByTestId('chart-value')).toHaveText('2026: 5 items');
    await calendar.getByTitle('2026-03-11: 5 items').hover();
    await expect(calendar.getByTestId('chart-value')).toHaveText('2026-03-11: 5 items');
    await expect(calendar.getByTitle(/^2026-/)).toHaveCount(365);
    await page.getByTestId('statistics-year').selectOption('2025');
    await expect(calendar.getByTitle('2025-12-30: 1 item')).toHaveCount(1);

    for (const [chart, name, items] of [
      ['statistics-months', 'March', '5 items'],
      ['statistics-months', 'December', '1 item'],
      ['statistics-months', 'June', '0 items'],
      ['statistics-weekdays', 'Tuesday', '1 item'],
      ['statistics-weekdays', 'Wednesday', '5 items'],
      ['statistics-hours', '8:00', '1 item'],
      ['statistics-hours', '21:00', '5 items'],
      ['statistics-month-days', 'Day 11', '5 items'],
      ['statistics-month-days', 'Day 30', '1 item'],
    ]) {
      await expect(titleOf(page, chart, name)).toHaveAttribute('title', `${name}: ${items}`);
    }
    await expect(page.getByTestId('statistics-weekdays').getByRole('img')).toHaveAttribute(
      'aria-label',
      'By day of the week: Monday 0, Tuesday 1, Wednesday 5, Thursday 0, Friday 0, Saturday 0, Sunday 0'
    );

    await page.getByText('Show the numbers as a table').click();
    const days = page.getByRole('region', { name: 'Day', exact: true }).getByRole('row');
    await expect(days).toHaveText(['DayItems addedItems in all', '2026-03-1156', '2025-12-3011']);

    // Visitors see the same, with links to the public pages
    await page.context().clearCookies();
    await page.goto('/user/alice/statistics');
    await expect(bars).toHaveText([/^Records5$/, /^Books1$/]);
    await page.getByRole('button', { name: 'Subcollections of Records' }).click();
    await expect(bars.nth(1)).toHaveText('Singles with a rather long title3');
    await expect(bars.nth(1).getByRole('link')).toHaveAttribute(
      'href',
      `/user/alice/collections/${singles}`
    );
  });

  test('the week starts on the day of the settings @ui-statistics-charts', async ({ page }) => {
    const books = await create('/api/collections', { title: 'Books' });
    await addItems(books, 1, '2026-01-01T08:15:00');
    await getPool().query('UPDATE koi_user SET first_day_of_week = 6');
    await logIn(page);
    await page.goto('/statistics');
    const names = page.getByTestId('statistics-weekdays').locator('.scale span');
    await expect(names).toHaveText(['Sat', 'Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri']);
    // 1 January 2026 was a Thursday
    await expect(page.getByTitle('2026-01-01: 1 item')).toHaveCSS('grid-row-start', '6');
  });

  test('a user without items has no charts @ui-statistics-charts', async ({ page }) => {
    await logIn(page);
    await page.goto('/statistics');
    await expect(page.getByTestId('statistics-items')).toHaveText('0items');
    await expect(page.getByTestId('statistics-empty')).toContainText('No numbers yet');
    await expect(page.getByRole('img')).toHaveCount(0);
  });
});
