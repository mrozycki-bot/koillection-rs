import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no display configuration endpoints, so these run against koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@api-partial-updates Missing and null fields in updates', () => {
    test.beforeEach(async () => {
      await resetDatabase();
    });

    async function signIn(client: ApiClient): Promise<void> {
      const alice = await seedUser({ username: 'alice' });
      await client.authenticate(alice.username, alice.password);
    }

    async function create(client: ApiClient, path: string, data: unknown): Promise<string> {
      const res = await client.post(path, data);
      expect(res.status(), await res.text()).toBe(201);
      return `${path}/${(await res.json()).id}`;
    }

    /** Checks each nullable field: a missing one stays, `null` clears it, with PUT and PATCH. */
    async function expectNullOnlyClears(
      client: ApiClient,
      iri: string,
      fields: Record<string, unknown>
    ): Promise<void> {
      const cleared = Object.fromEntries(Object.keys(fields).map((name) => [name, null]));
      for (const method of ['put', 'patch'] as const) {
        const filled = await client[method](iri, fields);
        expect(filled.status(), await filled.text()).toBe(200);
        const before = await filled.json();
        for (const name of Object.keys(fields)) {
          expect(before[name], `${method} ${iri} sets ${name}`).not.toBeNull();
        }

        const untouched = await client[method](iri, {});
        expect(untouched.status()).toBe(200);
        expect(await untouched.json(), `${method} ${iri} without fields`).toMatchObject(
          Object.fromEntries(Object.keys(fields).map((name) => [name, before[name]]))
        );

        const emptied = await client[method](iri, cleared);
        expect(emptied.status()).toBe(200);
        expect(await emptied.json(), `${method} ${iri} with nulls`).toMatchObject(cleared);
      }
    }

    test('a missing field is kept and null clears it on every resource @api-partial-updates', async ({
      request,
    }) => {
      const client = new ApiClient(request);
      await signIn(client);

      const template = await create(client, '/api/templates', { name: 'Book' });
      const collection = await create(client, '/api/collections', { title: 'Books' });
      const subcollection = await create(client, '/api/collections', { title: 'Sci-Fi' });
      await expectNullOnlyClears(client, subcollection, {
        parent: collection,
        itemsDefaultTemplate: template,
      });

      const item = await create(client, '/api/items', { name: 'Dune', collection });
      await expectNullOnlyClears(client, item, { description: 'A novel' });

      const category = await create(client, '/api/tag_categories', { label: 'Genre' });
      await expectNullOnlyClears(client, category, { description: 'Kinds of books' });
      const tag = await create(client, '/api/tags', { label: 'space' });
      await expectNullOnlyClears(client, tag, { description: 'In space', category });

      const wishlist = await create(client, '/api/wishlists', { name: 'Wanted' });
      const subWishlist = await create(client, '/api/wishlists', { name: 'Soon' });
      await expectNullOnlyClears(client, subWishlist, { parent: wishlist });
      const wish = await create(client, '/api/wishes', { name: 'Vinyl', wishlist });
      await expectNullOnlyClears(client, wish, {
        url: 'https://example.com/vinyl',
        price: '45.00',
        currency: 'EUR',
        comment: 'First pressing',
      });

      const album = await create(client, '/api/albums', { title: 'Trips' });
      const subAlbum = await create(client, '/api/albums', { title: 'Rome' });
      await expectNullOnlyClears(client, subAlbum, { parent: album });
      const photo = await create(client, '/api/photos', { title: 'Forum', album });
      await expectNullOnlyClears(client, photo, {
        comment: 'At noon',
        place: 'Rome',
        takenAt: '2024-05-01',
      });

      const loan = await create(client, '/api/loans', { item, lentTo: 'Bob' });
      await expectNullOnlyClears(client, loan, { returnedAt: '2026-02-01' });
    });

    test('a missing field is kept and null clears it on display configurations @api-partial-updates', async ({
      request,
    }) => {
      const client = new ApiClient(request);
      await signIn(client);
      const settings = {
        label: 'Shelf',
        sortingProperty: 'Pages',
        sortingType: 'number',
        columns: ['Author', 'Pages'],
      };

      const roots = await (
        await client.get('/api/me/display-configurations', 'application/json')
      ).json();
      await expectNullOnlyClears(
        client,
        `/api/display-configurations/${roots.collections.id}`,
        settings
      );

      const collection = await create(client, '/api/collections', { title: 'Books' });
      const parts = ['childrenDisplayConfiguration', 'itemsDisplayConfiguration'];
      for (const method of ['put', 'patch'] as const) {
        for (const part of parts) {
          const filled = await client[method](collection, { [part]: settings });
          expect((await filled.json())[part]).toMatchObject(settings);
          const untouched = await client[method](collection, { [part]: {} });
          expect((await untouched.json())[part]).toMatchObject(settings);
          const cleared = { label: null, sortingProperty: null, sortingType: null, columns: null };
          const emptied = await client[method](collection, { [part]: cleared });
          expect((await emptied.json())[part]).toMatchObject(cleared);
        }
      }
    });
  });
}
