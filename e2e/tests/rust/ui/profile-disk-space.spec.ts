import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP shows the disk space with other units.
test.describe('@ui-profile-disk-space Disk space on the profile page', () => {
  test('large sizes are shown in GiB @ui-profile-disk-space', async ({ page }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', diskSpaceAllowed: 5 * 1024 ** 3 });
    const app = createAdapter(page);
    await app.login(alice.username, alice.password);
    await app.expectLoggedIn();
    await page.goto('/profile');
    await expect(page.getByTestId('profile-page')).toContainText('Disk space used: 0 B / 5.00 GiB');
  });
});
