import { test, expect, APIRequestContext, APIResponse } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserEnabled,
  closePool,
  DEFAULT_PASSWORD,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

const NEW_PASSWORD = 'NewPassword456!';
const DAY = 86_400;
const MONTH = 2_628_000;

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP offers this only in its login form.
test.describe('@api-stay-signed-in Lifetime of logins', () => {
  test.beforeEach(async () => {
    await resetDatabase();
    await seedUser({ username: 'alice' });
  });

  async function login(
    context: APIRequestContext,
    staySignedIn?: boolean,
    password = DEFAULT_PASSWORD
  ): Promise<APIResponse> {
    const res = await context.post('/api/auth/login', {
      data: { login: 'alice', password, staySignedIn },
    });
    expect(res.status(), await res.text()).toBe(200);
    return res;
  }

  function tokenLifetime(token: string): number {
    const claims = JSON.parse(Buffer.from(token.split('.')[1], 'base64url').toString());
    return claims.exp - claims.iat;
  }

  /** The lifetime of the login cookie, which must be that of the token inside. */
  function cookieLifetime(res: APIResponse): number {
    const cookie = res
      .headersArray()
      .filter((h) => h.name.toLowerCase() === 'set-cookie')
      .map((h) => /^koi_token=([^;]+);.*Max-Age=(\d+)/.exec(h.value))
      .find((match) => match);
    expect(cookie).toBeTruthy();
    const maxAge = Number(cookie![2]);
    expect(tokenLifetime(cookie![1])).toBe(maxAge);
    return maxAge;
  }

  test('a login lasts a month only when asked for @api-stay-signed-in', async ({ request }) => {
    for (const [staySignedIn, lifetime] of [
      [true, MONTH],
      [false, DAY],
      [undefined, DAY],
    ] as const) {
      const res = await login(request, staySignedIn);
      expect(cookieLifetime(res), String(staySignedIn)).toBe(lifetime);
      expect(tokenLifetime((await res.json()).token)).toBe(lifetime);
    }
  });

  test('a renewed login keeps its lifetime @api-stay-signed-in', async ({ request }) => {
    let password = DEFAULT_PASSWORD;
    for (const [staySignedIn, lifetime] of [
      [true, MONTH],
      [false, DAY],
    ] as const) {
      await login(request, staySignedIn, password);
      expect(cookieLifetime(await request.post('/api/auth/refresh'))).toBe(lifetime);

      const currentPassword = password;
      password = `${NEW_PASSWORD}${lifetime}`;
      const change = await request.patch('/api/me', { data: { password, currentPassword } });
      expect(change.status()).toBe(200);
      expect(cookieLifetime(change)).toBe(lifetime);

      // Other changes do not renew it
      const other = await request.patch('/api/me', { data: { theme: 'dark' } });
      expect(other.status()).toBe(200);
      expect(other.headers()['set-cookie']).toBeUndefined();
    }
  });

  test('a password change and disabling the user end a long login @api-stay-signed-in', async ({
    playwright,
    request,
  }) => {
    const other = await playwright.request.newContext({ baseURL: process.env.BASE_URL });
    try {
      await login(request, true);
      await login(other, true);
      const data = { password: NEW_PASSWORD, currentPassword: DEFAULT_PASSWORD };
      expect((await request.patch('/api/me', { data })).status()).toBe(200);
      expect((await other.get('/api/me')).status()).toBe(401);
      expect((await other.post('/api/auth/refresh')).status()).toBe(401);
      expect((await request.get('/api/me')).status()).toBe(200);

      await setUserEnabled('alice', false);
      expect((await request.get('/api/me')).status()).toBe(401);
      expect((await request.post('/api/auth/refresh')).status()).toBe(401);
    } finally {
      await other.dispose();
    }
  });

  test('tokens for API clients last 24 hours @api-stay-signed-in', async ({ request }) => {
    const token = await new ApiClient(request).authenticate('alice', DEFAULT_PASSWORD);
    expect(tokenLifetime(token)).toBe(DAY);
    const res = await request.post('/api/authentication_token', {
      data: { username: 'alice', password: DEFAULT_PASSWORD, staySignedIn: true },
    });
    expect(tokenLifetime((await res.json()).token)).toBe(DAY);
  });
});
