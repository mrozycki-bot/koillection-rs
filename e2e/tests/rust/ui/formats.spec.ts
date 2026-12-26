import { test, expect, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  closePool,
  getPool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Another timezone and language than those of the users, which must not matter
test.use({ timezoneId: 'Asia/Tokyo', locale: 'de-DE' });

// Legacy PHP also converts plain days to the user's timezone, which can show the day before. It
// shows a country as "🇫🇷 (France)" and loads the images in Markdown.
test.describe("@ui-formats Values follow the user's settings", () => {
  let alice: SeededUser;
  let client: ApiClient;
  let collection: string;
  let item: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public', roles: ['ROLE_ADMIN'] });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Records', visibility: 'public' });
    item = await create('/api/items', { name: 'Kind of Blue', collection, visibility: 'public' });
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  let fields = 0;

  /** Adds a field to the end of the item. */
  function field(type: string, value: string, extra = {}) {
    const position = ++fields;
    const label = `Field ${position}`;
    return create('/api/data', { item, type, label, value, position, visibility: 'public', ...extra });
  }

  async function change(settings: Record<string, string>) {
    const res = await client.patch('/api/me', settings);
    expect(res.status(), await res.text()).toBe(200);
  }

  async function logIn(page: Page) {
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  }

  const id = (path: string) => path.split('/').pop()!;
  const pageOf = (path: string) => path.replace('/api', '');
  const publicPageOf = (path: string) => path.replace('/api', '/user/alice');
  const valueOf = (page: Page, datum: string) =>
    page.getByTestId(`datum-${id(datum)}`).locator('dd');

  test('days have the chosen format and never move @ui-formats', async ({ page }) => {
    const bought = await field('date', '2026-03-09');
    await create('/api/loans', { item, lentTo: 'Bob', lentAt: '2026-03-09' });
    const album = await create('/api/albums', { title: 'Trips' });
    await create('/api/photos', { title: 'Sunset', album, takenAt: '2026-03-09' });
    await change({ timezone: 'America/Los_Angeles' });
    await logIn(page);

    for (const [dateFormat, shown] of [
      ['d/m/Y', '09/03/2026'],
      ['m/d/Y', '03/09/2026'],
      ['Y/m/d', '2026/03/09'],
      ['d-m-Y', '09-03-2026'],
      ['m-d-Y', '03-09-2026'],
      ['Y-m-d', '2026-03-09'],
    ]) {
      await page.goto('/profile');
      const select = page.getByTestId('profile-date-format-select');
      await expect(select.locator('option')).toHaveCount(6);
      await select.selectOption(dateFormat);
      await page.getByTestId('profile-submit').click();
      await expect(page.getByTestId('profile-success')).toBeVisible();

      await page.goto(pageOf(item));
      await expect(valueOf(page, bought)).toHaveText(shown);
      await page.goto('/loans');
      await expect(page.getByTestId('active-loans-section')).toContainText(shown);
      await page.goto(pageOf(album));
      await expect(page.getByTestId('photo-card')).toContainText(shown);
    }

    // Visitors without an account
    await change({ dateFormat: 'd/m/Y' });
    await page.context().clearCookies();
    await page.goto(publicPageOf(item));
    await expect(valueOf(page, bought)).toHaveText('2026-03-09');
  });

  test("timestamps are in the user's timezone @ui-formats", async ({ page }) => {
    await create('/api/inventories', { name: 'Yearly', content: [id(collection)] });
    await create('/api/loans', { item, lentTo: 'Bob', lentAt: '2026-03-01' });
    await create('/api/loans', { item, lentTo: 'Carol', lentAt: '2026-03-01' });
    await getPool().query(`UPDATE koi_log SET logged_at = '2026-03-09 03:04:05'`);
    await getPool().query(`UPDATE koi_inventory SET created_at = '2026-03-09 03:04:05'`);
    await getPool().query(
      `UPDATE koi_loan SET returned_at = CASE lent_to
         WHEN 'Bob' THEN '2026-03-09 03:04:05' ELSE '2026-03-09 00:00:00' END::timestamp`
    );
    await change({ timezone: 'America/Los_Angeles', dateFormat: 'd/m/Y' });
    await logIn(page);

    await page.goto('/history');
    await expect(page.getByTestId('history-day').getByRole('heading')).toHaveText('08/03/2026');
    const time = page.getByTestId('history-row').first().getByRole('time');
    await expect(time).toHaveText('20:04');
    await expect(time).toHaveAttribute('title', '08/03/2026 20:04:05');
    await page.goto('/inventories');
    await expect(page.getByTestId('inventory-row')).toContainText('08/03/2026');
    await page.goto('/loans');
    const returned = page.getByTestId('loan-row-returned');
    await expect(returned.filter({ hasText: 'Bob' })).toContainText('08/03/2026');
    // This one was entered as a day
    await expect(returned.filter({ hasText: 'Carol' })).toContainText('09/03/2026');
  });

  test('statistics show days in the chosen format @ui-formats', async ({ page }) => {
    await getPool().query(`UPDATE koi_item SET created_at = '2026-03-09 03:04:05'`);
    await getPool().query(`UPDATE koi_log SET logged_at = '2026-03-09 03:04:05'`);
    const expectDay = async (day: string) => {
      const evolution = page.getByTestId('statistics-evolution');
      await expect(evolution.locator('.evolution-caption')).toContainText(day);
      await expect(evolution.locator('circle title').first()).toHaveText(`${day}: 1 items`);
      const cell = page.getByTestId('statistics-calendar').locator('.calendar-cell');
      await expect(cell.locator('.calendar-date')).toHaveText(day);
      await expect(cell).toHaveAttribute('title', `${day}: 1 item(s)`);
    };

    // The server has already moved the day to the timezone of the user
    await change({ timezone: 'America/Los_Angeles', dateFormat: 'd/m/Y' });
    await page.goto('/user/alice/statistics');
    await expectDay('2026-03-08');
    await logIn(page);
    await page.goto('/statistics');
    await expectDay('08/03/2026');
    await page.goto('/user/alice/statistics');
    await expectDay('08/03/2026');
  });

  test("a new loan starts today in the user's timezone @ui-formats", async ({ page }) => {
    await page.clock.setFixedTime('2026-03-09T03:04:05Z');
    await logIn(page);
    const lentAt = page.getByTestId('loan-lent-at-input');
    // The computer is in Tokyo, where it is 12:04 on the 9th
    for (const [timezone, today] of [
      ['America/Los_Angeles', '2026-03-08'],
      ['UTC', '2026-03-09'],
    ]) {
      await change({ timezone });
      await page.goto(`${pageOf(item)}/loan`);
      await expect(lentAt, timezone).toHaveValue(today);
    }

    await page.clock.setFixedTime('2026-12-31T16:30:00Z');
    await change({ timezone: 'Australia/Sydney' });
    await page.goto(`${pageOf(item)}/loan`);
    await expect(lentAt).toHaveValue('2027-01-01');

    await page.getByTestId('loan-lent-to-input').fill('Bob');
    await page.getByTestId('loan-submit').click();
    await expect(page.getByTestId('loan-row-active')).toContainText('2027-01-01');
  });

  test('prices follow their currency and the language @ui-formats', async ({ page }) => {
    const price = (value: string, currency: string) => field('price', value, { currency });
    const prices = [
      await price('1234.5', 'EUR'),
      await price('1234.5', 'USD'),
      await price('1500', 'JPY'),
      await price('0.125', 'EUR'),
      await price('12345678901234567.89', 'EUR'),
    ];
    await logIn(page);
    for (const [locale, shown] of [
      ['en', ['€1,234.50', '$1,234.50', '¥1,500', '€0.125', '€12,345,678,901,234,567.89']],
      ['fr', ['1 234,50 €', '1 234,50 $US', '1 500 JPY', '0,125 €', '12 345 678 901 234 567,89 €']],
    ] as const) {
      await change({ locale });
      await page.goto(pageOf(item));
      for (const [i, text] of shown.entries()) {
        await expect(valueOf(page, prices[i])).toHaveText(text);
      }
    }
  });

  test('a public wishlist shows prices with their currency @ui-formats', async ({ page }) => {
    const wishlist = await create('/api/wishlists', { name: 'Jazz', visibility: 'public' });
    const wish = { wishlist, visibility: 'public' };
    await create('/api/wishes', { ...wish, name: 'Blue Train', price: '1234.5', currency: 'USD' });
    await create('/api/wishes', { ...wish, name: 'Giant Steps', price: '19,99', currency: 'EUR' });

    await page.goto(publicPageOf(wishlist));
    const rows = page.getByTestId('shared-wishlist-detail').locator('tbody tr');
    await expect(rows.filter({ hasText: 'Blue Train' })).toContainText('$1,234.50');
    await expect(rows.filter({ hasText: 'Giant Steps' })).toContainText('19,99 EUR');

    await logIn(page);
    await page.goto(pageOf(wishlist));
    const cards = page.getByTestId('wish-card');
    await expect(cards.filter({ hasText: 'Blue Train' })).toContainText('$1,234.50');
  });

  test('countries are shown and chosen by name @ui-formats', async ({ page }) => {
    const known = await field('country', 'FR');
    const unknown = await field('country', 'QX');
    await change({ locale: 'pl' });
    await logIn(page);
    await page.goto(pageOf(item));
    await expect(valueOf(page, known)).toHaveText('🇫🇷 Francja');
    await expect(valueOf(page, unknown)).toHaveText('QX');

    await page.goto(`${pageOf(item)}/edit`);
    const select = page.getByTestId('datum-value-0');
    await expect(select).toHaveValue('FR');
    // All countries and an empty entry
    await expect(select.locator('option')).toHaveCount(250);
    const names = await select.locator('option').allTextContents();
    expect(names.findIndex((name) => name.includes('Łotwa'))).toBeLessThan(
      names.findIndex((name) => name.includes('Macedonia'))
    );
    await select.selectOption({ label: '🇩🇪 Niemcy' });
    await expect(page.getByTestId('datum-value-1')).toHaveValue('QX');
    await page.getByTestId('datum-label-1').fill('Pressed in');
    await page.getByTestId('item-submit').click();

    await expect(valueOf(page, known)).toHaveText('🇩🇪 Niemcy');
    await expect(valueOf(page, unknown)).toHaveText('QX');
    const saved = await (await client.get(unknown, 'application/json')).json();
    expect(saved).toMatchObject({ label: 'Pressed in', value: 'QX' });
  });

  test('Markdown is formatted without running anything @ui-formats', async ({ page }) => {
    const requests: string[] = [];
    page.on('request', (request) => requests.push(request.url()));
    page.on('dialog', () => {
      throw new Error('A script ran');
    });
    const text = [
      '**Bold** and `code`',
      '',
      '1. First',
      '2. Second',
      '',
      '[Site](https://example.com/a) [Bad](JaVaScRiPt:alert(1)) [Worse](java&Tab;script:alert(1))',
      '',
      '![Cover](https://tracker.example/pixel.png)',
      '',
      '<script>alert(1)</script>',
      '',
      '<img src="https://tracker.example/x" onerror="alert(1)">',
    ].join('\n');
    const notes = await field('markdown', text);
    const res = await client.patch(item, { description: text });
    expect(res.status(), await res.text()).toBe(200);

    const check = async () => {
      for (const block of [valueOf(page, notes), page.getByTestId('item-description')]) {
        const markdown = block.locator('.markdown');
        await expect(markdown.locator('strong')).toHaveText('Bold');
        await expect(markdown.locator('code')).toHaveText('code');
        await expect(markdown.locator('ol > li')).toHaveText(['First', 'Second']);
        const links = markdown.locator('a');
        await expect(links).toHaveText(['Site', 'Cover']);
        await expect(links.first()).toHaveAttribute('href', 'https://example.com/a');
        await expect(links.first()).toHaveAttribute('rel', 'noopener noreferrer');
        await expect(markdown).toContainText('Bad Worse');
        await expect(markdown).toContainText('<script>alert(1)</script>');
        await expect(markdown.locator('script, img')).toHaveCount(0);
      }
    };
    await page.goto(publicPageOf(item));
    await check();
    await logIn(page);
    await page.goto(pageOf(item));
    await check();
    expect(requests.filter((url) => url.includes('tracker.example'))).toEqual([]);
  });

  test('stored values that nobody can format are shown as they are @ui-formats', async ({
    page,
  }) => {
    const price = await field('price', '5', { currency: 'EUR' });
    const oddCurrency = await field('price', '7.5', { currency: 'EUR' });
    const date = await field('date', '2026-03-09');
    const country = await field('country', 'FR');
    const store = (path: string, value: string, currency: string | null = null) =>
      getPool().query('UPDATE koi_datum SET value = $2, currency = $3 WHERE id = $1', [
        id(path),
        value,
        currency,
      ]);
    await store(price, 'about 5', 'EUR');
    await store(oddCurrency, '7.5', 'E1');
    await store(date, 'last summer');
    await store(country, 'France');
    await getPool().query(`UPDATE koi_log SET logged_at = '2026-03-09 03:04:05'`);
    await getPool().query(
      `UPDATE koi_user SET timezone = 'Mars/Olympus', locale = '!?', date_format = 'Y.m.d'`
    );
    await logIn(page);

    await page.goto(pageOf(item));
    await expect(valueOf(page, price)).toHaveText('about 5 EUR');
    await expect(valueOf(page, oddCurrency)).toHaveText('7.5 E1');
    await expect(valueOf(page, date)).toHaveText('last summer');
    await expect(valueOf(page, country)).toHaveText('France');
    await page.goto('/history');
    await expect(page.getByTestId('history-row').first().getByRole('time')).toHaveAttribute(
      'title',
      '2026-03-09 03:04:05'
    );
    await page.goto(`${pageOf(item)}/edit`);
    await expect(page.getByTestId('datum-value-3').locator('option')).toHaveCount(251);
  });
});
