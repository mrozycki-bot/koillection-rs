import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserFeatures,
  closePool,
  UserFeature,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-features Switched-off features', () => {
  let client: ApiClient;
  let collection: string;
  let item: string;
  let tag: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    collection = await create('/api/collections', { title: 'Books', visibility: 'public' });
    tag = await create('/api/tags', { label: 'space', visibility: 'public' });
    item = await create('/api/items', {
      name: 'Dune',
      collection,
      tags: [tag],
      visibility: 'public',
    });
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${path}/${(await res.json()).id}`;
  }

  const id = (path: string) => path.split('/').pop()!;

  test('shared pages of a switched-off feature are not found @ui-features', async ({ page }) => {
    const app = createAdapter(page);
    const pages: [UserFeature, string][] = [
      ['tags', 'tags'],
      ['tags', `tags/${id(tag)}`],
      ['wishlists', 'wishlists'],
      ['albums', 'albums'],
      ['signs', 'signatures'],
      ['statistics', 'statistics'],
    ];
    for (const [feature, path] of pages) {
      expect(await app.openSharedPage('alice', path), path).toBe(200);
      await setUserFeatures('alice', [feature], false);
      expect(await app.openSharedPage('alice', path), path).toBe(404);
      await setUserFeatures('alice', [feature], true);
    }

    await setUserFeatures('alice', ['tags'], false);
    expect(await app.openSharedItem('alice', id(item))).toBe(200);
    await expect(page.locator('body')).toContainText('Dune');
    await expect(page.locator('body')).not.toContainText('space');
  });
});
