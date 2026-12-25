import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, SeededUser } from '../../../fixtures/shared/db';
import { insertMany, insertRows } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

/** In the order of Legacy PHP's ArraySorter. */
const NAMES = [
  '#1', '9 b', '10 a', 'a 9', 'a 10', 'Emil', 'emile', 'Émile', 'volume 2', 'Volume 02', 'Volume 2',
  'Volume 2b', 'Volume 10', 'Volume 10 part 2', 'Volume 10 part 10', 'Volume 99999999999999999999',
  'Volume 100000000000000000000', 'Zed',
];
/** Neither the order of NAMES nor its reverse, nor alphabetical. */
const MIXED = NAMES.map((_, i) => NAMES[(i * 7 + 3) % NAMES.length]);

type Entry = { id: string; name?: string; title?: string; label?: string };

test.describe('@api-natural-order Names with numbers', () => {
  let alice: SeededUser;
  let owner: ApiClient;
  let visitor: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    owner = new ApiClient(request);
    await owner.authenticate(alice.username, alice.password);
    visitor = new ApiClient(request);
  });

  async function read(path: string, reader = owner) {
    const res = await reader.get(path, 'application/json');
    expect(res.status(), await res.text()).toBe(200);
    return res.json();
  }

  const names = (entries: Entry[]) => entries.map((e) => e.name ?? e.title ?? e.label);

  const add = (table: string, column: string, row: Record<string, unknown> = {}) =>
    insertMany(table, alice.id, MIXED.length, (i) => ({ [column]: MIXED[i], ...row }));

  test('all lists sort them by value @api-natural-order', async () => {
    expect([...MIXED].sort()).toEqual([...NAMES].sort());
    const collections = await add('koi_collection', 'title');
    const [main] = collections;
    await add('koi_collection', 'title', { parent_id: main });
    const items = await add('koi_item', 'name', { collection_id: main });
    const [category] = await add('koi_tag_category', 'label');
    const tags = await add('koi_tag', 'label', { category_id: category });
    await insertRows('koi_item_tag', tags.map((tag_id) => ({ item_id: items[0], tag_id })));
    await insertRows('koi_item_tag', items.slice(1).map((item_id) => ({ item_id, tag_id: tags[0] })));
    const [hub] = await insertMany('koi_item', alice.id, 1, () => ({ name: 'Hub', collection_id: collections[1] }));
    await insertRows('koi_item_related_item', items.map((id) => ({ item_id: hub, related_item_id: id })));
    const [wishlist] = await add('koi_wishlist', 'name');
    await add('koi_wishlist', 'name', { parent_id: wishlist });
    await add('koi_wish', 'name', { wishlist_id: wishlist });
    const [album] = await add('koi_album', 'title');
    await add('koi_album', 'title', { parent_id: album });
    await add('koi_photo', 'title', { album_id: album });

    for (const path of [
      '/api/collections?parent=null', '/api/collections?parent=null&sort=title',
      `/api/collections/${main}/children`, `/api/collections/${main}/items`,
      `/api/items?collection=${main}`, `/api/tags/${tags[0]}/items`, `/api/items/${items[0]}/tags`,
      `/api/items/${hub}/related_items`, '/api/tags', '/api/tag_categories', `/api/tag_categories/${category}/tags`,
      `/api/wishlists/${wishlist}/children`, `/api/wishlists/${wishlist}/wishes`,
      `/api/albums/${album}/children`, `/api/albums/${album}/photos`, '/api/photos',
    ]) {
      const entries = await read(path);
      expect(names(entries), path).toEqual(NAMES);
    }
    for (const path of [`/api/collections/${main}/items`, `/api/collections/${main}/children`]) {
      expect(names(await read(`${path}?direction=DESC`)), path).toEqual([...NAMES].reverse());
    }

    const shared = (path: string) => read(`/api/shared/alice${path}`, visitor);
    const collection = await shared(`/collections/${main}`);
    const publicWishlist = await shared(`/wishlists/${wishlist}`);
    for (const [name, entries] of Object.entries({
      profile: (await shared('')).collections,
      collections: await shared('/collections'),
      children: collection.children,
      items: collection.items,
      tag: (await shared(`/tags/${tags[0]}`)).items,
      tags: await shared('/tags'),
      'tags of an item': (await shared(`/items/${items[0]}`)).tags,
      related: (await shared(`/items/${hub}`)).relatedItems,
      wishlists: await shared('/wishlists'),
      'nested wishlists': publicWishlist.children,
      wishes: publicWishlist.wishes,
      albums: await shared('/albums'),
      'nested albums': (await shared(`/albums/${album}`)).children,
    })) {
      expect(names(entries as Entry[]), name).toEqual(NAMES);
    }
  });

  test('pages neither repeat nor miss an entry @api-natural-order', async () => {
    const [main] = await insertMany('koi_collection', alice.id, 1, () => ({ title: 'Main' }));
    // Equal names, and names that differ only in leading zeros or in case
    const variants = ['Part 7', 'Part 07', 'part 7', 'Part 7', 'Part 007'];
    const count = 95;
    await insertMany('koi_item', alice.id, count, (i) => ({
      name: i < 45 ? variants[i % variants.length] : `Part ${count - i}x`, collection_id: main,
    }));
    for (const direction of ['ASC', 'DESC']) {
      const pages: Entry[] = [];
      for (const page of [1, 2, 3, 4]) {
        pages.push(...(await read(`/api/collections/${main}/items?direction=${direction}&page=${page}`)));
      }
      expect(new Set(pages.map((i) => i.id)).size).toBe(count);
      const numbers = pages.map((i) => parseInt(i.name!.slice(5), 10));
      expect(numbers).toEqual([...numbers].sort((a, b) => (direction === 'ASC' ? a - b : b - a)));
    }
  });

  test('texts of a sort field are sorted in the same way @api-natural-order', async () => {
    const [main] = await insertMany('koi_collection', alice.id, 1, () => ({ title: 'Main' }));
    const items = await insertMany('koi_item', alice.id, NAMES.length, (i) => ({
      name: `Item ${i}`, collection_id: main,
    }));
    await insertMany('koi_datum', alice.id, NAMES.length, (i) => ({
      item_id: items[i], label: 'Shelf', type: 'text', value: MIXED[i], visibility: 'public', final_visibility: 'public',
    }));
    const list = await read(`/api/collections/${main}/items?sort=Shelf`);
    expect(list.map((i: Entry) => MIXED[items.indexOf(i.id)])).toEqual(NAMES);
  });
});
