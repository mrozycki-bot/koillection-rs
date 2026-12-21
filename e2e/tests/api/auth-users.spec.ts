import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, DEFAULT_PASSWORD } from '../../fixtures/db';
import { ApiClient } from '../../fixtures/api-client';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-auth Authentication & API Discovery', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('public API discovery and OpenAPI docs are accessible without auth @api-auth', async ({
    request,
  }) => {
    const rootJson = await request.get('/api', {
      headers: { Accept: 'application/ld+json' },
    });
    expect(rootJson.status()).toBe(200);

    const docs = await request.get('/api/docs', {
      headers: { Accept: 'application/vnd.openapi+json' },
    });
    expect(docs.status()).toBe(200);
    const spec = await docs.json();
    expect(spec.openapi).toBeTruthy();
  });

  test('protected endpoints reject unauthenticated requests with 401 @api-auth', async ({
    request,
  }) => {
    const res = await request.get('/api/collections', {
      headers: { Accept: 'application/ld+json' },
    });
    expect(res.status()).toBe(401);
  });

  test('POST /api/authentication_token issues JWT for valid username and rejects invalid @api-auth', async ({
    request,
  }) => {
    const user = await seedUser({ username: 'alice' });

    // Valid credentials
    const ok = await request.post('/api/authentication_token', {
      data: { username: user.username, password: DEFAULT_PASSWORD },
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
    });
    expect(ok.status()).toBe(200);
    const body = await ok.json();
    expect(typeof body.token).toBe('string');
    expect(body.token.split('.').length).toBe(3);

    // Wrong password
    const badPass = await request.post('/api/authentication_token', {
      data: { username: user.username, password: 'WrongPassword1!' },
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
    });
    expect(badPass.status()).toBe(401);

    // Unknown user
    const badUser = await request.post('/api/authentication_token', {
      data: { username: 'nobody', password: DEFAULT_PASSWORD },
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
    });
    expect(badUser.status()).toBe(401);
  });
});

test.describe('@api-users Users & Ownership Isolation', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('GET /api/users and GET /api/users/{id} enforce ownership and content negotiation @api-users', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const bob = await seedUser({ username: 'bob' });

    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    // JSON-LD (unprefixed API Platform 5 keys)
    const ldRes = await client.get('/api/users', 'application/ld+json');
    expect(ldRes.status()).toBe(200);
    const ldBody = await ldRes.json();
    expect(ldBody.totalItems).toBe(1);
    expect(ldBody.member).toHaveLength(1);
    expect(ldBody.member[0].id).toBe(alice.id);
    expect(ldBody.member[0].username).toBe('alice');

    // Plain JSON
    const jsonRes = await client.get('/api/users', 'application/json');
    expect(jsonRes.status()).toBe(200);
    const jsonBody = await jsonRes.json();
    expect(Array.isArray(jsonBody)).toBe(true);
    expect(jsonBody).toHaveLength(1);
    expect(jsonBody[0].id).toBe(alice.id);

    // Own user item
    const selfRes = await client.get(`/api/users/${alice.id}`);
    expect(selfRes.status()).toBe(200);
    const selfBody = await selfRes.json();
    expect(selfBody.email).toBe(alice.email);

    // Other user item -> 404
    const otherRes = await client.get(`/api/users/${bob.id}`);
    expect(otherRes.status()).toBe(404);
  });
});
