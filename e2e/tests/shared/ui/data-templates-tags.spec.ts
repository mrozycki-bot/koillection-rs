import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';
import { createTestPng } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-data @ui-templates @ui-signatures @ui-tags Metadata, Templates & Tags UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('choice lists, templates, item data & signatures gallery @ui-data @ui-templates @ui-signatures', async ({
    page,
    request,
  }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const api = new ApiClient(request);
    await api.authenticate(user.username, user.password);

    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();

    // ChoiceList & Template via UI
    await app.createChoiceList('Grade', ['Mint', 'Good']);
    await expect(page.locator('body')).toContainText('Grade');

    await app.createTemplate('Comic Template', 'Publisher');
    await expect(page.locator('body')).toContainText('Comic Template');

    // Seed item + text datum + sign datum via API, verify rendering in UI & Signatures gallery
    const col = await (await api.post('/api/collections', { title: 'Comics' })).json();
    const item = await (
      await api.post('/api/items', {
        name: 'Signed Issue #1',
        collection: `/api/collections/${col.id}`,
      })
    ).json();
    await api.post('/api/data', {
      item: `/api/items/${item.id}`,
      label: 'Publisher',
      value: 'Dark Horse',
      type: 'text',
    });
    const signDatum = await (
      await api.post('/api/data', {
        item: `/api/items/${item.id}`,
        label: 'Author Signature',
        type: 'sign',
      })
    ).json();
    await api.uploadMultipart(
      `/api/data/${signDatum.id}/image`,
      'fileImage',
      'sig.png',
      'image/png',
      createTestPng(400, 400)
    );

    await app.openItem(item.id);
    await expect(page.locator('body')).toContainText('Publisher');
    await expect(page.locator('body')).toContainText('Dark Horse');

    await app.openSignaturesPage();
    await app.expectSignatureVisible('Signed Issue #1');
  });

  test('tag categories, batch tagging & symmetric related items in UI @ui-tags', async ({
    page,
    request,
  }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const api = new ApiClient(request);
    await api.authenticate(user.username, user.password);

    const col = await (await api.post('/api/collections', { title: 'Games' })).json();
    const item2 = await (
      await api.post('/api/items', {
        name: 'Sequel',
        collection: `/api/collections/${col.id}`,
      })
    ).json();
    const item1 = await (
      await api.post('/api/items', {
        name: 'Original',
        collection: `/api/collections/${col.id}`,
        relatedItems: [`/api/items/${item2.id}`],
      })
    ).json();

    const app = createAdapter(page);
    await app.login(user.username, user.password);

    // TagCategory UI
    await app.createTagCategory('Platform', '#ff5500');
    await expect(page.locator('body')).toContainText('Platform');

    // Batch tagging UI
    await app.batchTagCollection(col.id, 'Retro');
    await app.openTagsPage();
    await expect(page.locator('body')).toContainText('Retro');

    // Symmetric related items visible on BOTH Item 1 and Item 2 in UI
    await app.openItem(item1.id);
    await expect(page.locator('body')).toContainText('Sequel');
    await app.openItem(item2.id);
    await expect(page.locator('body')).toContainText('Original');
  });
});
