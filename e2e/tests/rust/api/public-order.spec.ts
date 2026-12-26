import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserFeatures,
  setUserVisibility,
  closePool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { insertMany } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

type Collection = { id: string; title: string };

test.describe('@api-public-order Order of lists on public pages', () => {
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

  const titles = (collections: Collection[]) => collections.map((c) => c.title);

  /** Sorts the root collections, or the subcollections of a collection. */
  async function sortBy(
    parent: string | null,
    sortingProperty: string | null,
    sortingDirection: string
  ) {
    const settings = { sortingProperty, sortingDirection };
    const res = parent
      ? await owner.patch(`/api/collections/${parent}`, { childrenDisplayConfiguration: settings })
      : await owner.patch(
          `/api/display-configurations/${(await read('/api/me/display-configurations')).collections.id}`,
          settings
        );
    expect(res.status(), await res.text()).toBe(200);
  }

  /** The public list, which is the same in all answers that contain it. */
  async function publicTitles(parent: string | null, viewer: ApiClient): Promise<string[]> {
    if (parent) {
      return titles((await read(`/api/shared/alice/collections/${parent}`, viewer)).children);
    }
    const listed = titles(await read('/api/shared/alice/collections', viewer));
    expect(titles((await read('/api/shared/alice', viewer)).collections)).toEqual(listed);
    return listed;
  }

  for (const nested of [false, true]) {
    const lists = nested ? 'subcollections' : 'root collections';

    test(`${lists} follow the chosen order, and hidden entries do not count @api-public-order`, async () => {
      const main = nested
        ? await create('/api/collections', { title: 'Main', visibility: 'public' })
        : null;
      const add = (title: string, parent = main, visibility = 'public') =>
        create('/api/collections', { title, visibility, ...(parent && { parent }) });
      const addItems = (collection_id: string, count: number, visibility = 'public') =>
        insertMany('koi_item', alice.id, count, (i) => ({
          name: `Item ${i}`,
          collection_id,
          visibility,
          final_visibility: visibility,
        }));

      // Created in this order: visible to everyone 1, 3 and 2 items; to members 4, 3 and 2; to alice 4, 3 and 9
      const ten = await add('Box 10');
      await addItems(ten, 1);
      await addItems(ten, 3, 'internal');
      const two = await add('Box 2');
      await addItems(await add('Inside', two), 3);
      const three = await add('Box 3');
      await addItems(three, 2);
      await addItems(three, 1, 'private');
      const secret = await add('Secret', three, 'private');
      await addItems(secret, 6, 'private');
      await add('Deeper', secret);

      for (const [property, forVisitor, forMember] of [
        [null, ['Box 2', 'Box 3', 'Box 10'], ['Box 2', 'Box 3', 'Box 10']],
        ['createdAt', ['Box 10', 'Box 2', 'Box 3'], ['Box 10', 'Box 2', 'Box 3']],
        ['koi-number-of-items', ['Box 10', 'Box 3', 'Box 2'], ['Box 3', 'Box 2', 'Box 10']],
      ] as const) {
        for (const direction of ['ASC', 'DESC']) {
          await sortBy(main, property, direction);
          const expected = (order: readonly string[]) =>
            direction === 'ASC' ? order : [...order].reverse();
          const name = `${property} ${direction}`;
          expect(await publicTitles(main, visitor), name).toEqual(expected(forVisitor));
          expect(await publicTitles(main, member), name).toEqual(expected(forMember));
        }
      }
      // Two hidden collections do not count. Equal numbers are sorted by title
      await sortBy(main, 'koi-number-of-children', 'DESC');
      expect(await publicTitles(main, visitor)).toEqual(['Box 2', 'Box 3', 'Box 10']);
      const path = main ? `/api/collections/${main}/children` : '/api/collections?parent=null';
      const forOwner = await read(
        `${path}${main ? '?' : '&'}sort=koi-number-of-children&direction=DESC`
      );
      expect(titles(forOwner)).toEqual(['Box 3', 'Box 2', 'Box 10']);
    });
  }

  test('the setting itself stays private @api-public-order', async () => {
    const main = await create('/api/collections', { title: 'Main', visibility: 'public' });
    for (const title of ['A', 'B']) {
      const id = await create('/api/collections', { title, visibility: 'public', parent: main });
      const value = title === 'A' ? '2' : '1';
      await create('/api/data', {
        collection: id,
        type: 'number',
        label: 'Secret rank',
        value,
        visibility: 'private',
      });
    }
    await sortBy(null, 'Secret rank', 'ASC');
    await sortBy(main, 'Secret rank', 'ASC');
    expect(await publicTitles(main, visitor)).toEqual(['A', 'B']);
    for (const path of ['', '/collections', `/collections/${main}`]) {
      const answer = JSON.stringify(await read(`/api/shared/alice${path}`, visitor));
      expect(answer, path).not.toContain('Secret rank');
    }
  });

  for (const { kind, name, entries } of [
    { kind: 'wishlist', name: 'name', entries: 'wish' },
    { kind: 'album', name: 'title', entries: 'photo' },
  ]) {
    test(`root ${kind}s follow the chosen order and heading, and hidden entries do not count @api-public-order`, async () => {
      const lists = `${kind}s`;
      const shared = `/api/shared/alice/${lists}`;
      const add = (label: string, parent: string | null = null, visibility = 'public') =>
        create(`/api/${lists}`, { [name]: label, visibility, ...(parent && { parent }) });
      const fill = (id: string, count: number, visibility = 'public') =>
        insertMany(`koi_${entries}`, alice.id, count, (i) => ({
          [name]: `Entry ${i}`,
          [`${kind}_id`]: id,
          visibility,
          final_visibility: visibility,
        }));

      // Visible to everyone 1, 3 and 2 entries; to members 4, 3 and 2; to alice 4, 3 and 8
      const ten = await add('Box 10');
      await fill(ten, 1);
      await fill(ten, 3, 'internal');
      const two = await add('Box 2');
      await fill(await add('Inside', two), 3);
      const three = await add('Box 3');
      await fill(three, 2);
      const secret = await add('Secret', three, 'private');
      await fill(secret, 6, 'private');
      await add('Deeper', secret);

      const configs = await read('/api/me/display-configurations');
      const set = async (settings: object) => {
        const res = await owner.patch(`/api/display-configurations/${configs[lists].id}`, settings);
        expect(res.status(), await res.text()).toBe(200);
      };
      const order = async (viewer: ApiClient) =>
        (await read(shared, viewer)).map((list: Record<string, string>) => list[name]);

      for (const [sortingProperty, forVisitor, forMember] of [
        [null, ['Box 2', 'Box 3', 'Box 10'], ['Box 2', 'Box 3', 'Box 10']],
        ['createdAt', ['Box 10', 'Box 2', 'Box 3'], ['Box 10', 'Box 2', 'Box 3']],
        ['koi-number-of-items', ['Box 10', 'Box 3', 'Box 2'], ['Box 3', 'Box 2', 'Box 10']],
      ] as const) {
        for (const sortingDirection of ['ASC', 'DESC']) {
          await set({ sortingProperty, sortingDirection });
          const expected = (all: readonly string[]) =>
            sortingDirection === 'ASC' ? all : [...all].reverse();
          const message = `${sortingProperty} ${sortingDirection}`;
          expect(await order(visitor), message).toEqual(expected(forVisitor));
          expect(await order(member), message).toEqual(expected(forMember));
        }
      }
      // Two hidden lists do not count. Equal numbers are sorted by name
      await set({ sortingProperty: 'koi-number-of-children', sortingDirection: 'DESC' });
      expect(await order(visitor)).toEqual(['Box 2', 'Box 3', 'Box 10']);

      const headings = async (viewer: ApiClient) => read('/api/shared/alice/headings', viewer);
      expect(await headings(visitor)).toEqual({ wishlists: null, albums: null });
      await set({ label: 'My boxes', sortingProperty: 'Secret rank' });
      const chosen = { wishlists: null, albums: null, [lists]: 'My boxes' };
      expect(await headings(visitor)).toEqual(chosen);
      expect(await visitor.get(shared).then((res) => res.text())).not.toContain('Secret rank');

      await setUserFeatures('alice', [lists as 'wishlists' | 'albums'], false);
      expect(await headings(visitor)).toEqual({ wishlists: null, albums: null });
      await setUserVisibility('alice', 'internal');
      expect((await visitor.get('/api/shared/alice/headings')).status()).toBe(404);
      expect((await member.get('/api/shared/alice/headings')).status()).toBe(200);
    });
  }
});
