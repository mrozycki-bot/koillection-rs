import { defineConfig } from '@playwright/test';

// Set by scripts/test-parallel.sh: every worker has a stack of its own, because each test empties
// the database. The names and folders of the stacks are the ones that the script uses.
const stacks = Number(process.env.E2E_STACKS ?? 0);
if (stacks > 0) {
  const stack = Number(process.env.TEST_PARALLEL_INDEX ?? 0) + 1;
  const host = `${process.env.E2E_PROJECT}-${stack}`;
  process.env.BASE_URL = `http://${host}-koillection-rust-1`;
  process.env.DATABASE_URL = `postgresql://postgres:password@${host}-postgresql-1:5432/koillection`;
  process.env.MOCK_OIDC_URL = `http://${host}-mock-oidc-1`;
  process.env.UPLOADS_DIR = `/stacks/${stack}/uploads`;
  process.env.GIT_REPOS_DIR = `/stacks/${stack}/git`;
  process.env.MOCK_SERVER_DIR = `/stacks/${stack}/mock-http`;
}

export default defineConfig({
  testDir: './tests',
  // tests/rust checks what Legacy PHP does not have, or does in another way
  testIgnore: process.env.TARGET === 'rust-yew' ? [] : '**/tests/rust/**',
  fullyParallel: stacks > 0,
  workers: stacks || 1,
  retries: 0,
  timeout: 45_000,
  expect: {
    timeout: 10_000,
  },
  // The task tracker reads the JSON report
  reporter: [['list'], ['html', { open: 'never' }], ['json', { outputFile: 'report.json' }]],
  use: {
    baseURL: process.env.BASE_URL ?? 'http://localhost:8081',
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
  projects: [
    {
      name: 'api',
      testMatch: '**/tests/*/api/*.spec.ts',
    },
    {
      name: 'ui',
      testMatch: '**/tests/*/ui/*.spec.ts',
      use: {
        browserName: 'chromium',
      },
    },
  ],
});
