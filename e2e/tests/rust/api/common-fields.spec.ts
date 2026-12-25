import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has the same suggestions, but answers with parts of its form.
test.describe('@api-common-fields Fields that all items of a collection have', () => {
  let client: ApiClient;
  let collection: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Books' });
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  async function addItem(name: string, fields: Record<string, unknown>[], parent = collection) {
    const item = await create('/api/items', { name, collection: parent });
    for (const [index, field] of fields.entries()) {
      await create('/api/data', { item, position: index + 1, type: 'text', value: 'x', ...field });
    }
    return item;
  }

  async function commonFields() {
    const res = await client.get(`${collection}/common-fields`, 'application/json');
    expect(res.status(), await res.text()).toBe(200);
    return res.json();
  }

  const field = (label: string, extra = {}) => ({
    label,
    type: 'text',
    choiceList: null,
    visibility: 'public',
    ...extra,
  });

  test('only shared fields are suggested, in the order of the oldest item @api-common-fields', async () => {
    expect(await commonFields()).toEqual([]);

    const choiceList = await create('/api/choice_lists', { name: 'States', choices: ['New', 'Used'] });
    await addItem('Dune', [
      { label: 'Publisher' },
      { label: 'Only in Dune' },
      { label: 'State', type: 'choice-list', choiceList, value: JSON.stringify(['New']) },
      { label: 'Author', visibility: 'private' },
    ]);
    // A single item shares all fields with itself
    expect((await commonFields()).map((f: { label: string }) => f.label)).toEqual([
      'Publisher',
      'Only in Dune',
      'State',
      'Author',
    ]);

    await addItem('Hyperion', [
      { label: 'Author' },
      { label: 'Only in Hyperion' },
      { label: 'State', type: 'choice-list', choiceList, value: JSON.stringify(['Used']) },
      // The type may differ
      { label: 'Publisher', type: 'textarea' },
    ]);
    const expected = [
      field('Publisher'),
      field('State', { type: 'choice-list', choiceList }),
      field('Author', { visibility: 'private' }),
    ];
    expect(await commonFields()).toEqual(expected);

    // Items without such fields and items of other collections do not matter
    await addItem('Without fields', []);
    const other = await create('/api/collections', { title: 'Films' });
    await addItem('Alien', [{ label: 'Director' }], other);
    expect(await commonFields()).toEqual(expected);
    await addItem('Without shared fields', [{ label: 'Pages', type: 'number', value: '9' }]);
    expect(await commonFields()).toEqual([]);
  });

  test('images are not suggested @api-common-fields', async () => {
    for (const name of ['Dune', 'Hyperion']) {
      const item = await addItem(name, [{ label: 'Author' }]);
      await create('/api/data', { item, position: 2, type: 'image', label: 'Cover' });
    }
    expect(await commonFields()).toEqual([field('Author')]);
  });
});
