import { test, expect, APIRequestContext, APIResponse } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  getUserPasswordHash,
  closePool,
  DEFAULT_PASSWORD,
} from '../../fixtures/db';

const WEAK_PASSWORDS = ['aaaaaaaa', 'aaaaaaa_', '12345678', 'aaaaaa1', '.aaaaaa1'];
const JSON_HEADERS = { 'Content-Type': 'application/json', Accept: 'application/json' };

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP sets passwords with its HTML forms only, so these run against koillection-rs only.
if (process.env.TARGET === 'rust-yew') {
  test.describe('@api-password-rule Rule for new passwords', () => {
    test.beforeEach(async () => {
      await resetDatabase();
    });

    function login(
      request: APIRequestContext,
      username: string,
      password: string
    ): Promise<APIResponse> {
      return request.post('/api/auth/login', {
        data: { login: username, password },
        headers: JSON_HEADERS,
      });
    }

    async function expectRefused(res: APIResponse, password: string): Promise<void> {
      expect(res.status(), password).toBe(422);
      const body = await res.text();
      const paths = JSON.parse(body).violations.map(
        (v: { propertyPath: string }) => v.propertyPath
      );
      expect(paths, password).toEqual(['password']);
      expect(body).not.toContain(password);
    }

    test('the first user needs a password that follows the rule @api-password-rule', async ({
      request,
    }) => {
      const create = (password: string) =>
        request.post('/api/auth/first-connection', {
          data: { username: 'admin', email: 'admin@example.com', password },
          headers: JSON_HEADERS,
        });
      for (const password of WEAK_PASSWORDS) {
        await expectRefused(await create(password), password);
      }
      expect((await create('aaaaaaa1')).status()).toBe(201);
      expect(await getUserPasswordHash('admin')).toMatch(/^\$2y\$13\$/);
    });

    test('admins cannot set a password that breaks the rule @api-password-rule', async ({
      request,
    }) => {
      await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
      expect((await login(request, 'admin', DEFAULT_PASSWORD)).status()).toBe(200);
      const create = (password: string) =>
        request.post('/api/admin/users', {
          data: { username: 'alice', email: 'alice@example.com', password },
        });
      for (const password of WEAK_PASSWORDS) {
        await expectRefused(await create(password), password);
      }
      const created = await create('aaaaaaa!');
      expect(created.status()).toBe(201);

      const { id } = await created.json();
      const hash = await getUserPasswordHash('alice');
      const update = (password: string) =>
        request.patch(`/api/admin/users/${id}`, { data: { password } });
      for (const password of WEAK_PASSWORDS) {
        await expectRefused(await update(password), password);
      }
      expect(await getUserPasswordHash('alice')).toBe(hash);
      expect((await update('bbbbbbb!')).status()).toBe(200);
      expect((await login(request, 'alice', 'bbbbbbb!')).status()).toBe(200);
    });

    test('a user with an old weak password signs in and can change it @api-password-rule', async ({
      request,
    }) => {
      // Made by an earlier version of koillection-rs
      const weakHash = '$2y$10$PQ.AVUEKzdaNRbt96RyyMO0xY6hlQippecndKtYHWX78NbbPpp81.';
      await seedUser({ username: 'alice', passwordHash: weakHash });
      expect((await login(request, 'alice', 'aaaaaaaa')).status()).toBe(200);
      expect((await request.patch('/api/me', { data: { theme: 'dark' } })).status()).toBe(200);

      const change = (password: string) =>
        request.patch('/api/me', { data: { password, currentPassword: 'aaaaaaaa' } });
      for (const password of WEAK_PASSWORDS) {
        await expectRefused(await change(password), password);
      }
      expect(await getUserPasswordHash('alice')).toBe(weakHash);

      const long = 'Correct horse battery staple 1 '.repeat(3);
      expect((await change(long)).status()).toBe(200);
      expect((await login(request, 'alice', long)).status()).toBe(200);
      expect((await login(request, 'alice', `${long}x`)).status()).toBe(401);
    });

    test('an old long password still works @api-password-rule', async ({ request }) => {
      // Made by an earlier version of koillection-rs, which gave the password to bcrypt unchanged
      await seedUser({
        username: 'alice',
        passwordHash: '$2y$10$Em9RgWy0xUkEs8sTvOAnSOdpE1RYjz2Yt4HiMdnBYyECyBTVv/0Wy',
      });
      const long = 'Correct horse battery staple 1 '.repeat(3);
      expect((await login(request, 'alice', long)).status()).toBe(200);
    });
  });
}
