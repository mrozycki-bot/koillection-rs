import { Page, test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';
import { createAdapter } from '../../adapters';
import { createTestPng } from '../../fixtures/media';
import { ALLOWED_MOCK_URL, REJECTED_MOCK_URL, serveMockFile } from '../../fixtures/mock-server';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP does not show why an image is missing.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-csv-import CSV import pages', () => {
    let collectionId: string;

    test.beforeEach(async ({ page, request }) => {
      serveMockFile('cover.png', createTestPng(400, 400));
      await resetDatabase();
      const user = await seedUser({ username: 'alice' });
      const client = new ApiClient(request);
      await client.authenticate(user.username, user.password);
      collectionId = (await (await client.post('/api/collections', { title: 'Books' })).json()).id;
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
    });

    async function openMapping(page: Page, csv: string): Promise<void> {
      await page.goto(`/collections/${collectionId}/import`);
      await page.getByTestId('import-csv-input').setInputFiles({
        name: 'items.csv',
        mimeType: 'text/csv',
        buffer: Buffer.from(csv),
      });
      await page.getByTestId('import-upload-submit').click();
      await expect(page.getByTestId('import-mapping-form')).toBeVisible();
    }

    test('warnings of a finished import are shown with their line @ui-csv-import', async ({
      page,
    }) => {
      await createAdapter(page).importCsvIntoCollection(
        collectionId,
        [
          'name,image',
          `Good,${ALLOWED_MOCK_URL}/cover.png`,
          `Bad,${REJECTED_MOCK_URL}/cover.png?token=secret`,
        ].join('\n')
      );

      await expect(page.getByTestId('import-job-status')).toHaveText('done');
      await expect(page.getByTestId('import-job-warning')).toHaveText(
        'Line 3: The image was not saved: this URL cannot be reached'
      );
      await expect(page.getByTestId('import-job-error')).toHaveCount(0);
      await expect(page.getByTestId('imports-table')).not.toContainText('secret');
    });

    test('the error of a failed import is shown @ui-csv-import', async ({ page }) => {
      await createAdapter(page).importCsvIntoCollection(
        collectionId,
        ['name', 'Dune', 'x'.repeat(300)].join('\n')
      );

      await expect(page.getByTestId('import-job-status')).toHaveText('failed');
      await expect(page.getByTestId('import-job-error')).toContainText('Lines 2-3: ');
      await expect(page.getByTestId('import-job-warning')).toHaveCount(0);
    });

    test('list is not offered as a field type @ui-csv-import', async ({ page }) => {
      await openMapping(page, 'name,Authors\nDune,Frank Herbert\n');
      const options = await page
        .getByTestId('mapping-datum-type-select')
        .locator('option')
        .allTextContents();
      expect(options).toContain('text');
      expect(options).not.toContain('list');
    });

    test('only web addresses are previewed @ui-csv-import', async ({ page }) => {
      await openMapping(
        page,
        [
          'name,image',
          `Web,${ALLOWED_MOCK_URL}/cover.png`,
          'No scheme,//mock-images/cover.png',
          'Ftp,ftp://mock-images/cover.png',
          'Script,javascript://mock-images/%0Aalert(1)',
        ].join('\n')
      );
      await page.getByTestId('import-mapping-submit').click();

      const rows = page.getByTestId('import-preview-row');
      await expect(rows).toHaveCount(4);
      await expect(rows.nth(0).locator('img')).toHaveCount(1);
      await expect(rows.nth(1).locator('img')).toHaveAttribute('src', '//mock-images/cover.png');
      await expect(rows.nth(2).locator('img')).toHaveCount(0);
      await expect(rows.nth(3).locator('img')).toHaveCount(0);
    });
  });
}
