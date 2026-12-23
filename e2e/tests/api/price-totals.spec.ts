import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, uuidv7, SeededUser } from '../../fixtures/db';
import { insertMany, insertRows } from '../../fixtures/bulk';
import { ApiClient } from '../../fixtures/api-client';

type Totals = Record<string, Record<string, number>>;

test.afterAll(async () => {
  await closePool();
});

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

  async function change(iri: string, data: unknown): Promise<void> {
    const res = await client.patch(iri, data);
    expect(res.status(), await res.text()).toBe(200);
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

  test('a price counts once per copy, also in the parent @api-price-totals', async () => {
    await addPrice(await addItem(3), '10');
    expect(await totals(child)).toEqual({ Price: { EUR: 30 } });
    expect(await totals(parent)).toEqual({ Price: { EUR: 30 } });

    // The number of items does not depend on the quantity
    const { counters } = JSON.parse(await stored(parent));
    expect(counters.publicCounters).toEqual({ children: 1, items: 1 });
  });

  test('changing only the quantity refreshes the totals @api-price-totals', async () => {
    const item = await addItem(1);
    await addPrice(item, '10');
    await change(item, { quantity: 4 });
    expect(await totals(child)).toEqual({ Price: { EUR: 40 } });
    expect(await totals(parent)).toEqual({ Price: { EUR: 40 } });
  });

  test('a price without a leading zero counts @api-price-totals', async () => {
    await addPrice(await addItem(2), '.99');
    expect(await totals(child)).toEqual({ Price: { EUR: 1.98 } });
    expect(await totals(parent)).toEqual({ Price: { EUR: 1.98 } });
  });

  test('values that are not a price count as 0 @api-price-totals', async () => {
    const item = await addItem(2);
    // Such values can come from older versions, which did not check them
    const invalid = ['', '-5', '12,50', '1 000', '1,000.00', '5.', '.', '1e3', '+5', ' 5', '5 €', 'abc', 'NaN', null];
    await insertRows(
      'koi_datum',
      invalid.map((value, i) => ({
        id: uuidv7(),
        item_id: idOf(item),
        owner_id: alice.id,
        type: 'price',
        label: `Bad ${i}`,
        currency: 'EUR',
        value,
        visibility: 'public',
        final_visibility: 'public',
        created_at: '2026-01-15T12:00:00',
      }))
    );
    await addPrice(item, '12.5');

    const zeros = Object.fromEntries(invalid.map((_, i) => [`Bad ${i}`, { EUR: 0 }]));
    expect(await totals(child)).toEqual({ ...zeros, Price: { EUR: 25 } });
  });

  test('labels, currencies and visibilities have their own totals @api-price-totals', async () => {
    const open = await addItem(2);
    await addPrice(open, '10');
    await addPrice(open, '7', { label: 'Value', currency: 'USD' });
    await addPrice(open, '3', { label: 'Paid', visibility: 'private' });
    await addPrice(await addItem(1, { visibility: 'internal' }), '5');
    await addPrice(await addItem(1, { visibility: 'private' }), '100', { currency: 'JPY' });
    const own = await create('/api/items', { name: 'Own', quantity: 1, collection: parent });
    await addPrice(own, '1.25');
    await addPrice(own, '4', { label: 'Value', currency: 'JPY' });

    expect(await totals(child)).toEqual({ Price: { EUR: 20 }, Value: { USD: 14 } });
    expect(await totals(child, 'internal')).toEqual({ Price: { EUR: 5 } });
    expect(await totals(child, 'private')).toEqual({ Paid: { EUR: 6 }, Price: { JPY: 100 } });
    expect(await totals(parent)).toEqual({ Price: { EUR: 21.25 }, Value: { USD: 14, JPY: 4 } });
    expect(await totals(parent, 'internal')).toEqual({ Price: { EUR: 5 } });
    expect(await totals(parent, 'private')).toEqual({ Paid: { EUR: 6 }, Price: { JPY: 100 } });
  });

  test('a collection with more items than one page is counted completely @api-price-totals', async () => {
    const ids = await insertMany('koi_item', alice.id, 150, () => ({
      name: 'Bulk',
      collection_id: idOf(child),
      quantity: 2,
    }));
    await insertMany('koi_datum', alice.id, 150, (i) => ({
      item_id: ids[i],
      type: 'price',
      label: 'Price',
      currency: 'EUR',
      value: '0.25',
      visibility: 'public',
      final_visibility: 'public',
    }));
    await addPrice(await addItem(1), '1');
    expect(await totals(parent)).toEqual({ Price: { EUR: 76 } });
  });

  // PHP rounds totals to floating point numbers, and has no sorting or advanced search in its API.
  if (process.env.TARGET === 'rust-yew') {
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
  }
});
