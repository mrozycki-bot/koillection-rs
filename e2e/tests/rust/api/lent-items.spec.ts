import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, setUserFeatures, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// `withLoans` exists only for the web app of koillection-rs
test.describe('@api-lent-items Lists of items tell which ones are lent', () => {
  const NAMES = ['Zebra kept', 'Zebra lent', 'Zebra returned', 'Zebra lent again'];
  const LENT = [false, true, false, true];
  const blocks = [{ filters: [{ type: 'name', operator: 'contains', value: 'Zebra' }] }];

  let alice: ApiClient;
  let collection: string;
  let tag: string;
  let search: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice', visibility: 'public' });
    alice = new ApiClient(request);
    await alice.authenticate(user.username, user.password);

    const create = async (path: string, data: unknown): Promise<string> => {
      const res = await alice.post(path, data);
      expect(res.status(), await res.text()).toBe(201);
      return (await res.json()).id;
    };
    const visibility = 'public';
    collection = await create('/api/collections', { title: 'Shelf', visibility });
    tag = await create('/api/tags', { label: 'Animals', visibility });
    search = await create('/api/advanced-searches', { name: 'Zebras', blocks });
    const lend = (item: string, returnedAt: string | null) =>
      create('/api/loans', {
        item: `/api/items/${item}`,
        lentTo: 'Bob',
        lentAt: '2026-01-15T10:00:00+00:00',
        returnedAt,
      });
    const ids: string[] = [];
    for (const name of NAMES) {
      ids.push(
        await create('/api/items', {
          name,
          collection: `/api/collections/${collection}`,
          tags: [`/api/tags/${tag}`],
          visibility,
        })
      );
    }
    const returned = '2026-01-20T10:00:00+00:00';
    await lend(ids[1], null);
    await lend(ids[2], returned);
    await lend(ids[3], returned);
    await lend(ids[3], null);
  });

  /** All lists of items in the web app, each with the request that loads it. */
  const lists = () => {
    const get = (path: string) => (parameter: string) =>
      alice.get(`${path}?term=zebra${parameter && `&${parameter}`}`, 'application/json');
    const post = (path: string) => (parameter: string) =>
      alice.post(`${path}?${parameter}`, { blocks }, 'application/json');
    return {
      collection: get(`/api/collections/${collection}/items`),
      tag: get(`/api/tags/${tag}/items`),
      search: get('/api/search'),
      'advanced search': post('/api/advanced-searches/execute'),
      'saved search': post(`/api/advanced-searches/${search}/execute`),
    };
  };

  type Item = { name: string; lent?: boolean };

  test('only lists that ask for it contain the mark @api-lent-items', async () => {
    for (const [name, load] of Object.entries(lists())) {
      const plain = await load('');
      expect(plain.status(), await plain.text()).toBe(200);
      const marked = await load('withLoans=true');
      expect(marked.status(), await marked.text()).toBe(200);
      const body = await marked.json();
      const items: Item[] = body.items ?? body;
      const lent = Object.fromEntries(items.map((item) => [item.name, item.lent]));
      expect(lent, name).toEqual(Object.fromEntries(NAMES.map((n, i) => [n, LENT[i]])));

      // Apart from the mark, the answer is the same text
      expect(await plain.text(), name).toBe(
        (await marked.text()).replace(/,"lent":(true|false)/g, '')
      );
      expect(await (await load('withLoans=false')).text(), name).toBe(await plain.text());
    }
  });

  test('nothing is told when loans are switched off @api-lent-items', async () => {
    await setUserFeatures('alice', ['loans'], false);
    for (const [name, load] of Object.entries(lists())) {
      const marked = await load('withLoans=true');
      expect(marked.status(), name).toBe(200);
      expect(await marked.text(), name).toContain('Zebra lent');
      expect(await marked.text(), name).toBe(await (await load('')).text());
    }
  });

  test('shared pages never tell about loans @api-lent-items', async ({ request }) => {
    const bob = await seedUser({ username: 'bob' });
    const member = new ApiClient(request);
    await member.authenticate(bob.username, bob.password);
    // The owner too sees their shared pages like a visitor
    for (const visitor of [new ApiClient(request), member, alice]) {
      for (const path of [
        `/collections/${collection}?`,
        `/tags/${tag}?`,
        '/search?term=zebra&',
        '?',
      ]) {
        const url = `/api/shared/alice${path}`;
        const asked = await visitor.get(`${url}withLoans=true`, 'application/json');
        expect(asked.status(), url).toBe(200);
        expect(await asked.text(), url).not.toMatch(/"lent/);
        expect(await asked.text(), url).toBe(
          await (await visitor.get(url, 'application/json')).text()
        );
      }
    }
  });

  test('other users learn nothing @api-lent-items', async ({ request }) => {
    const bob = await seedUser({ username: 'bob' });
    const other = new ApiClient(request);
    await other.authenticate(bob.username, bob.password);
    for (const path of [`/api/collections/${collection}/items`, `/api/tags/${tag}/items`]) {
      const res = await other.get(`${path}?withLoans=true`, 'application/json');
      expect(await res.json(), path).toEqual([]);
    }
  });
});
