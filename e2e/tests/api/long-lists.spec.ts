import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool, SeededUser } from '../../fixtures/db';
import { insertMany, insertRows, numbered } from '../../fixtures/bulk';
import { ApiClient } from '../../fixtures/api-client';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-long-lists Lists with more entries than one page', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
  });

  async function read(path: string, accept?: string) {
    const res = await client.get(path, accept);
    expect(res.status(), await res.text()).toBe(200);
    return res.json();
  }

  test('paging links keep the filters and all other parameters @api-long-lists', async () => {
    await insertMany('koi_tag', alice.id, 65, (i) => ({ label: numbered('Sci fi', i) }));

    // PHP sorts the parameters by name
    const link = (page: number) => `/api/tags?extra=a%26b&label=sci%20fi&page=${page}`;
    const first = await read('/api/tags?label=sci+fi&extra=a%26b');
    expect(first.totalItems).toBe(65);
    expect(first.member).toHaveLength(30);
    expect(first.view).toEqual({
      '@id': link(1),
      '@type': 'PartialCollectionView',
      first: link(1),
      last: link(3),
      next: link(2),
    });

    const second = await read(first.view.next);
    expect(second.view).toEqual({
      '@id': link(2),
      '@type': 'PartialCollectionView',
      first: link(1),
      last: link(3),
      previous: link(1),
      next: link(3),
    });
    const third = await read(second.view.next);
    expect(third.view.next).toBeUndefined();
    const ids = [first, second, third].flatMap((p) => p.member.map((t: { id: string }) => t.id));
    expect(new Set(ids).size).toBe(65);
  });

  test('a list of one page has no paging links @api-long-lists', async () => {
    await insertMany('koi_tag', alice.id, 2, (i) => ({ label: numbered('Tag', i) }));

    expect((await read('/api/tags')).view).toBeUndefined();
    expect((await read('/api/tags?page=1')).view).toBeUndefined();
    expect((await read('/api/tags?label=tag&page=1')).view).toEqual({
      '@id': '/api/tags?label=tag',
      '@type': 'PartialCollectionView',
    });
  });

  test('lists of entries inside others have the same links @api-long-lists', async () => {
    const [collection] = await insertMany('koi_collection', alice.id, 1, () => ({ title: 'Books' }));
    await insertMany('koi_item', alice.id, 31, (i) => ({
      name: numbered('Book', i),
      collection_id: collection,
    }));

    const body = await read(`/api/collections/${collection}/items?name=book`);
    expect(body.totalItems).toBe(31);
    expect(body.view.next).toBe(`/api/collections/${collection}/items?name=book&page=2`);
  });

  // PHP has neither `itemsPerPage` nor sorting in its REST API, and no endpoints for a web app.
  if (process.env.TARGET === 'rust-yew') {
    test('paging links keep page size and sorting @api-long-lists', async () => {
      await insertMany('koi_collection', alice.id, 5, (i) => ({ title: numbered('Shelf', i) }));

      const query = 'direction=DESC&itemsPerPage=2&parent=null&sort=title';
      const titles: string[] = [];
      let next: string | undefined = `/api/collections?${query}`;
      while (next) {
        const page = await read(next);
        titles.push(...page.member.map((c: { title: string }) => c.title));
        next = page.view.next;
        if (next) {
          expect(next).toBe(`/api/collections?${query}&page=${titles.length / 2 + 1}`);
        }
      }
      expect(titles).toEqual([4, 3, 2, 1, 0].map((i) => numbered('Shelf', i)));
    });

    test('entries with equal sort values are never repeated or skipped @api-long-lists', async () => {
      const same = { title: 'Same', name: 'Same' };
      const only = (table: string, column: 'title' | 'name', count: number, extra = {}) =>
        insertMany(table, alice.id, count, () => ({ [column]: same[column], ...extra }));
      const [tag] = await insertMany('koi_tag', alice.id, 1, () => ({ label: 'Tag' }));
      const [collection] = await only('koi_collection', 'title', 1);
      const [wishlist] = await only('koi_wishlist', 'name', 1);
      const [album] = await only('koi_album', 'title', 1);
      const items = await only('koi_item', 'name', 41, { collection_id: collection });
      await insertRows('koi_item_tag', items.map((item_id) => ({ item_id, tag_id: tag })));
      // Two fields with the same label must not make the order depend on chance
      await insertMany('koi_datum', alice.id, 82, (i) => ({
        type: 'text',
        label: 'Author',
        value: `Author ${i % 2}`,
        visibility: 'public',
        final_visibility: 'public',
        item_id: items[Math.floor(i / 2)],
      }));
      await only('koi_collection', 'title', 41, { parent_id: collection });
      await only('koi_wishlist', 'name', 41, { parent_id: wishlist });
      await only('koi_album', 'title', 41, { parent_id: album });
      await only('koi_wish', 'name', 41, { wishlist_id: wishlist });
      await only('koi_photo', 'title', 41, { album_id: album });
      for (const returned_at of [null, '2026-02-01T00:00:00']) {
        await insertRows(
          'koi_loan',
          items.map((item_id, i) => ({
            id: `${returned_at ? 'a' : 'b'}${item_id.slice(1)}`,
            owner_id: alice.id,
            item_id,
            lent_to: `Bob ${i}`,
            lent_at: '2026-01-15T00:00:00',
            returned_at,
          }))
        );
      }

      const sorts = ['', 'koi-number-of-items', 'koi-number-of-children', 'createdAt', 'title'];
      const itemSorts = ['', 'koi-quantity', 'createdAt', 'name', 'Author', 'Missing'];
      const lists: [string, string[]][] = [
        [`/api/collections/${collection}/children`, sorts],
        [`/api/collections/${collection}/items`, itemSorts],
        [`/api/tags/${tag}/items`, itemSorts],
        [`/api/wishlists/${wishlist}/children`, sorts],
        [`/api/albums/${album}/children`, sorts],
        [`/api/wishlists/${wishlist}/wishes`, ['']],
        [`/api/albums/${album}/photos`, ['']],
        ['/api/loans?returned=false', ['']],
        ['/api/loans?returned=true', ['']],
      ];
      for (const [path, orders] of lists) {
        for (const sort of orders) {
          for (const direction of sort ? ['ASC', 'DESC'] : ['ASC']) {
            const ids: string[] = [];
            for (let page = 1; page <= 5; page += 1) {
              const separator = path.includes('?') ? '&' : '?';
              const url = `${path}${separator}itemsPerPage=10&page=${page}&sort=${sort}&direction=${direction}`;
              const list = await read(url, 'application/json');
              ids.push(...list.map((e: { id: string }) => e.id));
              // Changed rows move inside the table, which changes the order of equal values
              await getPool().query(
                `UPDATE koi_item SET seen_counter = seen_counter + 1 WHERE id = $1`,
                [items[page]]
              );
            }
            const name = `${path} sorted by "${sort}" ${direction}`;
            expect(ids.length, name).toBe(41);
            expect(new Set(ids).size, name).toBe(41);
          }
        }
      }
    });

    test('tags with their category and number of items @api-long-lists', async ({ request }) => {
      const [genre] = await insertMany('koi_tag_category', alice.id, 1, () => ({
        label: 'Genre',
        color: 'ff0000',
      }));
      const items = await insertMany('koi_item', alice.id, 3, (i) => ({ name: numbered('B', i) }));
      const labels = ['Unused', 'Alpha', 'Beta', 'Popular'];
      const tags = await insertMany('koi_tag', alice.id, 4, (i) => ({
        label: labels[i],
        description: i === 3 ? 'Many' : null,
        category_id: i === 3 ? genre : null,
      }));
      await insertRows('koi_item_tag', [
        ...items.map((item_id) => ({ item_id, tag_id: tags[3] })),
        { item_id: items[0], tag_id: tags[1] },
        { item_id: items[1], tag_id: tags[2] },
      ]);
      const bob = await seedUser({ username: 'bob' });
      await insertMany('koi_tag', bob.id, 1, () => ({ label: 'Hidden' }));
      await insertMany('koi_item', bob.id, 1, () => ({ name: 'Hidden' }));

      const all = await read('/api/tags/usage', 'application/json');
      expect(all).toMatchObject({ total: 4, totalItems: 3 });
      expect(all.tags.map((t: { label: string }) => t.label)).toEqual([
        'Popular',
        'Alpha',
        'Beta',
        'Unused',
      ]);
      expect(all.tags[0]).toEqual({
        id: tags[3],
        label: 'Popular',
        description: 'Many',
        category: { id: genre, label: 'Genre', color: 'ff0000' },
        itemCount: 3,
      });
      expect(all.tags[3]).toMatchObject({ category: null, itemCount: 0 });

      const second = await read('/api/tags/usage?itemsPerPage=3&page=2', 'application/json');
      expect(second).toMatchObject({ total: 4, tags: [{ label: 'Unused' }] });
      const found = await read('/api/tags/usage?label=ALPH', 'application/json');
      expect(found).toMatchObject({ total: 1, totalItems: 3, tags: [{ label: 'Alpha' }] });

      const anonymous = await request.get('/api/tags/usage');
      expect(anonymous.status()).toBe(401);
    });

    test('quick search has totals and more pages per section @api-long-lists', async () => {
      const names = (i: number) => ({ title: 'Dune', name: 'Dune', label: numbered('Dune', i) });
      const tables = {
        collections: 'koi_collection',
        items: 'koi_item',
        tags: 'koi_tag',
        albums: 'koi_album',
        wishlists: 'koi_wishlist',
      };
      const columns = { koi_collection: 'title', koi_album: 'title', koi_tag: 'label' };
      const sections = Object.entries(tables);
      for (const [, table] of sections) {
        const column = (columns as Record<string, 'title' | 'label'>)[table] ?? 'name';
        await insertMany(table, alice.id, 201, (i) => ({ [column]: names(i)[column] }));
      }
      await getPool().query(`UPDATE koi_user SET visibility = 'public' WHERE id = $1`, [alice.id]);

      for (const path of ['/api/search', '/api/shared/alice/search']) {
        const first = await read(`${path}?term=dune`, 'application/json');
        for (const [section] of sections) {
          expect(first[section], `${path} ${section}`).toHaveLength(200);
          expect(first.totals[section], `${path} ${section}`).toBe(201);
          const more = await read(
            `${path}?term=dune&section=${section}&page=2`,
            'application/json'
          );
          expect(more[section], `${path} ${section}`).toHaveLength(1);
          expect(more.totals[section]).toBe(201);
          const ids = [...first[section], ...more[section]].map((e: { id: string }) => e.id);
          expect(new Set(ids).size, `${path} ${section}`).toBe(201);
          for (const [other] of sections.filter(([s]) => s !== section)) {
            expect(more[other]).toEqual([]);
          }
        }
      }
      expect((await client.get('/api/search?term=dune&section=users')).status()).toBe(400);
    });

    test('the error log shows more than 200 errors @api-long-lists', async ({ request }) => {
      const admin = await seedUser({ username: 'root', roles: ['ROLE_ADMIN'] });
      const now = '2026-01-15T12:00:00';
      await insertRows(
        'koi_error',
        Array.from({ length: 201 }, (_, i) => ({
          id: `00000000-0000-7000-8000-${String(i).padStart(12, '0')}`,
          message: `Error ${i}`,
          level: 400,
          level_name: 'ERROR',
          trace: [],
          count: 1,
          last_occurrence_at: now,
          created_at: now,
        }))
      );
      const adminClient = new ApiClient(request);
      await adminClient.authenticate(admin.username, admin.password);
      const res = await adminClient.get('/api/admin/errors', 'application/json');
      expect(await res.json()).toHaveLength(201);
    });
  }
});
