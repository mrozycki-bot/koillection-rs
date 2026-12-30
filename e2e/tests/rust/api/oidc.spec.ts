import { test as base, expect, APIRequestContext, APIResponse } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserEnabled,
  closePool,
  getPool,
  DEFAULT_PASSWORD,
} from '../../../fixtures/shared/db';
import {
  decide,
  Fault,
  linkThroughProvider,
  loginThroughProvider,
  loginWithPassword,
  MOCK_OIDC_URL,
  open,
  startLink,
  startLogin,
  target,
} from '../../../fixtures/rust/oidc';

const DAY = 86_400;
const MONTH = 2_628_000;

// `other` is a second browser
const test = base.extend<{ other: APIRequestContext }>({
  other: async ({ playwright }, use) => {
    const other = await playwright.request.newContext({ baseURL: process.env.BASE_URL });
    await use(other);
    await other.dispose();
  },
});

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no login through a provider.
test.describe('@api-oidc Login with OpenID Connect', () => {
  test.beforeEach(async () => {
    await resetDatabase();
    await seedUser({ username: 'alice' });
  });

  async function usernameOf(request: APIRequestContext): Promise<string | null> {
    const status = await (await request.get('/api/auth/status')).json();
    return status.user?.username ?? null;
  }

  async function isLinked(request: APIRequestContext): Promise<boolean> {
    const link = await (await request.get('/api/me/oidc')).json();
    expect(link.available).toBe(true);
    return link.linked;
  }

  async function linkAlice(request: APIRequestContext): Promise<void> {
    await loginWithPassword(request, 'alice');
    expect(target(await linkThroughProvider(request))).toBe('/profile');
    expect(await isLinked(request)).toBe(true);
  }

  function cookie(res: APIResponse, name: string): string | undefined {
    return res
      .headersArray()
      .filter((h) => h.name.toLowerCase() === 'set-cookie')
      .map((h) => h.value)
      .find((value) => value.startsWith(`${name}=`));
  }

  test('the status says how to sign in @api-oidc', async ({ request }) => {
    const status = await (await request.get('/api/auth/status')).json();
    expect(status.oidc).toEqual({
      buttonLabel: 'Use the mock provider',
      loginUrl: `${process.env.BASE_URL}/api/auth/oidc/login`,
    });
  });

  test('a linked user can sign in, with the chosen lifetime @api-oidc', async ({
    request,
    other,
  }) => {
    await linkAlice(request);
    for (const [staySignedIn, lifetime] of [
      [true, MONTH],
      [false, DAY],
    ] as const) {
      const res = await loginThroughProvider(other, {}, staySignedIn);
      expect(target(res)).toBe('/collections');
      expect(cookie(res, 'koi_token')).toContain(`Max-Age=${lifetime}`);
      expect(cookie(res, 'koi_token')).toContain('HttpOnly');
      expect(cookie(res, 'koi_oidc')).toContain('Max-Age=0');
      expect(await usernameOf(other)).toBe('alice');
      await other.post('/api/auth/logout');
    }
  });

  test('an account that is not linked cannot sign in @api-oidc', async ({ request, other }) => {
    await linkAlice(request);
    // The name and email of a user are no link either
    for (const subject of ['subject-2', 'alice', 'alice@example.com']) {
      const res = await loginThroughProvider(other, { subject });
      expect(target(res)).toBe('/login?oidcProblem=not-linked');
      expect(cookie(res, 'koi_token')).toBeUndefined();
      expect(await usernameOf(other)).toBeNull();
    }
  });

  test('a disabled user cannot sign in @api-oidc', async ({ request, other }) => {
    await linkAlice(request);
    await setUserEnabled('alice', false);
    const res = await loginThroughProvider(other);
    expect(target(res)).toBe('/login?oidcProblem=disabled');
    expect(await usernameOf(other)).toBeNull();
  });

  test('wrong ID tokens are refused @api-oidc', async ({ request, other }) => {
    await linkAlice(request);
    const faults: Fault[] = ['issuer', 'audience', 'nonce', 'expired', 'signature'];
    for (const fault of faults) {
      const res = await loginThroughProvider(other, { fault });
      expect(target(res), fault).toBe('/login?oidcProblem=failed');
      expect(await usernameOf(other), fault).toBeNull();
    }
  });

  test('a new key of the provider is accepted @api-oidc', async ({ request, other }) => {
    await linkAlice(request);
    expect((await request.post(`${MOCK_OIDC_URL}/rotate-key`)).status()).toBe(200);
    expect(target(await loginThroughProvider(other))).toBe('/collections');
  });

  test('a return works once, and only in the browser that started @api-oidc', async ({
    request,
    other,
  }) => {
    await linkAlice(request);
    const expired = '/login?oidcProblem=expired';

    // Someone else's address does not sign this browser in
    const returnUrl = await decide(request, await startLogin(request));
    expect(target(await open(other, returnUrl))).toBe(expired);
    await startLogin(other);
    expect(target(await open(other, returnUrl))).toBe(expired);
    expect(await usernameOf(other)).toBeNull();

    const own = await decide(other, await startLogin(other));
    const changed = new URL(own);
    changed.searchParams.set('state', 'another-state');
    expect(target(await open(other, changed.href))).toBe(expired);
    // The failed return has ended this login
    expect(target(await open(other, own))).toBe(expired);

    const good = await decide(other, await startLogin(other));
    expect(target(await open(other, good))).toBe('/collections');
    await other.post('/api/auth/logout');
    expect(target(await open(other, good))).toBe(expired);
    expect(await usernameOf(other)).toBeNull();
  });

  test('a cancelled login is reported @api-oidc', async ({ request }) => {
    const res = await loginThroughProvider(request, { deny: true });
    expect(target(res)).toBe('/login?oidcProblem=cancelled');
  });

  test('linking and unlinking need the current password @api-oidc', async ({ request, other }) => {
    await linkAlice(request);
    for (const path of ['/api/me/oidc/link', '/api/me/oidc/unlink']) {
      for (const data of [{}, { currentPassword: 'WrongPassword1!' }]) {
        const res = await request.post(path, { data });
        expect(res.status(), path).toBe(422);
        expect((await res.json()).violations[0].propertyPath).toBe('currentPassword');
      }
      expect((await other.post(path, { data: {} })).status(), path).toBe(401);
    }
    expect(await isLinked(request)).toBe(true);

    const data = { currentPassword: DEFAULT_PASSWORD };
    expect((await request.post('/api/me/oidc/link', { data })).status()).toBe(409);
    expect((await request.post('/api/me/oidc/unlink', { data })).status()).toBe(204);
    expect(await isLinked(request)).toBe(false);
    expect(target(await loginThroughProvider(other))).toBe('/login?oidcProblem=not-linked');
  });

  test('an account of the provider belongs to one user @api-oidc', async ({ request, other }) => {
    await linkAlice(request);
    await seedUser({ username: 'bob' });
    await loginWithPassword(other, 'bob');
    const res = await linkThroughProvider(other);
    expect(target(res)).toBe('/profile?oidcProblem=linked-elsewhere');
    expect(await isLinked(other)).toBe(false);
    expect(await isLinked(request)).toBe(true);
  });

  test('a link is only for the user who started it @api-oidc', async ({ request }) => {
    await seedUser({ username: 'bob' });
    await loginWithPassword(request, 'alice');
    const returnUrl = await decide(request, await startLink(request));
    await loginWithPassword(request, 'bob');
    expect(target(await open(request, returnUrl))).toBe('/profile?oidcProblem=signed-out');
    expect(await isLinked(request)).toBe(false);
  });

  test('a link is refused when another one was added meanwhile @api-oidc', async ({
    request,
    other,
  }) => {
    await loginWithPassword(request, 'alice');
    const returnUrl = await decide(request, await startLink(request), { subject: 'subject-2' });
    await linkAlice(other);
    expect(target(await open(request, returnUrl))).toBe('/profile?oidcProblem=already-linked');
  });

  test('deleting a user deletes the link @api-oidc', async ({ request, other }) => {
    await linkAlice(request);
    await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    await loginWithPassword(other, 'admin');
    const { id } = (await (await request.get('/api/auth/status')).json()).user;
    expect((await other.delete(`/api/admin/users/${id}`)).status()).toBe(204);
    const links = await getPool().query('SELECT 1 FROM koi_user_identity');
    expect(links.rowCount).toBe(0);
  });
});
