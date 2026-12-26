import { Page, test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, DEFAULT_PASSWORD } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';
import { createTestPng } from '../../../fixtures/shared/media';
import { ALLOWED_MOCK_URL, REJECTED_MOCK_URL, serveMockFile } from '../../../fixtures/rust/mock-server';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP does not show why an image is missing.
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

    await expect(page.getByTestId('import-job-status')).toHaveText('Finished');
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

    await expect(page.getByTestId('import-job-status')).toHaveText('Stopped');
    await expect(page.getByTestId('import-job-error')).toContainText('Lines 2-3: ');
    await expect(page.getByTestId('import-job-warning')).toHaveCount(0);
  });

  test('list and Markdown columns can be chosen and imported @ui-csv-import', async ({ page }) => {
    await openMapping(
      page,
      'name,Authors,Notes\nDune,"[""Herbert, Frank"", ""Ann""]",**Great** book\n'
    );
    const types = page.getByTestId('mapping-datum-type-select');
    await expect(types.first().locator('option', { hasText: 'choice-list' })).toHaveCount(0);
    await types.nth(0).selectOption('list');
    await types.nth(1).selectOption('markdown');
    await page.getByTestId('import-mapping-submit').click();

    const previewed = page.getByTestId('import-preview-datum');
    await expect(previewed).toHaveCount(2);
    await expect(previewed.nth(0).locator('.entry-list li')).toHaveText(['Herbert, Frank', 'Ann']);
    await expect(previewed.nth(1).locator('strong')).toHaveText('Great');

    await page.getByTestId('import-execute-submit').click();
    await expect(page.getByTestId('import-job-status')).toHaveText('Finished');
    await page.goto(`/collections/${collectionId}`);
    await page.getByText('Dune').click();
    const data = page.getByTestId('datum-list');
    await expect(data.locator('.entry-list li')).toHaveText(['Herbert, Frank', 'Ann']);
    await expect(data.locator('strong')).toHaveText('Great');
  });

  test('a file can be imported on a phone from start to end @ui-csv-import', async ({
    page,
    request,
  }) => {
    await page.setViewportSize({ width: 360, height: 740 });
    const client = new ApiClient(request);
    await client.authenticate('alice', DEFAULT_PASSWORD);
    await client.post('/api/items', { name: 'Dune', collection: collectionId });

    await page.goto('/tools');
    await page.getByRole('button', { name: 'Import items from a CSV file' }).click();
    const dialog = page.getByTestId('csv-import-dialog');
    await dialog.getByLabel('Collection').selectOption({ label: 'Books' });
    await dialog.getByRole('link', { name: 'Continue' }).click();
    await expect(page.getByRole('heading', { name: 'Import into Books' })).toBeVisible();

    // Without a file, the form says so at the field
    await page.getByRole('button', { name: 'Continue' }).click();
    await expect(page.getByLabel('CSV file')).toHaveAccessibleDescription(/Fill in this field/);
    await page.getByLabel('CSV file').setInputFiles({
      name: 'books.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from('title,Year,note\nDune,1965,old\nEmma,1815,new\nIvanhoe,1819,new\n'),
    });
    await page.getByRole('button', { name: 'Continue' }).click();

    // No column has a name that is known, so the user chooses
    await page.getByRole('button', { name: 'Check the rows' }).click();
    await expect(page.getByRole('alert')).toContainText('Choose the column with the name');
    await page.getByLabel('What title becomes').selectOption('Name');
    await page.getByLabel('Type of the field for Year').selectOption('Number');
    await page.getByLabel('What note becomes').selectOption('Do not import');
    await page.getByRole('button', { name: 'Check the rows' }).click();

    // An item that is already there is not ticked
    const rows = page.getByTestId('import-preview-row');
    await expect(rows).toHaveCount(3);
    await expect(rows.nth(0)).toContainText('Already in the collection');
    await expect(rows.nth(0).getByRole('checkbox')).not.toBeChecked();
    await expect(rows.nth(1).getByRole('checkbox')).toBeChecked();
    const width = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(width).toBe(360);
    await rows.nth(2).getByRole('checkbox').uncheck();
    await page.getByRole('button', { name: 'Import 1 row' }).click();

    await expect(page).toHaveURL(/\/imports$/);
    await expect(page.getByTestId('import-job-status')).toHaveText('Finished');
    const items = await client.get(
      `/api/collections/${collectionId}/items`,
      'application/json',
    );
    const names = (await items.json()).map((item: { name: string }) => item.name);
    expect(names.sort()).toEqual(['Dune', 'Emma']);
  });

  test('problems of a file are listed with their row and column @ui-csv-import', async ({
    page,
  }) => {
    await openMapping(page, 'name,quantity\nDune,many\n,2\n');
    await page.getByTestId('import-mapping-submit').click();
    const problems = page.getByTestId('import-validation-errors');
    await expect(problems).toContainText('2 rows need a look');
    await expect(problems.getByRole('listitem')).toHaveText([
      'Row 2, quantity: “many” is not a whole number from 1.',
      'Row 3, name: the cell is empty.',
    ]);
    await expect(page.getByTestId('import-execute-submit')).toHaveCount(0);
    await page.getByRole('link', { name: 'Back' }).click();
    await expect(page.getByTestId('import-mapping-form')).toBeVisible();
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
