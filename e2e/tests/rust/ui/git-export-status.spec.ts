import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, getPool, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no GitHub Pages export, so these run against koillection-rs only.
test('the export page explains metadata, lists skipped files and warns about large sites @ui-git-export-status', async ({
  page,
  request,
}) => {
  await resetDatabase();
  const user = await seedUser({ username: 'alice' });
  const client = new ApiClient(request);
  await client.authenticate(user.username, user.password);
  expect((await client.post('/api/exports/github-pages/ssh-key', {})).status()).toBe(200);
  const storeStats = (stats: Record<string, unknown>) =>
    getPool().query(
      "UPDATE koi_github_pages_config SET last_export_status = 'success', last_export_stats = $1",
      [JSON.stringify(stats)]
    );
  // Stored by a version that did not skip files
  const stats = {
    collections: 1,
    items: 2,
    wishlists: 0,
    wishes: 0,
    albums: 0,
    photos: 0,
    assets: 3,
    filesWritten: 9,
    skippedNonPublic: 0,
  };
  await storeStats(stats);

  const app = createAdapter(page);
  await app.login(user.username, user.password);
  await app.expectLoggedIn();
  await page.goto('/tools/github-pages');
  await expect(page.getByTestId('gh-metadata-note')).toContainText('GPS position');
  await expect(page.getByTestId('gh-metadata-note')).toContainText('images and videos');
  await expect(page.getByTestId('gh-existing-files-note')).toContainText('overwritten');
  const status = page.getByTestId('gh-status-card');
  await expect(status).toContainText('9 files written');
  await expect(page.getByTestId('gh-skipped-files')).toHaveCount(0);
  const size = page.getByTestId('gh-site-size');
  const sizeWarning = page.getByTestId('gh-site-size-warning');
  await expect(size).toHaveCount(0);

  await storeStats({ ...stats, siteSize: 1_000_000_000 });
  await status.getByRole('button', { name: 'Refresh' }).click();
  await expect(size).toHaveText('953.67 MiB');
  await storeStats({ ...stats, siteSize: 5 * 1024 ** 3 });
  await status.getByRole('button', { name: 'Refresh' }).click();
  await expect(size).toContainText('5.00 GiB');
  await expect(sizeWarning).toContainText('over 1 GB');

  const skipped = { name: 'Beach (a.jpg)', reason: 'The image is damaged' };
  await storeStats({ ...stats, skippedFiles: [skipped] });
  await status.getByRole('button', { name: 'Refresh' }).click();
  await expect(page.getByTestId('gh-skipped-files').getByRole('listitem')).toHaveText([
    'Beach (a.jpg): The image is damaged',
  ]);

  const maxFileSize = page.getByLabel('Maximum File Size (MiB)');
  await expect(maxFileSize).toHaveValue('100');
  await expect(page.getByTestId('gh-max-file-size-note')).toContainText('GitHub refuses');
  const save = page.getByTestId('gh-save-btn');
  const saved = page.getByText('GitHub Pages configuration saved.');
  for (const invalid of ['0', '-1', '1.5', '', '10241']) {
    await maxFileSize.fill(invalid);
    await save.click();
    expect(await maxFileSize.evaluate((el: HTMLInputElement) => el.validity.valid)).toBe(false);
  }
  await expect(saved).toHaveCount(0);
  await maxFileSize.fill('250');
  await save.click();
  await expect(saved).toBeVisible();
  await page.reload();
  await expect(maxFileSize).toHaveValue('250');
});
