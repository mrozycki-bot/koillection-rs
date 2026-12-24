import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  seedInventory,
  setConfiguration,
  closePool,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-loans @api-inventories @api-logs @api-metrics Operational & Tracking APIs', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('Loans CRUD, subresources & return update @api-loans', async ({ request }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const col = await (await client.post('/api/collections', { title: 'Games' })).json();
    const item = await (
      await client.post('/api/items', {
        name: 'Zelda',
        collection: `/api/collections/${col.id}`,
      })
    ).json();

    const loanRes = await client.post('/api/loans', {
      item: `/api/items/${item.id}`,
      lentTo: 'Charlie',
      lentAt: '2026-01-15T10:00:00+00:00',
    });
    expect(loanRes.status()).toBe(201);
    const loan = await loanRes.json();
    expect(loan.lentTo).toBe('Charlie');
    expect(loan.returnedAt).toBeNull();

    expect((await (await client.get(`/api/items/${item.id}/loans`)).json()).totalItems).toBe(1);
    expect((await (await client.get(`/api/loans/${loan.id}/item`)).json()).id).toBe(item.id);

    const returned = await client.patch(`/api/loans/${loan.id}`, {
      returnedAt: '2026-02-01T12:00:00+00:00',
    });
    expect(returned.status()).toBe(200);
    expect((await returned.json()).returnedAt).toBeTruthy();

    expect((await client.delete(`/api/loans/${loan.id}`)).status()).toBe(204);
  });

  test('Inventories GET, GET/{id} & DELETE @api-inventories', async ({ request }) => {
    const alice = await seedUser({ username: 'alice' });
    const invId = await seedInventory(alice.id, 'Spring Audit', []);

    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const list = await (await client.get('/api/inventories')).json();
    expect(list.totalItems).toBe(1);
    expect(list.member[0].id).toBe(invId);

    const one = await (await client.get(`/api/inventories/${invId}`)).json();
    expect(one.name).toBe('Spring Audit');

    expect((await client.delete(`/api/inventories/${invId}`)).status()).toBe(204);
  });

  test('Logs record create & delete with PHP FQCN objectClass and objectDeleted @api-logs', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const col = await (await client.post('/api/collections', { title: 'Tracked' })).json();
    expect((await client.delete(`/api/collections/${col.id}`)).status()).toBe(204);

    const logs = await (await client.get('/api/logs')).json();
    expect(logs.totalItems).toBeGreaterThanOrEqual(2);
    const colLogs = logs.member.filter((l: { objectId: string }) => l.objectId === col.id);
    expect(colLogs.length).toBe(2);
    for (const log of colLogs) {
      expect(log.objectClass).toBe('App\\Entity\\Collection');
      expect(log.objectDeleted).toBe(true);
    }

    const singleLog = await client.get(`/api/logs/${colLogs[0].id}`);
    expect(singleLog.status()).toBe(200);
  });

  test('GET /api/metrics returns 404 when disabled and Prometheus text/plain when enabled @api-metrics', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    await client.post('/api/collections', { title: 'MetricCol' });

    // Disabled by default -> 404 Not Found
    const disabled = await request.get('/api/metrics');
    expect(disabled.status()).toBe(404);

    // Enable via DB fixture
    await setConfiguration('enable-metrics', '1');
    const enabled = await request.get('/api/metrics');
    expect(enabled.status()).toBe(200);
    expect(enabled.headers()['content-type']).toContain('text/plain');
    const body = await enabled.text();
    expect(body).toContain('user_total 1');
    expect(body).toContain('collection_total 1');
    expect(body).toContain(`collection_total{user="alice"} 1`);
    expect(body).toContain('used_disk_space_bytes_total');
    expect(body).toContain('available_disk_space_bytes_total{user="alice"}');
  });
});
