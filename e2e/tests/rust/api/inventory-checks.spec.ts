import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, seedInventory, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

const ITEM_IDS = Array.from({ length: 20 }, (_, i) => `item-${i}`);

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no API for this and loses checks here.
test.describe('@api-inventory-checks Checking items of an inventory', () => {
  test('simultaneous checks are all saved @api-inventory-checks', async ({ request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(user.username, user.password);
    const inventoryId = await seedInventory(user.id, 'Shelf', [
      {
        id: 'collection',
        title: 'Books',
        children: [],
        items: ITEM_IDS.map((id) => ({ id, name: id, checked: false })),
        totalItems: ITEM_IDS.length,
        totalCheckedItems: 0,
      },
    ]);
    const url = `/api/inventories/${inventoryId}`;

    for (const checked of [true, false, true]) {
      const responses = await Promise.all([
        ...ITEM_IDS.map((itemId) => client.post(`${url}/check`, { itemId, checked })),
        // A request that is refused must not keep the others waiting
        client.post(`${url}/check`, { itemId: 'unknown', checked }),
      ]);
      expect(responses.map((res) => res.status())).toEqual([...ITEM_IDS.map(() => 200), 404]);

      const [collection] = (await (await client.get(url)).json()).content;
      const saved = collection.items.filter((item: { checked: boolean }) => item.checked);
      expect(saved).toHaveLength(checked ? ITEM_IDS.length : 0);
      expect(collection.totalCheckedItems).toBe(saved.length);
    }
  });
});
