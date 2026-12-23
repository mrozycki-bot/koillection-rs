import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';
import { createAdapter } from '../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no GitHub Pages export, so these run against koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-git-servers Git servers for the GitHub Pages export', () => {
    let client: ApiClient;

    test.beforeEach(async ({ page, request }) => {
      await resetDatabase();
      const user = await seedUser({ username: 'alice', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
      client = new ApiClient(request);
      await client.authenticate(user.username, user.password);
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
    });

    async function stored(): Promise<Record<string, unknown>> {
      const res = await client.get('/api/admin/configuration', 'application/json');
      return (await res.json()).gitExportServers;
    }

    async function openConfiguration(page: Page): Promise<void> {
      await page.goto('/admin/configuration');
      await expect(page.getByTestId('admin-config-form')).toBeVisible();
    }

    test('an admin chooses the servers and lists @ui-git-servers', async ({ page }) => {
      await openConfiguration(page);
      const publicMode = page.getByTestId('admin-config-git-public');
      const publicList = page.getByTestId('admin-config-git-public-list');
      const localMode = page.getByTestId('admin-config-git-local');
      const localList = page.getByTestId('admin-config-git-local-list');
      const warning = page.getByTestId('admin-config-git-local-warning');
      await expect(publicMode).toHaveValue('all');
      await expect(localMode).toHaveValue('none');
      for (const hidden of [publicList, localList, warning]) {
        await expect(hidden).toHaveCount(0);
      }

      await publicMode.selectOption('listed');
      await publicList.fill('GitHub.com\n\n*.example.com\n');
      await localMode.selectOption('listed');
      await expect(warning).toContainText('unencrypted');
      const help = page.getByTestId('admin-config-git-list-help');
      await expect(help).toContainText('without a port allows every port');
      await expect(help).toContainText('but not example.com itself');
      await expect(help).toContainText('loopback address');
      await localList.pressSequentially('nas.lan:3000\nlocalhost');
      await page.getByTestId('admin-config-submit').click();
      await expect(page.getByTestId('admin-config-success')).toBeVisible();
      const expected = {
        public: 'listed',
        publicList: ['github.com', '*.example.com'],
        local: 'listed',
        localList: ['nas.lan:3000', 'localhost'],
      };
      expect(await stored()).toEqual(expected);
      await expect(publicList).toHaveValue('github.com\n*.example.com');

      await page.reload();
      await expect(publicMode).toHaveValue('listed');
      await expect(publicList).toHaveValue('github.com\n*.example.com');
      await expect(localMode).toHaveValue('listed');
      await expect(localList).toHaveValue('nas.lan:3000\nlocalhost');

      // Other settings are saved without touching the servers
      await page.getByTestId('admin-config-app-name').fill('Shelf');
      await page.getByTestId('admin-config-submit').click();
      await expect(page.getByTestId('admin-config-success')).toBeVisible();
      expect(await stored()).toEqual(expected);
    });

    test('an invalid entry is named and stays in the form @ui-git-servers', async ({ page }) => {
      const before = await stored();
      await openConfiguration(page);
      await page.getByTestId('admin-config-git-local').selectOption('listed');
      const list = page.getByTestId('admin-config-git-local-list');
      await list.fill('nas.lan\nhttp://git.lan');
      await page.getByTestId('admin-config-submit').click();
      await expect(page.getByTestId('admin-config-error')).toContainText(
        "'http://git.lan' is not a server"
      );
      await expect(list).toHaveValue('nas.lan\nhttp://git.lan');
      expect(await stored()).toEqual(before);
    });

    test('warns that a token is sent unencrypted @ui-git-servers', async ({ page }) => {
      await page.goto('/tools/github-pages');
      const url = page.locator('#gh-repo-url');
      const warning = page.getByTestId('gh-unencrypted-token');
      await url.fill('https://nas.lan/a/b.git');
      await expect(warning).toHaveCount(0);
      await url.fill('http://nas.lan/a/b.git');
      await expect(warning).toContainText('sent unencrypted');
      await page.locator('#gh-auth-method').selectOption('ssh');
      await expect(warning).toHaveCount(0);
    });
  });
}
