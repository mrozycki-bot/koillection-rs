import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, getPool, closePool } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';
import { createAdapter } from '../../adapters';

const GIT_SERVER_URL = process.env.GIT_SERVER_URL ?? '';
const API = '/api/exports/github-pages';
// GitHub's key, which the Git server of the tests does not have
const OTHER_KEY =
  'git-server ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl';
const OTHER_FINGERPRINT = 'SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no GitHub Pages export, so these run against koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@ui-git-host-key Key of the SSH server for the GitHub Pages export', () => {
    test.beforeEach(async ({ page, request }) => {
      await resetDatabase();
      const user = await seedUser({ username: 'alice', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
      const client = new ApiClient(request);
      await client.authenticate(user.username, user.password);
      const servers = { public: 'all', publicList: [], local: 'listed', localList: ['git-server'] };
      for (const res of [
        await client.put('/api/admin/configuration', { gitExportServers: servers }),
        await client.post(`${API}/ssh-key`, {}),
        await client.put(`${API}/config`, {
          enabled: false,
          repoUrl: `${GIT_SERVER_URL}/site.git`,
          branch: 'gh-pages',
          authMethod: 'ssh',
          imageMode: 'full',
          interactiveJs: true,
        }),
      ]) {
        expect(res.status(), await res.text()).toBe(200);
      }
      const app = createAdapter(page);
      await app.login(user.username, user.password);
      await app.expectLoggedIn();
    });

    test('a user compares and confirms the key @ui-git-host-key', async ({ page }) => {
      await page.goto('/tools/github-pages');
      const waiting = page.getByTestId('gh-needs-host-key');
      const card = page.getByTestId('gh-host-key');
      const confirmed = page.getByTestId('gh-confirmed-host-key');
      await expect(waiting).toContainText('Exports wait until you confirm');
      await expect(confirmed).toHaveCount(0);

      await page.getByTestId('gh-check-host-key-btn').click();
      await expect(page.getByTestId('gh-host-key-server')).toHaveText('git-server');
      await expect(card).toContainText('ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub');
      await expect(page.getByTestId('gh-host-key-previous')).toHaveCount(0);
      const shown = page.getByTestId('gh-host-key-fingerprint');
      await expect(shown).toHaveText(/^SHA256:/);
      const fingerprint = (await shown.textContent())!;

      await page.getByTestId('gh-host-key-cancel-btn').click();
      await expect(card).toHaveCount(0);
      await expect(waiting).toBeVisible();

      await page.getByTestId('gh-test-conn-btn').click();
      await expect(shown).toHaveText(fingerprint);
      await page.getByTestId('gh-host-key-confirm-btn').click();
      // The login is tested right away, and this deploy key is not allowed on the server
      await expect(page.locator('.alert-error')).toContainText('did not accept the login');
      await expect(card).toHaveCount(0);
      await expect(waiting).toHaveCount(0);
      await expect(confirmed).toContainText(fingerprint);

      await page.reload();
      await expect(confirmed).toContainText(fingerprint);
      await expect(waiting).toHaveCount(0);
    });

    test('a changed key is shown next to the old one @ui-git-host-key', async ({ page }) => {
      await getPool().query('UPDATE koi_github_pages_config SET ssh_host_key = $1', [OTHER_KEY]);
      await page.goto('/tools/github-pages');
      await expect(page.getByTestId('gh-confirmed-host-key')).toContainText(OTHER_FINGERPRINT);
      await expect(page.getByTestId('gh-needs-host-key')).toHaveCount(0);

      await page.getByTestId('gh-export-now-btn').click();
      await expect(page.getByTestId('gh-needs-host-key')).toBeVisible({ timeout: 15_000 });
      await expect(page.getByTestId('gh-status-card')).toContainText('Waiting for you to confirm');

      await page.getByTestId('gh-check-host-key-btn').click();
      const card = page.getByTestId('gh-host-key');
      await expect(card).toContainText('Has Changed');
      await expect(page.getByTestId('gh-host-key-previous')).toHaveText(OTHER_FINGERPRINT);
      await expect(page.getByTestId('gh-host-key-fingerprint')).not.toHaveText(OTHER_FINGERPRINT);
      await page.getByTestId('gh-host-key-confirm-btn').click();
      await expect(page.locator('.alert-error')).toContainText('did not accept the login');
      await expect(page.getByTestId('gh-needs-host-key')).toHaveCount(0);
      await expect(page.getByTestId('gh-status-card')).toContainText('confirmed now');
    });
  });
}
