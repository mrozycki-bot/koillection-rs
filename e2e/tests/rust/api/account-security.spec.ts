import { test, expect, APIRequestContext, APIResponse } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserEnabled,
  setUserVisibility,
  getPool,
  closePool,
  DEFAULT_PASSWORD,
} from '../../../fixtures/shared/db';
import { getUserPasswordHash } from '../../../fixtures/rust/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

const NEW_PASSWORD = 'NewPassword456!';
const JSON_HEADERS = { 'Content-Type': 'application/json', Accept: 'application/json' };

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP keeps disabled users and old logins working, so these run against koillection-rs only.
test.describe('@api-account-security Disabled users & ended logins', () => {
  let contexts: APIRequestContext[] = [];

  test.beforeEach(async () => {
    await resetDatabase();
  });

  test.afterEach(async () => {
    await Promise.all(contexts.map((context) => context.dispose()));
    contexts = [];
  });

  /** A client with its own cookie jar, optionally sending a fixed bearer token. */
  async function newContext(
    playwright: typeof import('playwright-core'),
    token?: string
  ): Promise<APIRequestContext> {
    const context = await playwright.request.newContext({
      baseURL: process.env.BASE_URL,
      extraHTTPHeaders: token ? { Authorization: `Bearer ${token}` } : {},
    });
    contexts.push(context);
    return context;
  }

  function login(
    context: APIRequestContext,
    login: string,
    password = DEFAULT_PASSWORD
  ): Promise<APIResponse> {
    return context.post('/api/auth/login', { data: { login, password }, headers: JSON_HEADERS });
  }

  /** Signs in with a session cookie and returns the token it holds. */
  async function signIn(context: APIRequestContext, username: string): Promise<string> {
    const res = await login(context, username);
    expect(res.status()).toBe(200);
    return (await res.json()).token as string;
  }

  async function violationPaths(res: APIResponse): Promise<string[]> {
    const body = await res.json();
    return body.violations.map((v: { propertyPath: string }) => v.propertyPath);
  }

  test('a password change ends other logins and keeps the current one @api-account-security', async ({
    playwright,
  }) => {
    await seedUser({ username: 'alice' });
    await seedUser({ username: 'carol', visibility: 'internal' });
    const current = await newContext(playwright);
    const other = await newContext(playwright);
    const oldToken = await signIn(current, 'alice');
    await signIn(other, 'alice');
    expect((await other.get('/api/shared/carol')).status()).toBe(200);

    const change = await current.patch('/api/me', {
      data: { password: NEW_PASSWORD, currentPassword: DEFAULT_PASSWORD },
    });
    expect(change.status()).toBe(200);
    expect(change.headers()['set-cookie']).toContain('koi_token=');

    expect((await current.get('/api/me')).status()).toBe(200);
    expect((await current.post('/api/auth/refresh')).status()).toBe(200);

    const oldBearer = await newContext(playwright, oldToken);
    for (const ended of [other, oldBearer]) {
      expect((await ended.get('/api/me')).status()).toBe(401);
      expect((await ended.post('/api/auth/refresh')).status()).toBe(401);
      expect((await (await ended.get('/api/auth/status')).json()).authenticated).toBe(false);
      // Pages with an optional login treat it as an anonymous visitor
      expect((await ended.get('/api/shared/carol')).status()).toBe(404);
    }

    expect((await login(other, 'alice')).status()).toBe(401);
    expect((await login(other, 'alice', NEW_PASSWORD)).status()).toBe(200);
  });

  test('changing the password or email needs the current password @api-account-security', async ({
    playwright,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const session = await newContext(playwright);
    await signIn(session, 'alice');
    const hash = await getUserPasswordHash('alice');

    for (const change of [{ password: NEW_PASSWORD }, { email: 'new@example.com' }]) {
      for (const currentPassword of [undefined, '', 'WrongPassword1!']) {
        const res = await session.patch('/api/me', { data: { ...change, currentPassword } });
        expect(res.status()).toBe(422);
        expect(await violationPaths(res)).toEqual(['currentPassword']);
      }
    }
    expect(await getUserPasswordHash('alice')).toBe(hash);
    expect((await (await session.get('/api/me')).json()).email).toBe(alice.email);

    // Other settings do not need it, even when the form sends the unchanged email along
    const other = await session.patch('/api/me', { data: { email: alice.email, theme: 'dark' } });
    expect(other.status()).toBe(200);

    const email = await session.patch('/api/me', {
      data: { email: 'new@example.com', currentPassword: DEFAULT_PASSWORD },
    });
    expect(email.status()).toBe(200);
    expect((await email.json()).email).toBe('new@example.com');
    expect((await session.get('/api/me')).status()).toBe(200);
  });

  test('an edit running during a password change does not restore the old password @api-account-security', async ({
    playwright,
  }) => {
    await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    const alice = await seedUser({ username: 'alice' });
    const session = await newContext(playwright);
    const adminSession = await newContext(playwright);
    await signIn(adminSession, 'admin');

    const edits = [
      () => session.patch('/api/me', { data: { theme: 'dark' } }),
      () => adminSession.patch(`/api/admin/users/${alice.id}`, { data: { diskSpaceAllowed: 1 } }),
    ];
    for (const [i, edit] of edits.entries()) {
      await getPool().query('UPDATE koi_user SET password = $1 WHERE id = $2', [
        await getUserPasswordHash('admin'),
        alice.id,
      ]);
      await signIn(session, 'alice');

      // Hold the row, so that the edit has read the user but cannot write until the new
      // password is stored
      const newHash = `$2y$10$new-hash-${i}`;
      const client = await getPool().connect();
      let running: Promise<APIResponse>;
      try {
        await client.query('BEGIN');
        await client.query('UPDATE koi_user SET password = $1 WHERE id = $2', [newHash, alice.id]);
        running = edit();
        await expect
          .poll(async () => {
            const res = await getPool().query(
              `SELECT COUNT(*)::int AS waiting FROM pg_stat_activity WHERE wait_event_type = 'Lock'`
            );
            return res.rows[0].waiting;
          })
          .toBe(1);
        await client.query('COMMIT');
      } finally {
        client.release();
      }
      expect((await running).status()).toBe(200);
      expect(await getUserPasswordHash('alice')).toBe(newHash);
    }
  });

  test('a disabled user is refused with a token, with a cookie and at token issue @api-account-security', async ({
    playwright,
    request,
  }) => {
    await seedUser({ username: 'alice' });
    await seedUser({ username: 'carol', visibility: 'internal' });
    const cookie = await newContext(playwright);
    await signIn(cookie, 'alice');
    const token = await new ApiClient(request).authenticate('alice', DEFAULT_PASSWORD);
    const bearer = await newContext(playwright, token);
    expect((await cookie.get('/api/me')).status()).toBe(200);
    expect((await bearer.get('/api/me')).status()).toBe(200);

    await setUserEnabled('alice', false);

    for (const session of [cookie, bearer]) {
      for (const path of ['/api/me', '/api/collections', '/api/exports/csv', '/tools/export/csv']) {
        expect((await session.get(path)).status(), path).toBe(401);
      }
      expect((await session.post('/api/auth/refresh')).status()).toBe(401);
      expect((await session.get('/api/shared/carol')).status()).toBe(404);
    }

    const issue = (password: string) =>
      request.post('/api/authentication_token', {
        data: { username: 'alice', password },
        headers: JSON_HEADERS,
      });
    const disabled = await issue(DEFAULT_PASSWORD);
    const wrongPassword = await issue('WrongPassword1!');
    expect(disabled.status()).toBe(401);
    expect(await disabled.json()).toEqual(await wrongPassword.json());
  });

  test('a disabled admin cannot re-enable themselves @api-account-security', async ({
    playwright,
  }) => {
    const admin = await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    const session = await newContext(playwright);
    await signIn(session, 'admin');
    await setUserEnabled('admin', false);

    const res = await session.patch(`/api/admin/users/${admin.id}`, { data: { enabled: true } });
    expect(res.status()).toBe(401);
    const row = await getPool().query('SELECT enabled FROM koi_user WHERE id = $1', [admin.id]);
    expect(row.rows[0].enabled).toBe(false);
  });

  test('an admin reset ends the logins of that user without their password @api-account-security', async ({
    playwright,
  }) => {
    await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    const alice = await seedUser({ username: 'alice' });
    const adminSession = await newContext(playwright);
    const userSession = await newContext(playwright);
    await signIn(adminSession, 'admin');
    await signIn(userSession, 'alice');

    const quota = await adminSession.patch(`/api/admin/users/${alice.id}`, {
      data: { diskSpaceAllowed: 1024 },
    });
    expect(quota.status()).toBe(200);
    expect((await userSession.get('/api/me')).status()).toBe(200);

    const reset = await adminSession.patch(`/api/admin/users/${alice.id}`, {
      data: { password: NEW_PASSWORD },
    });
    expect(reset.status()).toBe(200);
    expect((await userSession.get('/api/me')).status()).toBe(401);
    expect((await login(userSession, 'alice', NEW_PASSWORD)).status()).toBe(200);
  });

  test('admins cannot disable themselves or the last enabled admin @api-account-security', async ({
    playwright,
  }) => {
    const admins = [
      await seedUser({ username: 'admin1', roles: ['ROLE_ADMIN'] }),
      await seedUser({ username: 'admin2', roles: ['ROLE_ADMIN'] }),
    ];
    const sessions = [await newContext(playwright), await newContext(playwright)];
    await signIn(sessions[0], 'admin1');
    await signIn(sessions[1], 'admin2');
    const setEnabled = (actor: number, target: number, enabled: boolean) =>
      sessions[actor].patch(`/api/admin/users/${admins[target].id}`, { data: { enabled } });

    const self = await setEnabled(0, 0, false);
    expect(self.status()).toBe(422);
    expect(await violationPaths(self)).toEqual(['enabled']);

    expect((await setEnabled(0, 1, false)).status()).toBe(200);
    expect((await setEnabled(1, 1, true)).status()).toBe(401);

    // Two admins disabling each other at the same time must leave one of them enabled
    for (let round = 0; round < 10; round++) {
      await setUserEnabled('admin1', true);
      await setUserEnabled('admin2', true);
      const results = await Promise.all([setEnabled(0, 1, false), setEnabled(1, 0, false)]);
      expect(results.filter((res) => res.status() === 200)).toHaveLength(1);
      const left = await getPool().query('SELECT id FROM koi_user WHERE enabled');
      expect(left.rows).toHaveLength(1);
    }
  });

  test('admins cannot remove their own admin role @api-account-security', async ({
    playwright,
  }) => {
    const admins = [
      await seedUser({ username: 'admin1', roles: ['ROLE_ADMIN'] }),
      await seedUser({ username: 'admin2', roles: ['ROLE_ADMIN'] }),
    ];
    const sessions = [await newContext(playwright), await newContext(playwright)];
    await signIn(sessions[0], 'admin1');
    await signIn(sessions[1], 'admin2');
    const setRoles = (actor: number, target: number, roles: string[]) =>
      sessions[actor].patch(`/api/admin/users/${admins[target].id}`, { data: { roles } });
    const adminNames = async () => {
      const res = await getPool().query(
        `SELECT username FROM koi_user WHERE roles::text LIKE '%"ROLE_ADMIN"%' ORDER BY username`
      );
      return res.rows.map((row) => row.username);
    };

    const refused = [
      await setRoles(0, 0, ['ROLE_USER']),
      await setRoles(0, 0, []),
      await sessions[0].put(`/api/admin/users/${admins[0].id}`, { data: { roles: ['ROLE_USER'] } }),
    ];
    for (const res of refused) {
      expect(res.status()).toBe(422);
      expect(await violationPaths(res)).toEqual(['roles']);
    }
    expect(await adminNames()).toEqual(['admin1', 'admin2']);

    // Other changes of the own account still work
    expect((await setRoles(0, 0, ['ROLE_ADMIN', 'ROLE_USER'])).status()).toBe(200);

    for (let round = 0; round < 10; round++) {
      const own = await Promise.all([setRoles(0, 0, []), setRoles(1, 1, [])]);
      expect(own.map((res) => res.status())).toEqual([422, 422]);
      expect(await adminNames()).toEqual(['admin1', 'admin2']);

      // Two admins demoting each other at the same time must leave one of them
      const other = await Promise.all([setRoles(0, 1, []), setRoles(1, 0, [])]);
      expect(other.map((res) => res.status()).sort()).toEqual([200, 403]);
      expect(await adminNames()).toHaveLength(1);
      await getPool().query(`UPDATE koi_user SET roles = '["ROLE_ADMIN"]'`);
    }

    expect((await setRoles(0, 1, ['ROLE_USER'])).status()).toBe(200);
    expect(await adminNames()).toEqual(['admin1']);
  });

  test('a user who becomes an admin during their deletion is kept @api-account-security', async ({
    playwright,
  }) => {
    await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    const alice = await seedUser({ username: 'alice' });
    const session = await newContext(playwright);
    await signIn(session, 'admin');

    // Hold the row, so that the deletion has to wait until the new role is stored
    const client = await getPool().connect();
    let running: Promise<APIResponse>;
    try {
      await client.query('BEGIN');
      await client.query(`UPDATE koi_user SET roles = '["ROLE_ADMIN"]' WHERE id = $1`, [alice.id]);
      running = session.delete(`/api/admin/users/${alice.id}`);
      await expect
        .poll(async () => {
          const res = await getPool().query(
            `SELECT COUNT(*)::int AS waiting FROM pg_stat_activity WHERE wait_event_type = 'Lock'`
          );
          return res.rows[0].waiting;
        })
        .toBe(1);
      await client.query('COMMIT');
    } finally {
      client.release();
    }
    expect((await running).status()).toBe(403);
    const left = await getPool().query('SELECT id FROM koi_user WHERE id = $1', [alice.id]);
    expect(left.rows).toHaveLength(1);
  });

  test('exports are skipped and imports fail once the owner is disabled @api-account-security', async ({
    playwright,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const session = await newContext(playwright);
    await signIn(session, 'alice');
    const collection = await (
      await session.post('/api/collections', { data: { title: 'Books' }, headers: JSON_HEADERS })
    ).json();

    const config = await session.put('/api/exports/github-pages/config', {
      data: {
        enabled: true,
        repoUrl: 'https://koillection.invalid/alice/site.git',
        branch: 'gh-pages',
        authMethod: 'pat',
        patToken: 'not-a-real-token',
        selectedCollectionIds: [collection.id],
        imageMode: 'full',
        interactiveJs: true,
        debounceSeconds: 5,
      },
    });
    expect(config.status()).toBe(200);

    const rows = Array.from({ length: 5000 }, (_, i) => `Item ${i}`);
    const upload = await session.post(`/api/collections/${collection.id}/imports/upload`, {
      multipart: {
        file: {
          name: 'items.csv',
          mimeType: 'text/csv',
          buffer: Buffer.from(['name', ...rows].join('\n')),
        },
      },
    });
    expect(upload.status()).toBe(201);
    const draft = await upload.json();
    const execute = await session.post(
      `/api/collections/${collection.id}/imports/${draft.id}/execute`,
      { data: { selectedRows: rows.map((_, i) => i) } }
    );
    expect(execute.status()).toBe(202);
    await setUserEnabled('alice', false);

    const importRow = async () =>
      (
        await getPool().query(
          'SELECT status, imported_items, errors::text FROM koi_import WHERE owner_id = $1',
          [alice.id]
        )
      ).rows[0];
    await expect.poll(async () => (await importRow()).status, { timeout: 30_000 }).toBe('failed');
    const failed = await importRow();
    expect(failed.imported_items).toBeLessThan(rows.length);
    expect(failed.errors).toContain('account is disabled');

    // The finished import and the created collection both queued an export: wait past its delay
    await new Promise((resolve) => setTimeout(resolve, 9_000));
    const exported = await getPool().query(
      'SELECT last_export_status FROM koi_github_pages_config WHERE owner_id = $1',
      [alice.id]
    );
    expect(exported.rows[0].last_export_status).toBeNull();
  });
});
