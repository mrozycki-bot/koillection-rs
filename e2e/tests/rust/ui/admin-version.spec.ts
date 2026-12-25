import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP also looks for newer releases of its own.
test.describe('@ui-admin-version Version on the admin page', () => {
  test('shows the current version and no update message @ui-admin-version', async ({
    page,
    request,
  }) => {
    await resetDatabase();
    const admin = await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    const client = new ApiClient(request);
    await client.authenticate(admin.username, admin.password);
    const res = await client.get('/api/admin/dashboard', 'application/json');
    expect(res.status()).toBe(200);
    const dashboard = await res.json();
    expect(dashboard.currentVersion).toMatch(/^\d+\.\d+\.\d+$/);
    expect(dashboard).not.toHaveProperty('latestVersion');
    expect(dashboard).not.toHaveProperty('updateAvailable');

    const app = createAdapter(page);
    await app.login(admin.username, admin.password);
    await app.expectLoggedIn();
    await app.openAdminDashboard();
    const card = page.getByTestId('admin-version-card');
    await expect(card).toContainText(`Version: ${dashboard.currentVersion}`);
    await expect(card).not.toContainText(/update available|up to date/i);
  });
});
