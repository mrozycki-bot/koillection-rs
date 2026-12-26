import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

const VISIBILITIES = ['public', 'internal', 'private'];

/**
 * The whole answers of the shared API are compared with files that were recorded before the public
 * pages were redesigned (KOI-129). A difference means that visitors get other information than
 * before. Record them again (`--update-snapshots`) only after you have checked every changed line.
 */
test.describe('@api-shared-answers Everything that the shared API tells', () => {
  /** The names of all entries that were made, by id. */
  let names: Map<string, string>;
  let owner: ApiClient;

  async function make(path: string, name: string, data: object = {}): Promise<string> {
    const label = ['/api/collections', '/api/albums', '/api/photos'].includes(path)
      ? 'title'
      : ['/api/tags', '/api/data'].includes(path)
        ? 'label'
        : 'name';
    const res = await owner.post(path, { [label]: name, ...data });
    expect(res.status(), `${path} ${await res.text()}`).toBe(201);
    const { id } = await res.json();
    names.set(id, `<${name}>`);
    return id;
  }

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    names = new Map();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    names.set(alice.id, '<alice>');
    owner = new ApiClient(request);
    await owner.authenticate(alice.username, alice.password);

    const settings = (label: string) => ({
      label,
      displayMode: 'list',
      columns: ['Artist', 'Secret field'],
      sortingProperty: 'Secret field',
    });
    const configs = await (await owner.get('/api/me/display-configurations')).json();
    const patched = await owner.patch(
      `/api/display-configurations/${configs.collections.id}`,
      settings('My shelves')
    );
    expect(patched.status()).toBe(200);

    for (const visibility of VISIBILITIES) {
      const v = { visibility };
      const collection = await make('/api/collections', `${visibility} collection`, {
        ...v,
        scrapedFromUrl: 'https://shop.example/collection?token=SECRET-ADDRESS',
        itemsDisplayConfiguration: settings('Records'),
        childrenDisplayConfiguration: settings('Parts'),
      });
      const wishlist = await make('/api/wishlists', `${visibility} wishlist`, v);
      const album = await make('/api/albums', `${visibility} album`, v);
      for (const inner of VISIBILITIES) {
        const name = `${inner} in ${visibility}`;
        const i = { visibility: inner };
        const parent = { parent: `/api/collections/${collection}` };
        const nested = await make('/api/collections', `${name}: collection`, { ...i, ...parent });
        await make('/api/items', `${name}: nested item`, {
          ...i,
          collection: `/api/collections/${nested}`,
        });
        await make('/api/wishlists', `${name}: wishlist`, {
          ...i,
          parent: `/api/wishlists/${wishlist}`,
        });
        await make('/api/albums', `${name}: album`, { ...i, parent: `/api/albums/${album}` });
        await make('/api/wishes', `${name}: wish`, {
          ...i,
          wishlist: `/api/wishlists/${wishlist}`,
          price: '12.50',
          currency: 'EUR',
          comment: `${name}: comment`,
          url: 'https://shop.example/wish',
          scrapedFromUrl: 'https://shop.example/wish?token=SECRET-ADDRESS',
        });
        await make('/api/photos', `${name}: photo`, {
          ...i,
          album: `/api/albums/${album}`,
          place: `${name}: place`,
          comment: `${name}: comment`,
          takenAt: '2025-06-01T10:00:00+00:00',
        });
        await make('/api/data', `${name}: field of a collection`, {
          ...i,
          collection: `/api/collections/${collection}`,
          type: 'text',
          value: 'value',
        });

        const tag = await make('/api/tags', `${name}: tag`, i);
        const item = await make('/api/items', `${name}: item`, {
          ...i,
          collection: `/api/collections/${collection}`,
          description: `${name}: description`,
          scrapedFromUrl: 'https://shop.example/item?token=SECRET-ADDRESS',
          tags: [`/api/tags/${tag}`],
        });
        const fields: [string, string, string][] = [
          ['Artist', 'text', 'public'],
          ['Secret field', 'number', 'private'],
          ...VISIBILITIES.map((field): [string, string, string] => [`${field} sign`, 'sign', field]),
          ...VISIBILITIES.map((field): [string, string, string] => [`${field} price`, 'price', field]),
        ];
        for (const [position, [label, type, field]] of fields.entries()) {
          await make('/api/data', label, {
            item: `/api/items/${item}`,
            visibility: field,
            type,
            position,
            value: type === 'sign' ? null : String(10 + position),
            ...(type === 'price' && { currency: 'EUR' }),
          });
        }
        const loan = await owner.post('/api/loans', {
          item: `/api/items/${item}`,
          lentTo: 'SECRET-BORROWER',
          lentAt: '2025-06-01T10:00:00+00:00',
        });
        expect(loan.status()).toBe(201);
      }
    }
    const ids = (part: string) =>
      [...names].filter(([, name]) => name.endsWith(`${part}>`)).map(([id]) => `/api/items/${id}`);
    const [first, ...others] = ids(': item');
    const related = await owner.patch(first, { relatedItems: others });
    expect(related.status()).toBe(200);

    for (const table of ['collection', 'item', 'datum', 'tag', 'wishlist', 'wish', 'album', 'photo']) {
      await getPool().query(`UPDATE koi_${table} SET created_at = '2025-03-04 05:06:07'`);
    }
    await getPool().query(`UPDATE koi_log SET logged_at = '2025-03-04 05:06:07'`);
  });

  /** The addresses of all shared pages of alice's entries, by a name that is always the same. */
  function addresses(): [string, string][] {
    const all: [string, string][] = [
      '',
      '/features',
      '/collections',
      '/tags',
      '/wishlists',
      '/albums',
      '/signatures',
      '/statistics',
      '/search?term=public',
      '/search/autocomplete?term=public',
    ].map((path) => [path, path]);
    const entries = (kind: string) => [...names].filter(([, name]) => name.endsWith(`${kind}>`));
    for (const [kind, folder] of [
      ['collection', 'collections'],
      ['item', 'items'],
      ['tag', 'tags'],
      ['wishlist', 'wishlists'],
      ['album', 'albums'],
    ]) {
      for (const [id, name] of entries(kind)) {
        if (name.includes('field of')) continue;
        all.push([`/${folder}/${name}`, `/${folder}/${id}`]);
        if (kind === 'collection') all.push([`/${folder}/${name}/items`, `/${folder}/${id}/items`]);
      }
    }
    const tags = entries(': tag');
    for (const [i, [item, name]] of entries(': item').entries()) {
      all.push([`/tags/${tags[i][1]}/items/${name}`, `/tags/${tags[i][0]}/items/${item}`]);
    }
    return all;
  }

  for (const [reader, file] of [
    ['visitor', 'visitor.txt'],
    ['member', 'member.txt'],
    ['owner', 'member.txt'],
  ]) {
    test(`for the ${reader} is what it was before the redesign @api-shared-answers`, async ({
      request,
    }) => {
      let client = new ApiClient(request);
      if (reader === 'owner') {
        client = owner;
      } else if (reader === 'member') {
        const bob = await seedUser({ username: 'bob' });
        await client.authenticate(bob.username, bob.password);
      }

      const lines: string[] = [];
      for (const [name, path] of addresses()) {
        const res = await client.get(`/api/shared/alice${path}`, 'application/json');
        let text = JSON.stringify(await res.json(), null, 1);
        for (const [id, entry] of names) text = text.replaceAll(id, entry);
        text = text
          .replace(/"updatedAt": "[^"]+"/g, '"updatedAt": "<time>"')
          .replace(/"color": "[0-9A-Fa-f]{6}"/g, '"color": "<color>"');
        // KOI-133: the search still sends such addresses
        if (!path.startsWith('/search?')) expect(text).not.toContain('SECRET-');
        lines.push(`${res.status()} ${name}`, res.status() === 200 ? text : text.replace(/\s+/g, ' '));
      }
      expect(lines.join('\n') + '\n').toMatchSnapshot(file);
    });
  }

  test('a hidden entry and a missing one give the same answer @api-shared-answers', async ({
    request,
  }) => {
    const visitor = new ApiClient(request);
    const answer = async (path: string) => {
      const res = await visitor.get(`/api/shared/alice${path}`, 'application/json');
      return `${res.status()} ${await res.text()}`;
    };
    const missing = await answer('/collections/01a00000-0000-7000-8000-000000000000');
    expect(missing).toMatch(/^404 /);
    let hidden = 0;
    for (const [name, path] of addresses()) {
      // A tag has no parent
      const tag = /^\/tags\/<(\w+)[^/]*$/.exec(name);
      if (tag ? tag[1] !== 'public' : /private|internal/.test(name)) {
        hidden += 1;
        expect(await answer(path), name).toBe(missing);
      }
    }
    expect(hidden).toBeGreaterThan(50);
  });
});
