import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

type Totals = Record<string, Record<string, number>>;

test.afterAll(async () => {
  await closePool();
});

// PHP rounds totals to floating point numbers, and has no sorting or advanced search in its API.
test.describe('@api-price-totals Price totals of collections', () => {
  let alice: SeededUser;
  let client: ApiClient;
  let parent: string;
  let child: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    parent = await create('/api/collections', { title: 'Media' });
    child = await create('/api/collections', { title: 'Records', parent });
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  const idOf = (iri: string) => iri.split('/').pop()!;

  const addItem = (quantity: number, extra = {}) =>
    create('/api/items', { name: 'Item', quantity, collection: child, ...extra });

  const addPrice = (item: string, value: string, extra = {}) =>
    create('/api/data', { item, type: 'price', label: 'Price', currency: 'EUR', value, ...extra });

  /** The stored text, because JavaScript numbers would hide lost digits. */
  async function stored(iri: string): Promise<string> {
    const res = await getPool().query(
      'SELECT cached_values::text AS text FROM koi_collection WHERE id = $1',
      [idOf(iri)]
    );
    return res.rows[0].text;
  }

  async function totals(iri: string, visibility = 'public'): Promise<Totals> {
    // PHP stores an empty map as a list
    return { ...JSON.parse(await stored(iri)).prices[`${visibility}Prices`] };
  }

  test('totals are exact, also with many digits @api-price-totals', async () => {
    await addPrice(await addItem(1), '0.10');
    const own = await create('/api/items', { name: 'Own', quantity: 1, collection: parent });
    await addPrice(own, '0.20');
    await addPrice(own, '12345678901234567.89', { label: 'Big' });
    const text = await stored(parent);
    expect(text).toContain('"Price":{"EUR":0.3}');
    expect(text).toContain('"Big":{"EUR":12345678901234567.89}');
  });

  test('a price too long to store does not break the others @api-price-totals', async () => {
    const item = await addItem(1);
    await addPrice(item, '9'.repeat(400), { label: 'Huge' });
    await addPrice(item, '2');
    expect(await totals(child)).toEqual({ Huge: { EUR: 0 }, Price: { EUR: 2 } });
    expect((await client.get(child)).status()).toBe(200);
  });

  test('sorting and advanced search accept .99 @api-price-totals', async () => {
    for (const [name, value] of [['Two', '2'], ['Cheap', '.99'], ['Half', '0.5'], ['Ten', '10']]) {
      await addPrice(await addItem(1, { name }), value);
    }
    const names = (body: { name: string }[]) => body.map((item) => item.name);

    const sorted = await client.get(`${child}/items?sort=Price&direction=ASC`);
    expect(names((await sorted.json()).member)).toEqual(['Half', 'Cheap', 'Two', 'Ten']);

    const search = async (operator: string, value: string) => {
      const filter = { type: 'datum', datumLabel: 'Price', datumType: 'price', operator, value };
      const res = await client.post('/api/advanced-searches/execute', {
        blocks: [{ filters: [filter] }],
      });
      expect(res.status(), await res.text()).toBe(200);
      return names((await res.json()).items).sort();
    };
    expect(await search('equal', '0.99')).toEqual(['Cheap']);
    expect(await search('equal', '.99')).toEqual(['Cheap']);
    expect(await search('not-equal', '2')).toEqual(['Cheap', 'Half', 'Ten']);
    expect(await search('inferior', '1')).toEqual(['Cheap', 'Half']);
  });
});
