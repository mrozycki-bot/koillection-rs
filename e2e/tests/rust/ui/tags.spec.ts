import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  closePool,
  getPool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { insertMany } from '../../../fixtures/shared/bulk';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has other pages, without dialogs and without a filter for signatures.
test.describe('@ui-tags-pages Pages of tags, categories and signatures', () => {
  let alice: SeededUser;
  let client: ApiClient;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  const members = async (path: string, name: string) =>
    (await (await client.get(path)).json()).member.map((entry: Record<string, unknown>) => entry[name]);

  test('categories are added and changed in a dialog @ui-tags-pages', async ({ page }) => {
    const genre = await create('/api/tag_categories', { label: 'Genre', color: '3366ff' });
    for (const label of ['Folk', 'Ambient']) {
      await create('/api/tags', { label, category: `/api/tag_categories/${genre}` });
    }
    await page.goto('/tag-categories');
    const row = page.getByTestId(`tag-category-row-${genre}`);
    await expect(row.locator('td:not(.ac)')).toHaveText(['Genre', '', '2']);

    const dialog = page.getByTestId('tag-category-dialog');
    await page.getByTestId('add-tag-category-btn').click();
    await dialog.getByTestId('tag-category-submit').click();
    await expect(dialog).toContainText('Fill in this field.');
    await dialog.getByTestId('tag-category-label-input').fill('Condition');
    await dialog.getByTestId('tag-category-color-text').fill('#d9482b');
    await dialog.getByTestId('tag-category-submit').click();
    await expect(dialog).toBeHidden();
    const added = page.getByRole('row', { name: /^Condition/ });
    await expect(added.locator('td:not(.ac)')).toHaveText(['Condition', '', '0']);

    await row.getByTestId('tag-category-menu').click();
    await page.getByTestId(`edit-tag-category-${genre}`).click();
    await expect(dialog.getByTestId('tag-category-label-input')).toHaveValue('Genre');
    await dialog.getByTestId('tag-category-description-input').fill('What it sounds like');
    await dialog.getByTestId('tag-category-submit').click();
    await expect(row.locator('td:not(.ac)')).toHaveText(['Genre', 'What it sounds like', '2']);
    // The table was loaded again, but the keyboard is still where it was
    await expect(row.getByTestId('tag-category-menu')).toBeFocused();

    await row.getByTestId('tag-category-menu').click();
    await page.getByTestId(`delete-tag-category-${genre}`).click();
    await expect(page.getByTestId('confirm-dialog')).toContainText(
      'Its 2 tags stay, without a category.'
    );
    await page.getByTestId('confirm-dialog-confirm').click();
    await expect(row).toHaveCount(0);
    expect(await members('/api/tags', 'category')).toEqual([null, null]);
  });

  test('a tag is deleted from the list, and its items stay @ui-tags-pages', async ({ page }) => {
    const collection = await create('/api/collections', { title: 'Records' });
    const tag = await create('/api/tags', { label: 'Folk' });
    await create('/api/items', {
      name: 'Slow Weather',
      collection: `/api/collections/${collection}`,
      tags: [`/api/tags/${tag}`],
    });
    await page.goto('/tags');
    await page.getByTestId('tag-menu').click();
    await page.getByTestId('delete-tag-btn').click();
    await expect(page.getByTestId('confirm-dialog')).toContainText(
      '1 item loses this tag. The item stays.'
    );
    await page.getByTestId('confirm-dialog-confirm').click();
    await expect(page.getByTestId('tags-empty')).toBeVisible();
    expect(await members(`/api/collections/${collection}/items`, 'name')).toEqual(['Slow Weather']);
  });

  test('a collection is tagged in a dialog, also with its subcollections @ui-tags-pages', async ({
    page,
  }) => {
    const outer = await create('/api/collections', { title: 'Records' });
    const inner = await create('/api/collections', {
      title: 'Singles',
      parent: `/api/collections/${outer}`,
    });
    const [first] = await insertMany('koi_item', alice.id, 1, () => ({
      name: 'Slow Weather',
      collection_id: outer,
    }));
    const [second] = await insertMany('koi_item', alice.id, 1, () => ({
      name: 'Night Ferry',
      collection_id: inner,
    }));
    await create('/api/tags', { label: 'Folk' });
    const dialog = page.getByTestId('batch-tagging-dialog');
    const open = async () => {
      await page.goto(`/collections/${outer}`);
      await page.getByTestId('collection-menu').click();
      await page.getByTestId('batch-tagging-btn').click();
    };

    await open();
    await dialog.getByTestId('batch-tag-submit').click();
    await expect(dialog.getByTestId('batch-tagging-error')).toBeVisible();
    await dialog.getByTestId('batch-tag-input').fill('fol');
    await dialog.getByTestId('batch-tag-suggestions').getByRole('button', { name: 'Folk' }).click();
    // Typed, but not added
    await dialog.getByTestId('batch-tag-input').fill('Live');
    await dialog.getByTestId('batch-tag-submit').click();
    await expect(dialog).toBeHidden();
    await expect(page.getByText('Tags added to 1 item.')).toBeVisible();
    expect(await members(`/api/items/${first}/tags`, 'label')).toEqual(['Folk', 'Live']);
    expect(await members(`/api/items/${second}/tags`, 'label')).toEqual([]);

    await open();
    await dialog.getByTestId('batch-tag-input').fill('Vinyl');
    await dialog.getByTestId('batch-tag-input').press('Enter');
    await dialog.getByTestId('batch-tag-recursive').check();
    await dialog.getByTestId('batch-tag-submit').click();
    await expect(dialog).toBeHidden();
    expect(await members(`/api/items/${second}/tags`, 'label')).toEqual(['Vinyl']);
  });

  test('signatures are found by the name of their item @ui-tags-pages', async ({ page }) => {
    const collection = await create('/api/collections', { title: 'Records' });
    for (const name of ['Slow Weather', 'Night Ferry']) {
      const item = await create('/api/items', {
        name,
        collection: `/api/collections/${collection}`,
      });
      await create('/api/data', {
        item: `/api/items/${item}`,
        type: 'sign',
        label: 'Signed by',
        visibility: 'public',
      });
    }
    await getPool().query("UPDATE koi_datum SET image = 'uploads/' || id || '.png'");
    await page.goto('/signatures');
    const tiles = page.getByTestId('signatures-grid').getByRole('link');
    await expect(tiles).toHaveCount(2);
    await page.getByTestId('name-filter').fill('ferry');
    await expect(tiles).toHaveCount(1);
    await tiles.click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Night Ferry');
  });
});
