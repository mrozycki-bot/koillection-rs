import { execFileSync } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

const GIT_REPOS_DIR = process.env.GIT_REPOS_DIR ?? '';
const REPO = path.join(GIT_REPOS_DIR, 'first.git');

test.use({ viewport: { width: 360, height: 760 } });

test.afterAll(async () => {
  await closePool();
});

function git(...args: string[]): string {
  return execFileSync('git', ['-c', 'safe.directory=*', ...args], { encoding: 'utf8' });
}

// Legacy PHP has no GitHub Pages export, so this runs against koillection-rs only.
test('a first export on a phone asks before it sends anything @ui-git-export-first', async ({
  page,
  request,
}) => {
  expect(GIT_REPOS_DIR, 'GIT_REPOS_DIR must point at the Git server repositories').not.toBe('');
  fs.rmSync(REPO, { recursive: true, force: true });
  git('init', '--bare', '--shared=0777', REPO);
  const commits = () => git('-C', REPO, 'for-each-ref').trim();

  await resetDatabase();
  const user = await seedUser({ username: 'alice', roles: ['ROLE_USER', 'ROLE_ADMIN'] });
  const client = new ApiClient(request);
  await client.authenticate(user.username, user.password);
  const gitExportServers = {
    public: 'all',
    publicList: [],
    local: 'listed',
    localList: ['git-server'],
  };
  for (const res of [
    await client.put('/api/admin/configuration', { gitExportServers }),
    await client.post('/api/collections', { title: 'Shelf', visibility: 'public' }),
    await client.post('/api/collections', { title: 'Presents', visibility: 'private' }),
  ]) {
    expect(res.ok(), await res.text()).toBe(true);
  }

  const app = createAdapter(page);
  await app.login(user.username, user.password);
  await app.expectLoggedIn();
  await page.goto('/tools/github-pages');
  const exportNow = page.getByTestId('gh-export-now-btn');
  await expect(exportNow).toBeDisabled();

  await page.getByLabel('Address').fill(`${process.env.GIT_SERVER_URL}/first.git`);
  await page.getByLabel('SSH key').check();
  await page.getByLabel('Shelf').check();
  await page.getByLabel('Presents').check();
  await page.getByTestId('gh-respect-public-only').uncheck();
  await expect(page.getByTestId('gh-visibility-warning')).toContainText('Presents');
  await page.getByLabel('Your own domain').fill('things.example.com');
  await page.getByTestId('gh-save-btn').click();
  await expect(page.getByTestId('gh-saved')).toBeVisible();

  await page.getByTestId('gh-generate-ssh-btn').click();
  const publicKey = page.getByTestId('gh-ssh-public-key');
  await expect(publicKey).toHaveValue(/^ssh-ed25519 /);
  const allowed = path.join(GIT_REPOS_DIR, 'authorized_keys');
  fs.writeFileSync(allowed, `${await publicKey.inputValue()}\n`);
  fs.chmodSync(allowed, 0o644);

  await page.getByTestId('gh-check-host-key-btn').click();
  await page.getByTestId('gh-host-key-confirm-btn').click();
  await expect(page.locator('.msg.ok')).toContainText('Successfully connected');

  const question = page.getByTestId('gh-confirm-non-public');
  await exportNow.click();
  await expect(question).toContainText('Presents: private collection');
  await expect(question).not.toContainText('Shelf');
  await question.getByRole('button', { name: 'Cancel' }).click();
  await expect(question).toHaveCount(0);
  await expect(page.getByTestId('gh-open-site')).toHaveCount(0);
  expect(commits()).toBe('');

  await exportNow.click();
  await page.getByTestId('gh-confirm-export-anyway-btn').click();
  const site = page.getByTestId('gh-open-site');
  await expect(site).toHaveAttribute('href', 'https://things.example.com/', { timeout: 15_000 });
  await expect(page.getByTestId('gh-status-card')).toContainText('Exported');
  expect(commits()).toContain('refs/heads/gh-pages');

  // The answer counts for these entries, so the next export does not ask again
  await exportNow.click();
  await expect(exportNow).toBeEnabled({ timeout: 15_000 });
  await expect(question).toHaveCount(0);
});
