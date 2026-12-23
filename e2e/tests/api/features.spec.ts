import { test, expect, APIResponse } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setConfiguration,
  setUserFeatures,
  setUserVisibility,
  closePool,
  UserFeature,
} from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';

const ALL_FEATURES: UserFeature[] = [
  'wishlists',
  'tags',
  'signs',
  'albums',
  'loans',
  'templates',
  'history',
  'statistics',
  'scraping',
  'import',
];

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-features Switched-off features', () => {
  let alice: ApiClient;
  /** Paths of the entries created for alice, such as `/api/tags/…`. */
  let made: Record<'collection' | 'item' | 'tag' | 'wishlist' | 'wish' | 'album' | 'loan', string>;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice', visibility: 'public' });
    alice = new ApiClient(request);
    await alice.authenticate(user.username, user.password);

    const create = async (path: string, data: unknown): Promise<string> => {
      const res = await alice.post(path, data);
      expect(res.status(), await res.text()).toBe(201);
      return `${path}/${(await res.json()).id}`;
    };
    const visibility = 'public';
    const collection = await create('/api/collections', { title: 'Zebra Shelf', visibility });
    const tag = await create('/api/tags', { label: 'Zebra Tag', visibility });
    const item = await create('/api/items', {
      name: 'Zebra Book',
      collection,
      tags: [tag],
      visibility,
    });
    await create('/api/data', { item, type: 'sign', label: 'Zebra Author', visibility });
    const wishlist = await create('/api/wishlists', { name: 'Zebra Wishlist', visibility });
    made = {
      collection,
      item,
      tag,
      wishlist,
      wish: await create('/api/wishes', { name: 'Zebra Wish', wishlist, visibility }),
      album: await create('/api/albums', { title: 'Zebra Album', visibility }),
      loan: await create('/api/loans', { item, lentTo: 'Bob', lentAt: '2026-01-15T10:00:00+00:00' }),
    };
  });

  test('the REST endpoints stay open @api-features', async () => {
    await setUserFeatures('alice', ALL_FEATURES, false);

    for (const path of [
      '/api/tags',
      made.tag,
      `${made.tag}/items`,
      `${made.item}/tags`,
      '/api/tag_categories',
      '/api/wishlists',
      made.wishlist,
      `${made.wishlist}/wishes`,
      '/api/wishes',
      made.wish,
      '/api/albums',
      made.album,
      `${made.album}/photos`,
      '/api/photos',
      '/api/data',
      '/api/loans',
      made.loan,
      '/api/templates',
      '/api/choice_lists',
      '/api/logs',
    ]) {
      expect((await alice.get(path)).status(), path).toBe(200);
    }
    expect((await alice.patch(made.tag, { label: 'Renamed' })).status()).toBe(200);
    expect((await alice.post('/api/wishlists', { name: 'New' })).status()).toBe(201);
    expect((await alice.delete(made.album)).status()).toBe(204);
  });

  // Legacy PHP has no endpoints for shared pages, search and the helpers of its own pages, so
  // these run against koillection-rs only.
  if (process.env.TARGET === 'rust-yew') {
    const id = (path: string) => path.split('/').pop();

    /** Everything in an answer that a visitor can see. */
    async function answer(res: APIResponse) {
      const { date: _, ...headers } = res.headers();
      return { status: res.status(), headers, body: await res.text() };
    }

    async function sharedPaths(): Promise<[UserFeature, string][]> {
      return [
        ['tags', '/tags'],
        ['tags', `/tags/${id(made.tag)}`],
        ['tags', `/tags/${id(made.tag)}/items/${id(made.item)}`],
        ['wishlists', '/wishlists'],
        ['wishlists', `/wishlists/${id(made.wishlist)}`],
        ['albums', '/albums'],
        ['albums', `/albums/${id(made.album)}`],
        ['signs', '/signatures'],
        ['statistics', '/statistics'],
      ];
    }

    test('shared pages follow the settings of their owner @api-features', async ({ request }) => {
      const bob = await seedUser({ username: 'bob', visibility: 'public' });
      const signedIn = new ApiClient(request);
      await signedIn.authenticate(bob.username, bob.password);
      const visitors = { anonymous: new ApiClient(request), signedIn, alice };
      // The settings of the visitor must not matter
      await setUserFeatures('bob', ALL_FEATURES, false);

      for (const [name, visitor] of Object.entries(visitors)) {
        const unknownUser = await answer(await visitor.get('/api/shared/nobody/tags'));
        const unknownTag = await answer(await visitor.get('/api/shared/alice/tags/unknown'));
        expect(unknownUser.status).toBe(404);
        expect(unknownTag).toEqual(unknownUser);

        for (const [feature, path] of await sharedPaths()) {
          const url = `/api/shared/alice${path}`;
          const others = ALL_FEATURES.filter((other) => other !== feature);
          await setUserFeatures('alice', others, false);
          expect((await visitor.get(url)).status(), `${name}: only ${feature}, ${url}`).toBe(200);

          await setUserFeatures('alice', others, true);
          await setUserFeatures('alice', [feature], false);
          expect(await answer(await visitor.get(url)), `${name}: ${url}`).toEqual(unknownUser);
          await setUserFeatures('alice', [feature], true);
        }
      }
    });

    test('collections and items stay shared without their tags @api-features', async ({
      request,
    }) => {
      const visitor = new ApiClient(request);
      const sharedItem = `/api/shared/alice/items/${id(made.item)}`;
      expect((await (await visitor.get(sharedItem)).json()).tags).toHaveLength(1);
      expect(await (await visitor.get('/api/shared/alice')).json()).toMatchObject({
        tagsCount: 1,
        wishlistsCount: 1,
        albumsCount: 1,
        signaturesCount: 1,
      });

      await setUserFeatures('alice', ALL_FEATURES, false);
      for (const path of ['', '/collections', `/collections/${id(made.collection)}`]) {
        expect((await visitor.get(`/api/shared/alice${path}`)).status(), path).toBe(200);
      }
      const item = await visitor.get(sharedItem);
      expect(item.status()).toBe(200);
      expect((await item.json()).tags).toEqual([]);
      expect(await item.text()).not.toContain('Zebra Tag');
      expect(await (await visitor.get('/api/shared/alice')).json()).toMatchObject({
        itemsCount: 1,
        tagsCount: 0,
        wishlistsCount: 0,
        albumsCount: 0,
        signaturesCount: 0,
      });
    });

    test('search and autocomplete leave out switched-off types @api-features', async ({
      request,
    }) => {
      const visitor = new ApiClient(request);
      const optional = [
        ['tags', 'tag'],
        ['wishlists', 'wishlist'],
        ['albums', 'album'],
      ] as const;

      async function expectFound(expected: readonly string[]) {
        for (const [client, base] of [
          [alice, '/api/search'],
          [visitor, '/api/shared/alice/search'],
        ] as const) {
          const results = await (await client.get(`${base}?term=zebra`)).json();
          expect(results.collections).toHaveLength(1);
          expect(results.items).toHaveLength(1);
          const { results: suggested, totalResultsCounter } = await (
            await client.get(`${base}/autocomplete?term=zebra`)
          ).json();
          for (const [feature, kind] of optional) {
            const found = expected.includes(feature);
            expect(results[feature], `${base}: ${feature}`).toHaveLength(found ? 1 : 0);
            expect(results.totals[feature], `${base}: total of ${feature}`).toBe(found ? 1 : 0);
            const section = await (
              await client.get(`${base}?term=zebra&section=${feature}`)
            ).json();
            expect(section[feature], `${base}: only ${feature}`).toHaveLength(found ? 1 : 0);
            expect(section.totals[feature], `${base}: only ${feature}`).toBe(found ? 1 : 0);
            const kinds = suggested.map((entry: { type: string }) => entry.type);
            expect(kinds.includes(kind), `${base}/autocomplete: ${kind}`).toBe(found);
          }
          expect(totalResultsCounter).toBe(2 + expected.length);
        }
      }

      await expectFound(['tags', 'wishlists', 'albums']);
      for (const [feature] of optional) {
        await setUserFeatures('alice', [feature], false);
        await expectFound(optional.map(([other]) => other).filter((other) => other !== feature));
        await setUserFeatures('alice', [feature], true);
      }
      await setUserFeatures('alice', ALL_FEATURES, false);
      await expectFound([]);
    });

    test('the helpers of the owner pages answer 404 @api-features', async () => {
      const tagBatch = { tags: ['Zebra Tag'] };
      const helpers: [UserFeature, string, () => Promise<APIResponse>][] = [
        ['tags', 'usage', () => alice.get('/api/tags/usage')],
        ['tags', 'unused', () => alice.get('/api/tags/unused')],
        ['tags', 'autocomplete', () => alice.get('/api/tags/autocomplete?q=zebra')],
        ['tags', 'display settings', () => alice.get(`${made.tag}/display-configuration`)],
        [
          'tags',
          'batch tagging',
          () => alice.post(`${made.collection}/batch-tagging`, tagBatch, 'application/json'),
        ],
        ['tags', 'delete unused', () => alice.delete('/api/tags/unused')],
        ['wishlists', 'impact', () => alice.get(`${made.wishlist}/delete-impact`)],
        ['wishlists', 'breadcrumbs', () => alice.get(`${made.wishlist}/breadcrumbs`)],
        [
          'wishlists',
          'sorting',
          () => alice.post(`${made.wishlist}/sort-wishes`, { wishIds: [id(made.wish)] }),
        ],
        ['albums', 'impact', () => alice.get(`${made.album}/delete-impact`)],
        ['albums', 'breadcrumbs', () => alice.get(`${made.album}/breadcrumbs`)],
        ['signs', 'gallery', () => alice.get('/api/signatures')],
        ['statistics', 'page', () => alice.get('/api/statistics')],
        [
          'wishlists',
          'transfer',
          () => alice.post(`${made.wish}/transfer`, { collection: made.collection }),
        ],
        ['loans', 'return', () => alice.post(`${made.loan}/return`, {})],
      ];

      for (const [feature, name, send] of helpers) {
        await setUserFeatures('alice', [feature], false);
        const off = await send();
        expect(off.status(), `${feature} off: ${name}`).toBe(404);
        expect((await off.json()).detail).toBe('Not Found');

        await setUserFeatures('alice', ALL_FEATURES.filter((other) => other !== feature), false);
        await setUserFeatures('alice', [feature], true);
        const on = await send();
        expect(on.ok(), `${feature} on: ${name}: ${await on.text()}`).toBe(true);
        await setUserFeatures('alice', ALL_FEATURES, true);
      }
    });

    test('statistics and the printable list leave out switched-off types @api-features', async ({
      request,
    }) => {
      const visitor = new ApiClient(request);
      const statistics = [
        () => alice.get('/api/statistics'),
        () => visitor.get('/api/shared/alice/statistics'),
      ];
      const counters = { collections: 1, items: 1 };
      for (const load of statistics) {
        expect((await (await load()).json()).counters).toEqual({
          ...counters,
          tags: 1,
          signs: 1,
          wishlists: 1,
          wishes: 1,
          albums: 1,
          photos: 0,
        });
      }
      expect(await (await alice.get('/api/exports/printable-list')).text()).toContain('Zebra Tag');

      await setUserFeatures('alice', ['tags', 'signs', 'wishlists', 'albums'], false);
      for (const load of statistics) {
        expect((await (await load()).json()).counters).toEqual({
          ...counters,
          tags: null,
          signs: null,
          wishlists: null,
          wishes: null,
          albums: null,
          photos: null,
        });
      }
      for (const path of ['/api/exports/printable-list', '/tools/export/printable-list']) {
        const list = await (await alice.get(path)).text();
        expect(list).toContain('Zebra Book');
        expect(list).not.toContain('Zebra Tag');
      }
    });

    test('the features of a shared user are visible only with their pages @api-features', async ({
      request,
    }) => {
      const bob = await seedUser({ username: 'bob' });
      const anonymous = new ApiClient(request);
      const signedIn = new ApiClient(request);
      await signedIn.authenticate(bob.username, bob.password);
      await setUserFeatures('bob', ALL_FEATURES, false);
      await setUserFeatures('alice', ['tags', 'statistics', 'loans'], false);

      const url = '/api/shared/alice/features';
      const expected = {
        wishlists: true,
        tags: false,
        signs: true,
        albums: true,
        statistics: false,
      };
      const unknown = await answer(await anonymous.get('/api/shared/nobody/features'));
      expect(unknown.status).toBe(404);
      for (const [visibility, visitor, visible] of [
        ['public', anonymous, true],
        ['public', signedIn, true],
        ['internal', anonymous, false],
        ['internal', signedIn, true],
        ['private', anonymous, false],
        ['private', signedIn, false],
      ] as const) {
        await setUserVisibility('alice', visibility);
        const res = await visitor.get(url);
        if (visible) {
          expect(await res.json(), visibility).toEqual(expected);
        } else {
          expect(await answer(res), visibility).toEqual(unknown);
        }
      }
    });

    test('the signed-in user comes with their features @api-features', async ({ request }) => {
      await setUserFeatures('alice', ['tags'], false);
      const features = async () =>
        (await (await alice.get('/api/auth/status', 'application/json')).json()).user.features;
      const all = Object.fromEntries(ALL_FEATURES.map((feature) => [feature, true]));
      expect(await features()).toEqual({ ...all, tags: false });

      const login = await request.post('/api/auth/login', {
        data: { login: 'alice', password: 'Password123!' },
      });
      expect((await login.json()).user.features).toEqual({ ...all, tags: false });

      // An administrator can switch these off for everyone
      await setConfiguration('enable-scraping', '0');
      await setConfiguration('enable-import', '0');
      expect(await features()).toEqual({ ...all, tags: false, scraping: false, import: false });
    });

    test('imports and scrapers keep answering 403 @api-features', async () => {
      await setUserFeatures('alice', ['scraping', 'import'], false);
      expect((await alice.get('/api/scrapers')).status()).toBe(403);
      const upload = await alice.uploadMultipart(
        `${made.collection}/imports/upload`,
        'csv',
        'books.csv',
        'text/csv',
        Buffer.from('Name\nDune\n')
      );
      expect(upload.status()).toBe(403);
    });
  }
});
