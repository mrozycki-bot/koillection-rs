import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, numbered } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

type Entry = { id: string; columnValues?: { label: string; type: string; value: string | null }[] };
type Visibility = 'public' | 'internal' | 'private';

// `withColumns`, the available columns and the shared pages exist only for the web app of
// koillection-rs. Legacy PHP renders these lists on the server.
test.describe('@api-list-columns Values for the columns of lists', () => {
  let alice: SeededUser;
  let client: ApiClient;
  let anonymous: ApiClient;
  let bob: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    const other = await seedUser({ username: 'bob' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    anonymous = new ApiClient(request);
    bob = new ApiClient(request);
    await bob.authenticate(other.username, other.password);
  });

  async function read(path: string, reader = client) {
    const res = await reader.get(path, 'application/json');
    expect(res.status(), await res.text()).toBe(200);
    return res.json();
  }

  async function addCollection(data = {}) {
    const res = await client.post('/api/collections', { title: 'Books', ...data });
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id as string;
  }

  const list = (...columns: string[]) => ({ displayMode: 'list', columns });

  /** Adds a field with SQL, because the API rejects a second one with the same name. */
  const addField = (
    parent: { item_id: string } | { collection_id: string },
    label: string,
    value: string,
    extra: { type?: string; position?: number; visibility?: Visibility } = {}
  ) =>
    insertMany('koi_datum', alice.id, 1, () => ({
      ...parent,
      label,
      value,
      type: 'text',
      visibility: 'public',
      final_visibility: extra.visibility ?? 'public',
      ...extra,
    }));

  const shown = (entry: Entry) =>
    Object.fromEntries((entry.columnValues ?? []).map((v) => [v.label, v.value]));

  test('only lists that ask for them contain the values of the chosen columns @api-list-columns', async () => {
    const root = await addCollection({
      itemsDisplayConfiguration: list('Pages', 'Author', 'Gone', 'Cover'),
      childrenDisplayConfiguration: list('Room'),
    });
    const child = await addCollection({ title: 'Shelf', parent: root });
    const [first, second] = await insertMany('koi_item', alice.id, 2, (i) => ({
      name: `Item ${i}`,
      collection_id: root,
    }));
    await addField({ item_id: first }, 'Author', 'second', { position: 2 });
    await addField({ item_id: first }, 'Author', 'first', { position: 1 });
    await addField({ item_id: first }, 'author', 'other case', { position: 0 });
    await addField({ item_id: first }, 'Secret', 'not chosen');
    await addField({ item_id: first }, 'Pages', '7', { type: 'number', visibility: 'private' });
    await addField({ item_id: first }, 'Cover', '', { type: 'image' });
    await addField({ collection_id: child }, 'Room', 'Attic');
    await addField({ collection_id: root }, 'Room', 'Cellar');

    const items = `/api/collections/${root}/items`;
    const children = `/api/collections/${root}/children`;
    const roots = '/api/collections?parent=null';
    for (const path of [items, children, roots, '/api/collections', '/api/items']) {
      expect(JSON.stringify(await read(path))).not.toContain('columnValues');
    }

    const loaded: Entry[] = await read(`${items}?withColumns=true`);
    expect(loaded.map((i) => [i.id, shown(i)])).toEqual([
      [first, { Pages: '7', Author: 'first' }],
      [second, {}],
    ]);
    expect((await read(`${children}?withColumns=true`)).map(shown)).toEqual([{ Room: 'Attic' }]);

    // The root collections follow the settings of the user, in list mode only
    const config = (await read('/api/me/display-configurations')).collections.id;
    const settings = `/api/display-configurations/${config}`;
    await client.patch(settings, { columns: ['Room'] });
    expect((await read(`${roots}&withColumns=true`))[0].columnValues).toBeUndefined();
    await client.patch(settings, { displayMode: 'list' });
    expect((await read(`${roots}&withColumns=true`)).map(shown)).toEqual([{ Room: 'Cellar' }]);

    // A grid shows them on request
    await client.patch(settings, { displayMode: 'grid' });
    expect((await read(`${roots}&withColumns=true`))[0].columnValues).toBeUndefined();
    expect((await read(`${roots}&withColumns=always`)).map(shown)).toEqual([{ Room: 'Cellar' }]);
    expect(await read(`${items}?withColumns=always`)).toEqual(loaded);
    await client.patch(`/api/collections/${root}`, {
      itemsDisplayConfiguration: { displayMode: 'grid' },
      childrenDisplayConfiguration: { displayMode: 'grid' },
    });
    expect((await read(`${items}?withColumns=true`))[0].columnValues).toBeUndefined();
    expect(await read(`${items}?withColumns=always`)).toEqual(loaded);
    expect((await read(`${children}?withColumns=always`)).map(shown)).toEqual([{ Room: 'Attic' }]);

    // Other users reach neither values nor names
    expect(await read(`${items}?withColumns=always`, bob)).toEqual([]);
    expect(await read(`${items}?withColumns=true`, bob)).toEqual([]);
    expect(await read(`${children}?withColumns=true`, bob)).toEqual([]);
    for (const [path, names] of [
      [`${items}/available-columns`, ['Author', 'Pages', 'Secret', 'author'].sort()],
      [`${children}/available-columns`, ['Room']],
      ['/api/collections/available-columns', ['Room']],
    ] as const) {
      expect((await read(path)).sort(), path).toEqual(names);
      expect(await read(path, bob), path).toEqual([]);
      expect((await anonymous.get(path)).status(), path).toBe(401);
    }
  });

  test('every page of a long list has its values @api-list-columns', async () => {
    const root = await addCollection({ itemsDisplayConfiguration: list('Number') });
    const items = await insertMany('koi_item', alice.id, 250, (i) => ({
      name: numbered('Entry', i),
      collection_id: root,
    }));
    await insertMany('koi_datum', alice.id, 250, (i) => ({
      type: 'number',
      label: 'Number',
      value: String(i),
      visibility: 'public',
      final_visibility: 'public',
      item_id: items[i],
    }));
    const values: string[] = [];
    for (const page of [1, 2]) {
      const entries = await read(
        `/api/collections/${root}/items?withColumns=true&itemsPerPage=200&page=${page}`
      );
      values.push(...entries.map((e: Entry) => shown(e).Number));
    }
    expect(values).toEqual(items.map((_, i) => String(i)));
  });

  test('every form of stored columns is read and kept @api-list-columns', async () => {
    const root = await addCollection({ itemsDisplayConfiguration: list() });
    const path = `/api/collections/${root}`;
    const config = `(SELECT items_display_configuration_id FROM koi_collection WHERE id = '${root}')`;
    for (const [stored, columns] of [
      ['["Pages","Author"]', ['Pages', 'Author']],
      // Older versions of PHP stored the form data as it was sent
      ['{"10": "Pages", "2": "Author"}', ['Pages', 'Author']],
      ['["Pages", null, "", 7, ["x"], {"a": "b"}]', ['Pages']],
      ['"Pages"', null],
      ['null', null],
      ['["\\u0000", "\\ud800"]', null],
      ['["\\u0000"]', ['\u0000']],
      [null, null],
    ] as const) {
      await getPool().query(
        `UPDATE koi_display_configuration SET columns = $1 WHERE id = ${config}`,
        [stored]
      );
      const res = await client.patch(path, {
        itemsDisplayConfiguration: { label: 'Novels', showActions: false },
      });
      expect(res.status(), await res.text()).toBe(200);
      expect((await read(path)).itemsDisplayConfiguration, String(stored)).toMatchObject({
        columns,
        label: 'Novels',
        showActions: false,
      });
      await read(`${path}/items?withColumns=true`);
      const { rows } = await getPool().query(
        `SELECT columns::text FROM koi_display_configuration WHERE id = ${config}`
      );
      expect(rows[0].columns).toBe(stored);
    }
  });

  test('visitors get neither private values nor their names @api-list-columns', async () => {
    const columns = list('Author', 'Hidden public name', 'Members name', 'Mixed');
    const root = await addCollection({
      itemsDisplayConfiguration: { ...columns, sortingProperty: 'Hidden sorting name' },
      childrenDisplayConfiguration: columns,
    });
    const roots = (await read('/api/me/display-configurations')).collections.id;
    await client.patch(`/api/display-configurations/${roots}`, columns);

    const entry = (name: string, final_visibility: Visibility) => ({
      visibility: final_visibility,
      final_visibility,
      name,
    });
    const [open, hidden] = await insertMany('koi_item', alice.id, 2, (i) => ({
      ...entry(i ? 'Hidden item' : 'Open item', i ? 'private' : 'public'),
      collection_id: root,
    }));
    const [child] = await insertMany('koi_collection', alice.id, 1, () => ({
      title: 'Shelf',
      parent_id: root,
    }));
    for (const parent of [{ item_id: open }, { collection_id: child }, { collection_id: root }]) {
      await addField(parent, 'Author', 'Hidden first author', { position: 0, visibility: 'private' });
      await addField(parent, 'Author', 'Open author', { position: 1 });
      await addField(parent, 'Hidden public name', 'Hidden value', { visibility: 'private' });
      await addField(parent, 'Members name', 'Members value', { visibility: 'internal' });
    }
    // A public field of a private item
    await addField({ item_id: hidden }, 'Mixed', 'Hidden mixed value');

    for (const [visitor, member] of [
      [anonymous, false],
      [bob, true],
    ] as const) {
      const expected = {
        Author: 'Open author',
        ...(member && { 'Members name': 'Members value' }),
      };
      const detail = await read(`/api/shared/alice/collections/${root}`, visitor);
      const profile = await read('/api/shared/alice', visitor);
      expect(detail.items.map(shown)).toEqual([expected]);
      expect(detail.children.map(shown)).toEqual([expected]);
      expect(profile.collections.map(shown)).toEqual([expected]);
      for (const config of [
        detail.collection.itemsDisplayConfiguration,
        detail.collection.childrenDisplayConfiguration,
        profile.collectionsDisplayConfiguration,
      ]) {
        expect(config).toMatchObject({ displayMode: 'list', columns: Object.keys(expected) });
      }

      const all = JSON.stringify([
        detail,
        profile,
        await read('/api/shared/alice/collections', visitor),
        await read(`/api/shared/alice/collections/${root}/items`, visitor),
      ]);
      for (const secret of ['Hidden', 'Mixed', ...(member ? [] : ['Members'])]) {
        expect(all).not.toContain(secret);
      }
    }
  });
});
