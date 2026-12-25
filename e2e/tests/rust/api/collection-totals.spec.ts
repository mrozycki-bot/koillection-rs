import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP shows these numbers only on its pages, and its API does not contain them.
test.describe('@api-collection-totals Counters and price totals of collections', () => {
  let alice: SeededUser;
  let owner: ApiClient;
  let member: ApiClient;
  let visitor: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    const bob = await seedUser({ username: 'bob' });
    owner = new ApiClient(request);
    await owner.authenticate(alice.username, alice.password);
    member = new ApiClient(request);
    await member.authenticate(bob.username, bob.password);
    visitor = new ApiClient(request);
  });

  async function read(path: string, reader = owner) {
    const res = await reader.get(path, 'application/json');
    expect(res.status(), await res.text()).toBe(200);
    return res.json();
  }

  async function create(path: string, data: unknown): Promise<string> {
    const res = await owner.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  const addCollection = (title: string, parent?: string, visibility = 'public') =>
    create('/api/collections', { title, parent, visibility });
  const addItem = (name: string, collection: string, visibility = 'public', quantity = 1) =>
    create('/api/items', { name, collection, visibility, quantity });
  const addPrice = (item: string, value: string, currency: string, label = 'Price', visibility = 'public') =>
    create('/api/data', { item, type: 'price', label, value, currency, visibility });

  const counters = (collections: number, items: number) => ({ collections, items });
  const total = (label: string, ...amounts: [string | null, string][]) => ({
    label,
    amounts: amounts.map(([currency, value]) => ({ currency, value })),
  });

  /** "Main" has a public, an internal and a private subcollection. The last contains a public item. */
  async function addMain() {
    const main = await addCollection('Main');
    const open = await addCollection('Open', main);
    const deep = await addCollection('Deep', open);
    const members = await addCollection('Members', main, 'internal');
    const secret = await addCollection('Secret', main, 'private');
    await addPrice(await addItem('a', main), '0.10', 'EUR');
    await addPrice(await addItem('b', deep, 'public', 2), '0.10', 'EUR');
    await addPrice(await addItem('c', open), '5.5', 'USD');
    await addPrice(await addItem('d', members), '7', 'EUR');
    await addPrice(await addItem('e', main, 'private'), '100', 'EUR');
    const hidden = await addItem('f', secret);
    await addPrice(hidden, '1000', 'GBP', 'Paid in secret');
    await addPrice(await addItem('g', main), '20', 'CHF', 'Real value', 'private');
    return { main, open, deep, members, secret, hidden };
  }

  test('each viewer gets the totals of what they may see @api-collection-totals', async () => {
    const { main, open, secret } = await addMain();
    expect(await read(`/api/collections/${main}/totals`)).toEqual({
      counters: counters(4, 7),
      prices: [
        total('Paid in secret', ['GBP', '1000']),
        total('Price', ['EUR', '107.3'], ['USD', '5.5']),
        total('Real value', ['CHF', '20']),
      ],
    });

    const shared = `/api/shared/alice/collections/${main}`;
    const forMember = await read(shared, member);
    expect(forMember.totals).toEqual({
      counters: counters(3, 5),
      prices: [total('Price', ['EUR', '7.3'], ['USD', '5.5'])],
    });
    const forVisitor = await read(shared, visitor);
    expect(forVisitor.totals).toEqual({
      counters: counters(2, 4),
      prices: [total('Price', ['EUR', '0.3'], ['USD', '5.5'])],
    });
    expect(forVisitor.children.map((c: { id: string; counters: unknown }) => [c.id, c.counters])).toEqual([
      [open, counters(1, 2)],
    ]);
    for (const [viewer, collections, items] of [[visitor, 3, 4], [member, 4, 5]] as const) {
      const profile = await read('/api/shared/alice', viewer);
      expect([profile.collectionsCount, profile.itemsCount]).toEqual([collections, items]);
      expect(profile.collections[0].counters).toEqual(counters(collections - 1, items));
      const answers = JSON.stringify([
        await read(shared, viewer),
        profile,
        await read('/api/shared/alice/collections', viewer),
      ]);
      expect(answers).not.toMatch(/cachedValues|cached_values|Real value|CHF|Paid in secret|GBP/);
    }
    expect((await visitor.get(`/api/shared/alice/collections/${secret}`)).status()).toBe(404);
  });

  test('a public entry inside something hidden is not counted @api-collection-totals', async () => {
    const { main, secret, hidden } = await addMain();
    // The app never stores this, but an older database can contain it
    for (const [table, column, id] of [['koi_item', 'id', hidden], ['koi_datum', 'item_id', hidden]]) {
      await getPool().query(`UPDATE ${table} SET final_visibility = 'public' WHERE ${column} = $1`, [id]);
    }
    await insertMany('koi_collection', alice.id, 1, () => ({ title: 'Lost', parent_id: secret }));
    const { totals } = await read(`/api/shared/alice/collections/${main}`, visitor);
    expect(totals.counters).toEqual(counters(2, 4));
    expect(totals.prices.map((p: { label: string }) => p.label)).toEqual(['Price']);
    const profile = await read('/api/shared/alice', visitor);
    expect([profile.collectionsCount, profile.itemsCount]).toEqual([3, 4]);
  });

  test('only lists that ask for them contain counters @api-collection-totals', async () => {
    const { main, open, members, secret } = await addMain();
    const roots = '/api/collections?parent=null';
    const children = `/api/collections/${main}/children`;
    for (const path of [roots, children, `/api/collections/${main}`, `${children}?withColumns=true`]) {
      expect(JSON.stringify(await read(path)), path).not.toMatch(/counters|prices/);
    }
    const inList = async (path: string) =>
      (await read(path)).map((c: { id: string; counters: unknown }) => [c.id, c.counters]);
    expect(await inList(`${roots}&withCounters=true`)).toEqual([[main, counters(4, 7)]]);
    expect(await inList(`${children}?withCounters=true`)).toEqual([
      [members, counters(0, 1)],
      [open, counters(1, 2)],
      [secret, counters(0, 1)],
    ]);
    expect(await read('/api/collections/counters')).toEqual(counters(5, 7));

    // Others learn nothing
    expect(await read('/api/collections/counters', member)).toEqual(counters(0, 0));
    expect(await read(`${children}?withCounters=true`, member)).toEqual([]);
    expect((await member.get(`/api/collections/${main}/totals`)).status()).toBe(404);
    expect((await visitor.get(`/api/collections/${main}/totals`)).status()).toBe(401);
    expect((await visitor.get('/api/collections/counters')).status()).toBe(401);
  });

  test('stored values in any form do not matter @api-collection-totals', async () => {
    const { main } = await addMain();
    const path = `/api/collections/${main}/totals`;
    const expected = await read(path);
    for (const stored of ['{}', '[]', 'null', '{"counters":[],"prices":{"publicPrices":[{"EUR":"x"}]}}']) {
      await getPool().query('UPDATE koi_collection SET cached_values = $1::json', [stored]);
      expect(await read(path), stored).toEqual(expected);
      expect((await read('/api/collections?parent=null&withCounters=true'))[0].counters).toEqual(counters(4, 7));
      expect((await read(`/api/shared/alice/collections/${main}`, visitor)).totals.counters).toEqual(counters(2, 4));
    }
  });

  test('odd prices @api-collection-totals', async () => {
    const main = await addCollection('Main');
    const [normal, negative] = await insertMany('koi_item', alice.id, 2, (i) => ({
      name: `Item ${i}`,
      collection_id: main,
      quantity: i === 0 ? 3 : -2,
    }));
    const add = (item_id: string, label: string | null, value: string | null, currency: string | null) =>
      insertMany('koi_datum', alice.id, 1, () => ({
        item_id, label, value, currency, type: 'price', visibility: 'public', final_visibility: 'public',
      }));
    await add(normal, 'Mixed', '.99', null);
    await add(normal, 'Mixed', '2', '');
    await add(normal, 'Mixed', '1', 'USD');
    await add(normal, 'Mixed', '1', 'EUR');
    await add(negative, 'Debt', '1.25', 'EUR');
    await add(normal, 'Nothing', 'about 5', 'EUR');
    await add(normal, 'Nothing', null, 'EUR');
    await add(normal, null, '12345678901234567.89', 'EUR');
    expect((await read(`/api/collections/${main}/totals`)).prices).toEqual([
      total('', ['EUR', '37037036703703703.67']),
      total('Debt', ['EUR', '-2.5']),
      total('Mixed', ['EUR', '3'], ['USD', '3'], [null, '8.97']),
      total('Nothing', ['EUR', '0']),
    ]);
  });

  test('the numbers follow every change @api-collection-totals', async () => {
    const first = await addCollection('First');
    const second = await addCollection('Second');
    const child = await addCollection('Child', first);
    const item = await addItem('Item', child);
    const price = await addPrice(item, '2', 'EUR');
    const check = async (id: string, collections: number, items: number, ...prices: string[]) =>
      expect(await read(`/api/collections/${id}/totals`)).toEqual({
        counters: counters(collections, items),
        prices: prices.map((value) => total('Price', ['EUR', value])),
      });
    await check(first, 1, 1, '2');
    await owner.patch(`/api/items/${item}`, { quantity: 3 });
    await check(first, 1, 1, '6');
    await owner.patch(`/api/data/${price}`, { value: '5' });
    await check(first, 1, 1, '15');
    await owner.patch(`/api/collections/${child}`, { parent: `/api/collections/${second}` });
    await check(first, 0, 0);
    await check(second, 1, 1, '15');
    await owner.patch(`/api/collections/${child}`, { visibility: 'private' });
    const shared = await read(`/api/shared/alice/collections/${second}`, visitor);
    expect(shared.totals).toEqual({ counters: counters(0, 0), prices: [] });
    await owner.delete(`/api/items/${item}`);
    await check(second, 1, 0);
  });

  test('wildcards in a filter are ordinary characters @api-collection-totals', async () => {
    const main = await addCollection('Main');
    const names = ['100% wool', 'snake_case', String.raw`back\slash`, 'plain'];
    for (const name of names) {
      await addItem(name, main);
      await addCollection(name, main);
    }
    for (const [text, name] of [['%', names[0]], ['_', names[1]], ['\\', names[2]], ['0% W', names[0]]]) {
      const query = encodeURIComponent(text);
      const items = await read(`/api/collections/${main}/items?name=${query}`);
      expect(items.map((i: { name: string }) => i.name), text).toEqual([name]);
      for (const path of [`/api/collections/${main}/children?`, '/api/collections?']) {
        const found = await read(`${path}title=${query}`);
        expect(found.map((c: { title: string }) => c.title), `${path} ${text}`).toEqual([name]);
      }
    }
  });

  test('a long list has its counters without a request for each entry @api-collection-totals', async () => {
    const collections = await insertMany('koi_collection', alice.id, 250, (i) => ({ title: numbered('Shelf', i) }));
    await insertMany('koi_item', alice.id, 10_000, (i) => ({
      name: `Item ${i}`,
      collection_id: collections[i % 200],
    }));
    const started = Date.now();
    const page = await read('/api/collections?parent=null&withCounters=true&itemsPerPage=200');
    expect(Date.now() - started).toBeLessThan(2000);
    expect(page).toHaveLength(200);
    expect(page.every((c: { counters: { items: number } }) => c.counters.items === 50)).toBe(true);
  });
});
