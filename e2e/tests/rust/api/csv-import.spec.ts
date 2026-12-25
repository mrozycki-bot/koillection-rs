import fs from 'fs';
import path from 'path';
import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setUserEnabled,
  getPool,
  closePool,
  SeededUser,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';
import { ALLOWED_MOCK_URL, REJECTED_MOCK_URL, serveMockFile } from '../../../fixtures/rust/mock-server';

const UPLOADS_DIR = process.env.UPLOADS_DIR ?? '/uploads';
const UNREACHABLE = 'The image was not saved: this URL cannot be reached';

interface ImportJob {
  status: string;
  totalRows: number;
  processedRows: number;
  importedItems: number;
  errors: { lines: number[]; message: string; warning: boolean }[];
}

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP drops images it cannot load without a word and has no import API.
test.describe('@api-csv-import CSV import', () => {
  let client: ApiClient;
  let user: SeededUser;
  let collectionId: string;

  test.beforeAll(() => {
    serveMockFile('cover.png', createTestPng(400, 400));
    serveMockFile('fake.png', Buffer.from('<html>Not an image</html>'));
  });

  async function setUp(client_: ApiClient, diskSpaceAllowed?: number): Promise<void> {
    await resetDatabase();
    user = await seedUser({ username: 'alice', diskSpaceAllowed });
    client = client_;
    await client.authenticate(user.username, user.password);
    const res = await client.post('/api/collections', { title: 'Books' });
    expect(res.status()).toBe(201);
    collectionId = (await res.json()).id;
  }

  test.beforeEach(async ({ request }) => {
    await setUp(new ApiClient(request));
  });

  async function upload(lines: string[]): Promise<string> {
    const res = await client.uploadMultipart(
      `/api/collections/${collectionId}/imports/upload`,
      'file',
      'items.csv',
      'text/csv',
      Buffer.from(lines.join('\n'))
    );
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  /** Uploads the CSV lines and starts importing all rows. Returns the address of the job. */
  async function startImport(lines: string[]): Promise<string> {
    const draftId = await upload(lines);
    const res = await client.post(
      `/api/collections/${collectionId}/imports/${draftId}/execute`,
      { selectedRows: lines.slice(1).map((_, i) => i) }
    );
    expect(res.status(), await res.text()).toBe(202);
    return `/api/imports/${(await res.json()).id}`;
  }

  async function runImport(lines: string[]): Promise<ImportJob> {
    const url = await startImport(lines);
    let job!: ImportJob;
    await expect
      .poll(
        async () => {
          job = await (await client.get(url)).json();
          return job.status;
        },
        { timeout: 30_000 }
      )
      .toMatch(/^(done|failed)$/);
    return job;
  }

  async function items(): Promise<
    { name: string; image: string | null; small: string | null; large: string | null }[]
  > {
    const res = await getPool().query(
      `SELECT name, image, image_small_thumbnail AS small, image_large_thumbnail AS large
       FROM koi_item WHERE owner_id = $1 ORDER BY id`,
      [user.id]
    );
    return res.rows;
  }

  function uploadedFiles(): string[] {
    const dir = path.join(UPLOADS_DIR, user.id);
    return fs.existsSync(dir)
      ? fs
          .readdirSync(dir)
          .map((name) => `uploads/${user.id}/${name}`)
          .sort()
      : [];
  }

  async function countedItems(): Promise<number> {
    const res = await getPool().query('SELECT cached_values FROM koi_collection WHERE id = $1', [
      collectionId,
    ]);
    const counters = (res.rows[0].cached_values?.counters ?? {}) as Record<
      string,
      { items: number }
    >;
    return Object.values(counters).reduce((sum, counter) => sum + counter.items, 0);
  }

  test('one good and one bad image give two items and one warning @api-csv-import', async () => {
    const job = await runImport([
      'name,image',
      `Good,${ALLOWED_MOCK_URL}/cover.png?token=secret`,
      `Bad,${REJECTED_MOCK_URL}/cover.png?token=secret`,
    ]);

    // The whole message is checked, so the address cannot be in it
    expect(job).toMatchObject({
      status: 'done',
      processedRows: 2,
      importedItems: 2,
      errors: [{ lines: [3], message: UNREACHABLE, warning: true }],
    });

    const [good, bad] = await items();
    expect(good).toMatchObject({ name: 'Good', large: null });
    expect(good.image).toMatch(new RegExp(`^uploads/${user.id}/[A-Za-z0-9]{20}\\.png$`));
    expect(good.small).toContain('_small.');
    expect(bad).toEqual({ name: 'Bad', image: null, small: null, large: null });
    expect(uploadedFiles()).toEqual([good.image, good.small].sort());
    expect(fs.readFileSync(path.join(UPLOADS_DIR, good.image!.replace('uploads/', '')))).toEqual(
      createTestPng(400, 400)
    );
    expect(await countedItems()).toBe(2);
  });

  test('each unusable image is explained on its own row @api-csv-import', async () => {
    const job = await runImport([
      'name,image',
      `Not an image,${ALLOWED_MOCK_URL}/fake.png`,
      `Missing,${ALLOWED_MOCK_URL}/missing.png`,
      'Other scheme,ftp://mock-images/cover.png',
      'No image,',
    ]);

    expect(job.status).toBe('done');
    expect(job.importedItems).toBe(4);
    expect(job.errors.map((error) => [error.lines, error.warning])).toEqual([
      [[2], true],
      [[3], true],
      [[4], true],
    ]);
    expect(job.errors[0].message).toContain('not a supported image');
    expect(job.errors[1].message).toContain('404');
    expect(job.errors[2].message).toContain('only http and https');
    expect(uploadedFiles()).toEqual([]);
  });

  test('imported images stay within the disk quota @api-csv-import', async ({ request }) => {
    // Enough for one image with its thumbnail, but not for two
    const quota = Math.floor(createTestPng(400, 400).length * 1.9);
    await setUp(new ApiClient(request), quota);
    const row = (name: string) => `${name},${ALLOWED_MOCK_URL}/cover.png`;

    const job = await runImport(['name,image', row('First'), row('Second')]);

    expect(job).toMatchObject({
      status: 'done',
      importedItems: 2,
      errors: [
        {
          lines: [3],
          message: 'The image was not saved: Not enough disk space available.',
          warning: true,
        },
      ],
    });
    const [first, second] = await items();
    expect(first.image).not.toBeNull();
    expect(second.image).toBeNull();
    expect(uploadedFiles()).toHaveLength(first.small ? 2 : 1);
  });

  test('a failing second batch keeps the first and removes its own files @api-csv-import', async () => {
    const lines = ['name,image'];
    for (let row = 0; row < 25; row++) {
      lines.push(`Item ${row},`);
    }
    lines[1] += `${ALLOWED_MOCK_URL}/cover.png`;
    lines[2] += `${ALLOWED_MOCK_URL}/missing.png`;
    // The second batch starts at row 20. Its image is saved before the last name turns out too long
    lines[21] += `${ALLOWED_MOCK_URL}/cover.png`;
    lines[25] = `${'x'.repeat(300)},`;

    const job = await runImport(lines);

    expect(job).toMatchObject({
      status: 'failed',
      totalRows: 25,
      processedRows: 20,
      importedItems: 20,
    });
    // The warning of the first batch is kept next to the error
    expect(job.errors).toHaveLength(2);
    expect(job.errors[0]).toMatchObject({ lines: [3], warning: true });
    expect(job.errors[1]).toMatchObject({ lines: [22, 23, 24, 25, 26], warning: false });

    const saved = await items();
    expect(saved).toHaveLength(20);
    expect(uploadedFiles()).toEqual([saved[0].image, saved[0].small].sort());
    expect(await countedItems()).toBe(20);
  });

  test('counters are right after a disabled account stops an import @api-csv-import', async () => {
    const rows = Array.from({ length: 5000 }, (_, i) => `Item ${i}`);
    const importRow = async () =>
      (
        await getPool().query(
          'SELECT status, imported_items FROM koi_import WHERE owner_id = $1',
          [user.id]
        )
      ).rows[0];

    await startImport(['name', ...rows]);
    await expect
      .poll(async () => (await importRow()).imported_items, { intervals: [50] })
      .toBeGreaterThan(0);
    await setUserEnabled(user.username, false);
    await expect.poll(async () => (await importRow()).status, { timeout: 30_000 }).toBe('failed');

    const imported = (await importRow()).imported_items;
    expect(imported).toBeLessThan(rows.length);
    expect(await countedItems()).toBe(imported);
  });

  const draftUrl = (draftId: string) => `/api/collections/${collectionId}/imports/${draftId}`;

  test('simultaneous requests import a file once @api-csv-import', async () => {
    const drafts = 10;
    for (let i = 0; i < drafts; i++) {
      const url = `${draftUrl(await upload(['name', `Item ${i}`]))}/execute`;
      const responses = await Promise.all(
        Array.from({ length: 5 }, () => client.post(url, { selectedRows: [0] }))
      );
      expect(responses.map((res) => res.status()).sort(), `draft ${i}`).toEqual([
        202, 404, 404, 404, 404,
      ]);
    }

    const jobs = async () => (await getPool().query('SELECT status FROM koi_import')).rows;
    await expect
      .poll(async () => (await jobs()).filter((job) => job.status === 'done').length)
      .toBe(drafts);
    expect(await jobs()).toHaveLength(drafts);
    expect((await items()).map((item) => item.name)).toEqual(
      Array.from({ length: drafts }, (_, i) => `Item ${i}`)
    );
  });

  test('a refused import can be corrected and started again @api-csv-import', async ({
    request,
  }) => {
    const url = draftUrl(await upload(['name,quantity', 'Dune,many']));
    const execute = (selectedRows: number[], as = client) =>
      as.post(`${url}/execute`, { selectedRows });

    await seedUser({ username: 'bob' });
    const bob = new ApiClient(request);
    await bob.authenticate('bob', user.password);
    expect((await execute([0], bob)).status()).toBe(404);

    expect((await execute([0])).status()).toBe(422);
    const draft = await (await client.get(url)).json();
    const saved = await client.put(`${url}/mapping`, { ...draft, quantityIndex: null });
    expect(saved.status(), await saved.text()).toBe(200);
    expect((await execute([])).status()).toBe(422);

    await getPool().query(
      `ALTER TABLE koi_import ADD CONSTRAINT no_imports CHECK (filename <> 'items.csv')`
    );
    try {
      expect((await execute([0])).status()).toBe(500);
    } finally {
      await getPool().query('ALTER TABLE koi_import DROP CONSTRAINT no_imports');
    }

    expect((await execute([0])).status()).toBe(202);
    await expect.poll(async () => (await items()).map((item) => item.name)).toEqual(['Dune']);
    expect((await client.get(url)).status()).toBe(404);
  });

  test('list fields are saved as the preview shows them @api-csv-import', async () => {
    const lines = [
      'name,Authors',
      'Commas,"Ann, Bób,, "',
      'Array,"[""Herbert, Frank"", ""Ann""]"',
      'Empty,',
      'Empty array,[]',
    ];
    const expected = ['["Ann","Bób"]', '["Herbert, Frank","Ann"]', null, null];
    const url = draftUrl(await upload(lines));
    const draft = await (await client.get(url)).json();
    const saved = await client.put(`${url}/mapping`, {
      ...draft,
      mapping: [{ ...draft.mapping[0], datumType: 'list' }],
    });
    expect(saved.status(), await saved.text()).toBe(200);

    const preview = await (await client.get(`${url}/preview`)).json();
    expect(preview.errors).toEqual([]);
    expect(
      preview.rows.map((row: { data: { value?: string }[] }) => row.data[0].value ?? null)
    ).toEqual(expected);

    expect((await client.post(`${url}/execute`, { selectedRows: [0, 1, 2, 3] })).status()).toBe(
      202
    );
    const values = async () =>
      (
        await getPool().query(
          `SELECT d.type, d.value FROM koi_datum d JOIN koi_item i ON i.id = d.item_id
           WHERE i.owner_id = $1 ORDER BY i.id`,
          [user.id]
        )
      ).rows;
    await expect.poll(values).toEqual(expected.map((value) => ({ type: 'list', value })));

    for (const [entry, names] of [
      ['ann', ['Array', 'Commas']],
      ['Bob', ['Commas']],
      ['herbert, frank', ['Array']],
      ['Herbert', []],
    ] as const) {
      const found = await client.post('/api/advanced-searches/execute', {
        blocks: [
          {
            filters: [
              {
                type: 'datum',
                datumLabel: 'Authors',
                datumType: 'list',
                operator: 'contains',
                value: entry,
              },
            ],
          },
        ],
      });
      expect(found.status(), await found.text()).toBe(200);
      const result = await found.json();
      expect(result.items.map((item: { name: string }) => item.name).sort(), entry).toEqual(names);
    }
  });

  test('choice lists are rejected @api-csv-import', async () => {
    const draftId = await upload(['name,Authors', 'Dune,Frank Herbert']);
    const url = `/api/collections/${collectionId}/imports/${draftId}`;
    const draft = await (await client.get(url)).json();
    const save = (datumType: string) =>
      client.put(`${url}/mapping`, {
        ...draft,
        mapping: [{ ...draft.mapping[0], datumType }],
      });

    const rejected = await save('choice-list');
    expect(rejected.status()).toBe(422);
    const [violation] = (await rejected.json()).violations;
    expect(violation.propertyPath).toBe('mapping[0].datumType');
    expect((await (await client.get(url)).json()).mapping[0].datumType).toBe('text');

    expect((await save('link')).status()).toBe(200);
  });
});
