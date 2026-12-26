import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// The pages of the new design, so these run against koillection-rs only.
test.describe('@ui-administration Settings, administration and sign-in', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('"Saved" disappears with the next change @ui-administration', async ({ page }) => {
    const user = await seedUser({ username: 'alice' });
    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();

    await page.goto('/settings');
    const names = page.getByTestId('settings-item-names');
    const saved = page.getByTestId('settings-success');
    await expect(names).not.toBeChecked();
    await expect(saved).toHaveCount(0);
    await names.check();
    await page.getByTestId('settings-submit').click();
    await expect(saved).toBeVisible();
    await names.uncheck();
    await expect(saved).toHaveCount(0);

    await page.reload();
    await expect(names).toBeChecked();
    await page.getByTestId('account-tab-profile').click();
    await expect(page.getByTestId('profile-form')).toBeVisible();
  });

  test('a feature that the administrator has switched off cannot be chosen @ui-administration', async ({
    page,
    request,
  }) => {
    const admin = await seedUser({ username: 'admin', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
    const client = new ApiClient(request);
    await client.authenticate(admin.username, admin.password);
    const res = await client.put('/api/admin/configuration', { enableImport: false });
    expect(res.status(), await res.text()).toBe(200);

    const app = createAdapter(page);
    await app.login(admin.username, admin.password);
    await app.expectLoggedIn();
    await page.goto('/settings');
    const imports = page.getByTestId('settings-import-enabled');
    await expect(imports).toBeDisabled();
    await expect(imports).not.toBeChecked();
    await expect(imports).toHaveAccessibleName(/Switched off by the administrator/);
    await expect(page.getByTestId('settings-scraping-enabled')).toBeEnabled();
  });

  test('the list of users fits at every width @ui-administration', async ({ page }) => {
    const admin = await seedUser({ username: 'admin', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
    await seedUser({
      username: 'bartholomew-the-collector',
      email: 'bartholomew.of.the.long.addresses@mail.example.com',
      enabled: false,
    });
    const app = createAdapter(page);
    await app.login(admin.username, admin.password);
    await app.expectLoggedIn();
    await page.goto('/admin/users');
    const table = page.getByTestId('admin-users-table');
    const row = table.getByRole('row').filter({ hasText: 'bartholomew-the-collector' });
    await expect(row).toContainText('Cannot sign in');
    for (const width of [360, 768, 1000, 1360]) {
      await page.setViewportSize({ width, height: 800 });
      const hidden = await table.evaluate((el) => {
        const box = el.parentElement!;
        return Math.max(box.scrollWidth - box.clientWidth, document.body.scrollWidth - innerWidth);
      });
      expect(hidden, `at ${width} px`).toBeLessThanOrEqual(0);
    }

    await table.getByRole('row').filter({ hasText: 'Administrator' }).getByTestId('user-menu').click();
    await expect(page.getByText('Administrators cannot be deleted')).toBeVisible();
    await expect(page.getByTestId('delete-user-btn').filter({ visible: true })).toHaveCount(0);
  });

  test('two different passwords create no account @ui-administration', async ({ page }) => {
    const requests: string[] = [];
    page.on('request', (r) => {
      if (r.method() === 'POST') requests.push(r.url());
    });
    await page.goto('/first-connection');
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('Create the first account');
    await expect(page).toHaveTitle(/^Create the first account/);
    await page.getByTestId('fc-username').fill('alice');
    await page.getByTestId('fc-email').fill('alice@example.test');
    await page.getByTestId('fc-password').fill('Password123!');
    const again = page.getByTestId('fc-password-confirm');
    await again.fill('Password124!');
    await page.getByTestId('fc-submit').click();
    await expect(page.getByText('The passwords do not match.')).toBeVisible();
    await expect(again).toHaveAttribute('aria-invalid', 'true');
    expect(requests).toEqual([]);

    await again.fill('Password123!');
    await page.getByTestId('fc-submit').click();
    await createAdapter(page).expectLoggedIn();
  });
});
