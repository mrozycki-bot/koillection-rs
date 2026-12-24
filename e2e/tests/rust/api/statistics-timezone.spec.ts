import { test, expect, APIResponse } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

type Bucket = { abscissa: string; count: number };
type Year = { year: number; days: { date: string; count: number }[] };
type Point = { date: string; total: number };

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP shows statistics only on its pages and has no API for them. Its charts
// group the dates of the first two tests in the same way.
test.describe('@api-statistics-timezone Statistics in the timezone of the owner', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function setTimezone(timezone: string) {
    const res = await client.patch('/api/me', { timezone });
    expect(res.status(), await res.text()).toBe(200);
  }

  /** Creates a public item for each date and moves it and its log entry to that date. */
  async function createItemsAt(dates: string[]) {
    const collection = await client.post('/api/collections', {
      title: 'Records',
      visibility: 'public',
    });
    expect(collection.status(), await collection.text()).toBe(201);
    const collectionId = (await collection.json()).id;
    for (const date of dates) {
      const res = await client.post('/api/items', {
        name: `Item ${date}`,
        collection: `/api/collections/${collectionId}`,
        visibility: 'public',
      });
      expect(res.status(), await res.text()).toBe(201);
      const { id } = await res.json();
      await getPool().query('UPDATE koi_item SET created_at = $2::timestamp WHERE id = $1', [
        id,
        date,
      ]);
      const log = await getPool().query(
        'UPDATE koi_log SET logged_at = $2::timestamp WHERE object_id = $1',
        [id, date]
      );
      expect(log.rowCount).toBe(1);
    }
  }

  /** The date-based statistics, without empty buckets. */
  async function dated(res: APIResponse) {
    expect(res.status(), await res.text()).toBe(200);
    const body = await res.json();
    const filled = (chart: Bucket[]) =>
      Object.fromEntries(chart.filter((b) => b.count > 0).map((b) => [b.abscissa, b.count]));
    return {
      calendar: (body.calendar as Year[]).map(({ year, days }) => [
        year,
        Object.fromEntries(days.map((d) => [d.date, d.count])),
      ]),
      hours: filled(body.hoursChart),
      weekDays: filled(body.weekDaysChart),
      monthDays: filled(body.monthDaysChart),
      months: filled(body.monthsChart),
      evolution: Object.fromEntries((body.itemsEvolution as Point[]).map((p) => [p.date, p.total])),
    };
  }

  test('own statistics follow daylight saving time', async () => {
    await setTimezone('America/Los_Angeles');
    await createItemsAt([
      '2026-01-01 03:00',
      '2026-03-01 05:00',
      '2026-03-08 09:30',
      '2026-03-08 10:30',
      '2026-07-01 06:59',
    ]);

    expect(await dated(await client.get('/api/statistics'))).toEqual({
      calendar: [
        [2026, { '2026-02-28': 1, '2026-03-08': 2, '2026-06-30': 1 }],
        [2025, { '2025-12-31': 1 }],
      ],
      hours: { 1: 1, 3: 1, 19: 1, 21: 1, 23: 1 },
      weekDays: { Sun: 2, Tue: 1, Wed: 1, Sat: 1 },
      monthDays: { 8: 2, 28: 1, 30: 1, 31: 1 },
      months: { Feb: 1, Mar: 2, Jun: 1, Dec: 1 },
      evolution: { '2025-12-31': 1, '2026-02-28': 2, '2026-03-08': 4, '2026-06-30': 5 },
    });
  });

  test('shared statistics use the timezone of the owner, not of the visitor', async ({
    request,
  }) => {
    await setTimezone('Pacific/Kiritimati');
    await createItemsAt(['2025-12-31 09:30', '2025-12-31 10:30']);
    const expected = {
      calendar: [
        [2026, { '2026-01-01': 1 }],
        [2025, { '2025-12-31': 1 }],
      ],
      hours: { 0: 1, 23: 1 },
      weekDays: { Wed: 1, Thu: 1 },
      monthDays: { 1: 1, 31: 1 },
      months: { Jan: 1, Dec: 1 },
      evolution: { '2025-12-31': 1, '2026-01-01': 2 },
    };
    expect(await dated(await client.get('/api/statistics'))).toEqual(expected);

    const bob = await seedUser({ username: 'bob' });
    const visitor = new ApiClient(request);
    await visitor.authenticate(bob.username, bob.password);
    const timezone = await visitor.patch('/api/me', { timezone: 'America/Los_Angeles' });
    expect(timezone.status(), await timezone.text()).toBe(200);

    const path = '/api/shared/alice/statistics';
    expect(await dated(await visitor.get(path)), 'signed-in visitor').toEqual(expected);
    visitor.setToken(null);
    expect(await dated(await visitor.get(path)), 'anonymous visitor').toEqual(expected);
  });

  test('an unknown timezone counts as UTC', async () => {
    await setTimezone('Mars/Olympus_Mons');
    await createItemsAt(['2025-12-31 23:30']);

    const statistics = await dated(await client.get('/api/statistics'));
    expect(statistics.calendar).toEqual([[2025, { '2025-12-31': 1 }]]);
    expect(statistics.hours).toEqual({ 23: 1 });
    expect(statistics.evolution).toEqual({ '2025-12-31': 1 });
  });
});
