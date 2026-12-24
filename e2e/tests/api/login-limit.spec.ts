import { test, expect, APIRequestContext, APIResponse } from '@playwright/test';
import { resetDatabase, seedUser, closePool, DEFAULT_PASSWORD } from '../../fixtures/db';

const JSON_HEADERS = { 'Content-Type': 'application/json', Accept: 'application/json' };
const WRONG_PASSWORD = 'WrongPassword1!';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no limit, so these run against koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@api-login-limit Limit for failed logins', () => {
    // The server trusts the X-Forwarded-For header of the test runner. Every test uses its own
    // addresses, because failures count for a minute.
    test.beforeEach(async () => {
      await resetDatabase();
      await seedUser({ username: 'alice' });
      await seedUser({ username: 'bob' });
    });

    function webLogin(
      request: APIRequestContext,
      address: string,
      login: string,
      password: string
    ): Promise<APIResponse> {
      return request.post('/api/auth/login', {
        data: { login, password },
        headers: { ...JSON_HEADERS, 'X-Forwarded-For': address },
      });
    }

    function issueToken(
      request: APIRequestContext,
      address: string,
      username: string,
      password: string
    ): Promise<APIResponse> {
      return request.post('/api/authentication_token', {
        data: { username, password },
        headers: { ...JSON_HEADERS, 'X-Forwarded-For': address },
      });
    }

    test('five failures block the username for that address only @api-login-limit', async ({
      request,
    }) => {
      const address = '198.51.100.1';
      for (let i = 0; i < 5; i++) {
        // Both logins count together, and an address the client adds itself changes nothing
        const attempt = i % 2 === 0 ? webLogin : issueToken;
        const res = await attempt(request, `203.0.113.${i}, ${address}`, 'alice', WRONG_PASSWORD);
        expect(res.status()).toBe(401);
      }
      for (const attempt of [webLogin, issueToken]) {
        const blocked = await attempt(request, address, 'alice', DEFAULT_PASSWORD);
        expect(blocked.status()).toBe(429);
        expect(blocked.headers()['retry-after']).toBe('60');
        const forged = await attempt(request, `203.0.113.9, ${address}`, 'alice', DEFAULT_PASSWORD);
        expect(forged.status()).toBe(429);
        expect((await attempt(request, address, 'bob', DEFAULT_PASSWORD)).status()).toBe(200);
        const elsewhere = await attempt(request, '198.51.100.2', 'alice', DEFAULT_PASSWORD);
        expect(elsewhere.status()).toBe(200);
      }
    });

    test('the limit does not tell which users exist @api-login-limit', async ({ request }) => {
      const responses = async (login: string) => {
        const result: unknown[] = [];
        for (let i = 0; i < 6; i++) {
          const res = await webLogin(request, '198.51.100.3', login, WRONG_PASSWORD);
          result.push([res.status(), await res.json()]);
        }
        return result;
      };
      const known = await responses('alice');
      expect(known.map((entry) => (entry as [number])[0])).toEqual([401, 401, 401, 401, 401, 429]);
      expect(await responses('nobody')).toEqual(known);
      // Nor which email belongs to a blocked username
      expect(
        (await webLogin(request, '198.51.100.3', 'alice@example.com', WRONG_PASSWORD)).status()
      ).toBe(401);
    });

    test('parallel requests get no more attempts @api-login-limit', async ({ request }) => {
      const results = await Promise.all(
        Array.from({ length: 20 }, () =>
          webLogin(request, '198.51.100.4', 'alice', WRONG_PASSWORD)
        )
      );
      const statuses = results.map((res) => res.status());
      expect(statuses.filter((status) => status === 401)).toHaveLength(5);
      expect(statuses.filter((status) => status === 429)).toHaveLength(15);
    });

    test('an address gets 25 attempts for all usernames @api-login-limit', async ({ request }) => {
      const address = '198.51.100.5';
      const results = await Promise.all(
        Array.from({ length: 25 }, (_, i) => webLogin(request, address, `user${i}`, WRONG_PASSWORD))
      );
      expect(results.map((res) => res.status())).toEqual(Array(25).fill(401));
      expect((await webLogin(request, address, 'alice', DEFAULT_PASSWORD)).status()).toBe(429);
      expect((await webLogin(request, '198.51.100.6', 'alice', DEFAULT_PASSWORD)).status()).toBe(
        200
      );
    });

    test('the current password has the limit, too @api-login-limit', async ({ request }) => {
      const headers = { 'X-Forwarded-For': '198.51.100.7' };
      const login = await webLogin(request, '198.51.100.7', 'alice', DEFAULT_PASSWORD);
      expect(login.status()).toBe(200);
      const change = (currentPassword: string, username?: string) =>
        request.patch('/api/me', {
          data: { username, email: 'new@example.com', currentPassword },
          headers,
        });
      for (let i = 0; i < 5; i++) {
        expect((await change(WRONG_PASSWORD)).status()).toBe(422);
      }
      expect((await change(DEFAULT_PASSWORD)).status()).toBe(429);

      // A new username does not reset it, and everything else keeps working
      const rename = await request.patch('/api/me', { data: { username: 'alice2' }, headers });
      expect(rename.status()).toBe(200);
      expect((await change(DEFAULT_PASSWORD)).status()).toBe(429);
    });
  });
}
