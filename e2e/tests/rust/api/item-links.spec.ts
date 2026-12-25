import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

type Item = { id: string; name: string };

// Legacy PHP has these links only on its pages, and its API does not contain them.
test.describe('@api-item-links Previous and next item', () => {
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

  const addCollection = (sortingProperty: string | null = null, sortingDirection = 'ASC') =>
    create('/api/collections', {
      title: 'Main',
      visibility: 'public',
      itemsDisplayConfiguration: { sortingProperty, sortingDirection },
    });
  const addItem = (collection: string, name: string, visibility = 'public', tags: string[] = []) =>
    create('/api/items', { collection, name, visibility, tags });
  const addField = (item: string, value: string, visibility = 'public', type = 'number') =>
    create('/api/data', { item, type, label: 'Rank', value, visibility });

  const names = (items: Item[]) => items.map((item) => item.name);
  const shared = '/api/shared/alice';

  /** The links of each item lead to the entries before and after it in the list. */
  async function expectLinks(items: Item[], neighboursOf: (id: string) => Promise<unknown>) {
    const link = (item?: Item) => (item ? { id: item.id, name: item.name } : null);
    for (const [i, item] of items.entries()) {
      expect(await neighboursOf(item.id), item.name).toEqual({
        previous: link(items[i - 1]),
        next: link(items[i + 1]),
      });
    }
  }

  const ownerLinks = (id: string) => read(`/api/items/${id}/neighbours`);
  const sharedLinks = (viewer: ApiClient, base = shared) => async (id: string) =>
    (await read(`${base}/items/${id}`, viewer)).neighbours;

  /** The owner's list as the web app requests it. */
  const ownerList = (collection: string, sort = '', direction = 'ASC') =>
    read(`/api/collections/${collection}/items?sort=${sort}&direction=${direction}`);

  /** The public list, which is the same on both pages. */
  async function publicList(collection: string, viewer: ApiClient): Promise<Item[]> {
    const { items } = await read(`${shared}/collections/${collection}`, viewer);
    const other = await read(`${shared}/collections/${collection}/items`, viewer);
    expect(names(other)).toEqual(names(items));
    return items;
  }

  test('first, middle, last and only item @api-item-links', async () => {
    const main = await addCollection();
    for (const name of ['b', 'C', 'a']) await addItem(main, name);
    const items = await ownerList(main);
    expect(names(items)).toEqual(['a', 'b', 'C']);
    await expectLinks(items, ownerLinks);
    await expectLinks(await publicList(main, visitor), sharedLinks(visitor));

    const alone = await addItem(await addCollection(), 'Alone');
    expect(await ownerLinks(alone)).toEqual({ previous: null, next: null });
    expect(await sharedLinks(visitor)(alone)).toEqual({ previous: null, next: null });
  });

  test('only the owner can ask for the links, and the item itself is unchanged @api-item-links', async () => {
    const main = await addCollection();
    const item = await addItem(main, 'a');
    await addItem(main, 'b');
    expect(JSON.stringify(await read(`/api/items/${item}`))).not.toMatch(/neighbours|previous|next/);
    expect((await member.get(`/api/items/${item}/neighbours`)).status()).toBe(404);
    expect((await visitor.get(`/api/items/${item}/neighbours`)).status()).toBe(401);
    expect((await owner.get('/api/items/unknown/neighbours')).status()).toBe(404);
  });

  for (const [direction, expected] of [
    ['DESC', ['ten', 'nine', 'same A', 'same B', 'none A', 'none B']],
    ['ASC', ['same A', 'same B', 'nine', 'ten', 'none A', 'none B']],
  ] as const) {
    test(`a field sorts lists and links, ${direction} @api-item-links`, async () => {
      const main = await addCollection('Rank', direction);
      const values = { 'none B': null, 'same B': '1', ten: '10', 'none A': null, nine: '9', 'same A': '1' };
      for (const [name, value] of Object.entries(values)) {
        const id = await addItem(main, name);
        if (value) await addField(id, value);
      }
      const items = await ownerList(main, 'Rank', direction);
      expect(names(items)).toEqual(expected);
      await expectLinks(items, ownerLinks);
      const visible = await publicList(main, visitor);
      expect(names(visible)).toEqual(expected);
      await expectLinks(visible, sharedLinks(visitor));
    });
  }

  test('a field sorts numbers by value, and other values after them @api-item-links', async () => {
    const ascending = [
      '-100000000000000000000000000.5', '-20', '-3', '-1.5', '-1.2', '-0.25', '0', '.5', '0.75', '1.05', '1.5', '2',
      '007', '10', '1000000000', '99999999999999999999', '100000000000000000000', '1' + '0'.repeat(200_000),
    ];
    // Data from other sources can hold values that only look like numbers. They are sorted as texts
    const texts = ['', '1e5', '5,5', 'NaN', 'unknown'];
    for (const direction of ['ASC', 'DESC']) {
      const main = await addCollection('Rank', direction);
      const values = [...texts, ...ascending].reverse();
      const items = await insertMany('koi_item', alice.id, values.length + 1, (i) => ({
        name: (values[i] ?? 'missing').slice(0, 40), collection_id: main,
      }));
      await insertMany('koi_datum', alice.id, values.length, (i) => ({
        item_id: items[i], label: 'Rank', type: 'number', value: values[i],
        visibility: 'public', final_visibility: 'public',
      }));
      const ordered = direction === 'ASC' ? [...ascending, ...texts] : [...ascending].reverse().concat([...texts].reverse());
      const expected = [...ordered, 'missing'].map((name) => name.slice(0, 40));
      const list = await ownerList(main, 'Rank', direction);
      expect(names(list)).toEqual(expected);
      expect(names(await publicList(main, visitor))).toEqual(expected);
      await expectLinks(list, ownerLinks);
    }
  });

  test('equal names, dates and quantities neither skip nor repeat an item @api-item-links', async () => {
    for (const sort of [null, 'createdAt', 'koi-quantity', 'Rank']) {
      for (const direction of ['ASC', 'DESC']) {
        const main = await addCollection(sort, direction);
        await insertMany('koi_item', alice.id, 5, () => ({ name: 'Same', collection_id: main }));
        const items = await ownerList(main, sort ?? '', direction);
        expect(new Set(items.map((i: Item) => i.id)).size).toBe(5);
        await expectLinks(items, ownerLinks);
        const visible = await publicList(main, visitor);
        expect(visible.map((i) => i.id)).toEqual(items.map((i: Item) => i.id));
        await expectLinks(visible, sharedLinks(visitor));
      }
    }
  });

  test('visitors never hear of hidden items @api-item-links', async () => {
    const main = await addCollection();
    const hidden = [await addItem(main, 'b private', 'private'), await addItem(main, 'c internal', 'internal')];
    const [first] = [await addItem(main, 'a'), await addItem(main, 'd')];
    for (const [viewer, expected] of [
      [visitor, ['a', 'd']],
      [member, ['a', 'c internal', 'd']],
    ] as const) {
      const items = await publicList(main, viewer);
      expect(names(items)).toEqual(expected);
      await expectLinks(items, sharedLinks(viewer));
    }
    expect(names(await ownerList(main))).toEqual(['a', 'b private', 'c internal', 'd']);
    await expectLinks(await ownerList(main), ownerLinks);

    const forVisitor = JSON.stringify(await read(`${shared}/items/${first}`, visitor));
    expect(forVisitor).not.toMatch(new RegExp(`private"|internal|${hidden.join('|')}`));
    const forMember = JSON.stringify(await read(`${shared}/items/${first}`, member));
    expect(forMember).not.toMatch(new RegExp(`b private|${hidden[0]}`));
  });

  test('the order tells visitors nothing about hidden fields @api-item-links', async () => {
    const main = await addCollection('Rank');
    await addField(await addItem(main, 'a'), '4', 'private');
    await addField(await addItem(main, 'b'), '3', 'internal');
    await addField(await addItem(main, 'c'), '2');
    await addField(await addItem(main, 'd'), '1', 'private');
    expect(names(await ownerList(main, 'Rank'))).toEqual(['d', 'c', 'b', 'a']);
    await expectLinks(await ownerList(main, 'Rank'), ownerLinks);
    // Values that are hidden count as missing
    for (const [viewer, expected] of [
      [visitor, ['c', 'a', 'b', 'd']],
      [member, ['c', 'b', 'a', 'd']],
    ] as const) {
      const items = await publicList(main, viewer);
      expect(names(items)).toEqual(expected);
      await expectLinks(items, sharedLinks(viewer));
    }

    const secret = await addCollection('Secret rank');
    const item = await addItem(secret, 'x');
    await create('/api/data', { item, type: 'number', label: 'Secret rank', value: '1', visibility: 'private' });
    for (const path of [`collections/${secret}`, `collections/${secret}/items`, `items/${item}`]) {
      expect(JSON.stringify(await read(`${shared}/${path}`, visitor)), path).not.toContain('Secret rank');
    }
  });

  test('an item opened through a tag has the neighbours of the tag @api-item-links', async () => {
    const tag = await create('/api/tags', { label: 'Tag', visibility: 'public' });
    const [one, two] = [await addCollection(), await addCollection()];
    const tags = [`/api/tags/${tag}`];
    const first = await addItem(one, 'a', 'public', tags);
    await addItem(one, 'b');
    await addItem(two, 'c', 'private', tags);
    await addItem(two, 'd', 'internal', tags);
    await addItem(two, 'e', 'public', tags);
    const base = `${shared}/tags/${tag}`;
    const check = async (viewer: ApiClient, expected: string[]) => {
      const { items } = await read(base, viewer);
      expect(names(items)).toEqual(expected);
      await expectLinks(items, sharedLinks(viewer, base));
    };
    await check(visitor, ['a', 'e']);
    await check(member, ['a', 'd', 'e']);
    expect((await sharedLinks(visitor)(first)).next.name).toBe('b');

    // The tag has its own setting
    const { id } = await read(`/api/tags/${tag}/display-configuration`);
    const setting = await owner.patch(`/api/display-configurations/${id}`, { sortingDirection: 'DESC' });
    expect(setting.status(), await setting.text()).toBe(200);
    await check(visitor, ['e', 'a']);
    await check(member, ['e', 'd', 'a']);
  });

  test('a collection with 10,000 items is fast @api-item-links', async () => {
    const main = await addCollection('Rank', 'DESC');
    const count = 10_000;
    const ids = await insertMany('koi_item', alice.id, count, (i) => ({
      name: numbered('Item', i),
      collection_id: main,
    }));
    await insertMany('koi_datum', alice.id, count, (i) => ({
      item_id: ids[i], label: 'Rank', type: 'number', value: String(i),
      visibility: 'public', final_visibility: 'public',
    }));
    // PostgreSQL does this by itself some time after so many inserts
    await getPool().query('ANALYZE koi_item, koi_datum');
    const started = Date.now();
    for (const links of [ownerLinks, sharedLinks(visitor)]) {
      for (const i of [0, 5000, count - 1]) {
        const { previous, next } = await links(ids[i]);
        expect([previous?.id, next?.id]).toEqual([ids[i + 1], ids[i - 1]]);
      }
    }
    expect(Date.now() - started).toBeLessThan(3000);
  });
});
