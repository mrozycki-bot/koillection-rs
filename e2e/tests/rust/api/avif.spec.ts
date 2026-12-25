import fs from 'fs';
import path from 'path';
import JSZip from 'jszip';
import { test, expect } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setConfiguration,
  getPool,
  closePool,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng } from '../../../fixtures/shared/media';
import { avifSize, createTestAvif } from '../../../fixtures/rust/avif';
import { ALLOWED_MOCK_URL, serveMockFile } from '../../../fixtures/rust/mock-server';

const UPLOADS_DIR = process.env.UPLOADS_DIR ?? '/uploads';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP has no import API and no JSON API for scraping.
test.describe('@api-avif AVIF images', () => {
  const avif = createTestAvif();
  const damaged = avif.subarray(0, 700);
  let client: ApiClient;
  let token: string;
  let collection: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    client = new ApiClient(request);
    token = await client.authenticate(user.username, user.password);
    collection = await create('/api/collections', { title: 'Books' });
  });

  async function create(url: string, data: object): Promise<string> {
    const res = await client.post(url, data);
    expect(res.status(), await res.text()).toBe(201);
    return `${url}/${(await res.json()).id}`;
  }

  const upload = (iri: string, image: Buffer, type = 'avif') =>
    client.uploadMultipart(`${iri}/image`, 'file', `cover.${type}`, `image/${type}`, image);

  const read = (file: string) =>
    fs.readFileSync(path.join(UPLOADS_DIR, file.replace('uploads/', '')));

  async function storedImages(name: string) {
    const { rows } = await getPool().query(
      `SELECT image, image_small_thumbnail AS small, image_large_thumbnail AS large
       FROM koi_item WHERE name = $1`,
      [name]
    );
    expect(rows).toHaveLength(1);
    return rows[0];
  }

  function expectAvifThumbnails(images: { small: string; large: string }): void {
    for (const [file, size] of [
      [images.small, [300, 240]],
      [images.large, [600, 480]],
    ] as const) {
      expect(file).toMatch(/\.avif$/);
      expect(avifSize(read(file))).toEqual(size);
    }
  }

  test('uploads get thumbnails, and covers are AVIF @api-avif', async () => {
    const item = await create('/api/items', { name: 'Dune', collection });
    const res = await upload(item, avif);
    expect(res.status(), await res.text()).toBe(201);
    const images = await storedImages('Dune');
    expect(read(images.image).equals(avif)).toBe(true);
    expectAvifThumbnails(images);
    const served = await client.get(`/${images.small}`, '*/*');
    expect(served.headers()['content-type']).toBe('image/avif');

    expect((await upload(collection, avif)).status()).toBe(201);
    const cover = (await (await client.get(collection)).json()).image;
    expect(cover).toMatch(/\.avif$/);
    expect(avifSize(read(cover))).toEqual([200, 200]);
  });

  test('thumbnails of other images are AVIF if configured @api-avif', async () => {
    await setConfiguration('thumbnails-format', 'avif');
    const item = await create('/api/items', { name: 'Dune', collection });
    expect((await upload(item, createTestPng(700, 560), 'png')).status()).toBe(201);
    expectAvifThumbnails(await storedImages('Dune'));
  });

  test('a damaged image is refused with a clear message @api-avif', async () => {
    const item = await create('/api/items', { name: 'Dune', collection });
    for (const iri of [item, collection]) {
      const res = await upload(iri, damaged);
      expect(res.status()).toBe(422);
      expect(await res.text()).toContain('Invalid or unsupported image file.');
    }
    expect((await storedImages('Dune')).image).toBeNull();
  });

  test('imports from a ZIP file and from an address work @api-avif', async ({ request }) => {
    serveMockFile('cover.avif', avif);
    const zip = new JSZip();
    zip.file('good.avif', avif);
    zip.file('damaged.avif', damaged);
    const csv = [
      'name,image',
      'From ZIP,good.avif',
      `From address,${ALLOWED_MOCK_URL}/cover.avif`,
      'Damaged,damaged.avif',
    ];
    const draft = await request.post(`${collection}/imports/upload`, {
      headers: { Authorization: `Bearer ${token}` },
      multipart: {
        file: { name: 'items.csv', mimeType: 'text/csv', buffer: Buffer.from(csv.join('\n')) },
        archive: {
          name: 'images.zip',
          mimeType: 'application/zip',
          buffer: await zip.generateAsync({ type: 'nodebuffer' }),
        },
      },
    });
    expect(draft.status(), await draft.text()).toBe(201);
    const started = await client.post(
      `${collection}/imports/${(await draft.json()).id}/execute`,
      { selectedRows: [0, 1, 2] }
    );
    expect(started.status(), await started.text()).toBe(202);
    const url = `/api/imports/${(await started.json()).id}`;
    const job = async () => (await client.get(url)).json();
    await expect.poll(async () => (await job()).status, { timeout: 30_000 }).toBe('done');

    for (const name of ['From ZIP', 'From address']) {
      const images = await storedImages(name);
      expect(images.image, JSON.stringify(await job())).toMatch(/\.avif$/);
      expectAvifThumbnails(images);
    }
    expect((await storedImages('Damaged')).image).toBeNull();
    expect((await job()).errors).toEqual([
      expect.objectContaining({ lines: [4], message: expect.stringMatching(/image/i) }),
    ]);
  });

  test('scraping downloads the image @api-avif', async () => {
    serveMockFile('cover.avif', avif);
    serveMockFile('avif-book.html', Buffer.from('<h1>Dune</h1><img src="cover.avif">'));
    const scraper = await create('/api/scrapers', {
      name: 'Shop',
      type: 'item',
      contentType: 'html',
      namePath: '#//h1#',
      imagePath: '#//img/@src#',
      dataPaths: [],
    });
    const res = await client.post(`${scraper}/scrape`, {
      url: `${ALLOWED_MOCK_URL}/avif-book.html`,
      downloadImage: true,
    });
    expect(res.status(), await res.text()).toBe(200);
    const result = await res.json();
    expect(result.warnings).toEqual([]);
    expect(result.imageDataUrl).toBe(`data:image/avif;base64,${avif.toString('base64')}`);
  });
});
