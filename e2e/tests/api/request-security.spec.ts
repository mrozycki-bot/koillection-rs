import { test, expect, APIRequestContext, APIResponse } from '@playwright/test';
import { resetDatabase, seedUser, closePool, DEFAULT_PASSWORD } from '../../fixtures/db';

const JSON_HEADERS = { 'Content-Type': 'application/json', Accept: 'application/json' };
const OTHER_ORIGIN = 'http://other-app.example';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP does not check the origin on /api and has other login cookies, so these run against
// koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@api-request-security Login cookie & requests from other origins', () => {
    const ownOrigin = new URL(process.env.BASE_URL ?? '').origin;

    test.beforeEach(async () => {
      await resetDatabase();
      await seedUser({ username: 'alice' });
    });

    async function login(
      request: APIRequestContext,
      headers: Record<string, string> = {}
    ): Promise<APIResponse> {
      const res = await request.post('/api/auth/login', {
        data: { login: 'alice', password: DEFAULT_PASSWORD },
        headers: { ...JSON_HEADERS, ...headers },
      });
      expect(res.status()).toBe(200);
      return res;
    }

    function createTag(
      request: APIRequestContext,
      label: string,
      headers: Record<string, string>
    ): Promise<APIResponse> {
      return request.post('/api/tags', { data: { label }, headers: { ...JSON_HEADERS, ...headers } });
    }

    test('the login works over plain http @api-request-security', async ({ request }) => {
      const res = await login(request, { Origin: ownOrigin });
      const setCookies = res.headersArray().filter((h) => h.name.toLowerCase() === 'set-cookie');
      const loginCookie = setCookies.find((h) => h.value.startsWith('koi_token='));
      expect(loginCookie?.value).toContain('HttpOnly');
      expect(loginCookie?.value).not.toContain('Secure');
      expect(res.headers()['strict-transport-security']).toBeUndefined();
      expect((await request.get('/api/me')).status()).toBe(200);

      expect((await request.post('/api/auth/logout')).status()).toBe(204);
      expect((await request.get('/api/me')).status()).toBe(401);
    });

    test('the login cookie is Secure behind a proxy with https @api-request-security', async ({
      request,
    }) => {
      const proxied = { 'X-Forwarded-Proto': 'https' };
      const res = await login(request, proxied);
      const setCookie = res.headers()['set-cookie'];
      expect(setCookie).toContain('; Secure');
      expect(setCookie).toContain('HttpOnly');
      expect(res.headers()['strict-transport-security']).toContain('max-age=');

      const session = { ...proxied, Cookie: setCookie.split(';')[0] };
      expect((await request.get('/api/me', { headers: session })).status()).toBe(200);
      const crossOrigin = await createTag(request, 'Refused', { ...session, Origin: OTHER_ORIGIN });
      expect(crossOrigin.status()).toBe(403);
    });

    test('changes from another origin are refused with the cookie @api-request-security', async ({
      request,
    }) => {
      await login(request);
      const otherOrigins: Record<string, string>[] = [
        { Origin: OTHER_ORIGIN },
        { Origin: 'null' },
        { Origin: OTHER_ORIGIN, 'Sec-Fetch-Site': 'cross-site' },
        { Origin: OTHER_ORIGIN, 'Sec-Fetch-Site': 'same-site' },
      ];
      for (const headers of otherOrigins) {
        expect((await createTag(request, 'Refused', headers)).status()).toBe(403);
        const change = await request.patch('/api/me', { data: { theme: 'dark' }, headers });
        expect(change.status()).toBe(403);
      }
      const tags = await request.get('/api/tags', { headers: { Accept: 'application/json' } });
      expect(await tags.json()).toEqual([]);

      // Reading is left to CORS, and requests of the app itself or of scripts keep working
      const read = await request.get('/api/me', { headers: { Origin: OTHER_ORIGIN } });
      expect(read.status()).toBe(200);
      expect((await createTag(request, 'App', { Origin: ownOrigin })).status()).toBe(201);
      expect((await createTag(request, 'Script', {})).status()).toBe(201);
    });

    test('API tokens work from another origin @api-request-security', async ({ playwright }) => {
      const client = await playwright.request.newContext({ baseURL: process.env.BASE_URL });
      const headers = { Origin: OTHER_ORIGIN, 'Sec-Fetch-Site': 'cross-site' };
      const issued = await client.post('/api/authentication_token', {
        data: { username: 'alice', password: DEFAULT_PASSWORD },
        headers: { ...JSON_HEADERS, ...headers },
      });
      expect(issued.status()).toBe(200);
      const authorized = { ...headers, Authorization: `Bearer ${(await issued.json()).token}` };
      const created = await createTag(client, 'Client', authorized);
      expect(created.status()).toBe(201);
      expect(created.headers()['access-control-allow-origin']).toBe(OTHER_ORIGIN);
      await client.dispose();
    });

    test('private data is not stored by caches @api-request-security', async ({ request }) => {
      expect((await login(request)).headers()['cache-control']).toBe('no-store');
      for (const path of ['/api/me', '/api/collections', '/api/exports/csv', '/tools/export/csv']) {
        const res = await request.get(path);
        expect(res.status()).toBe(200);
        expect(res.headers()['cache-control']).toBe('no-store');
      }
      expect((await request.get('/')).headers()['cache-control']).toBeUndefined();
    });
  });
}
