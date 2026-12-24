import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createTestPng, createTestTextFile, createTestMp4 } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

test.describe('@api-data Data API', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('CRUD on collection & item, type validations, subresources, and multipart uploads @api-data', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    const col = await (await client.post('/api/collections', { title: 'Books' })).json();
    const item = await (
      await client.post('/api/items', {
        name: 'Dune',
        collection: `/api/collections/${col.id}`,
      })
    ).json();

    // Datum on Collection
    const colDatumRes = await client.post('/api/data', {
      collection: `/api/collections/${col.id}`,
      label: 'Genre',
      value: 'Sci-Fi',
      type: 'text',
    });
    expect(colDatumRes.status()).toBe(201);
    const colDatum = await colDatumRes.json();
    expect(colDatum.collection).toBe(`/api/collections/${col.id}`);

    // Datum on Item (text, rating, price)
    const itemDatumRes = await client.post('/api/data', {
      item: `/api/items/${item.id}`,
      label: 'Author',
      value: 'Frank Herbert',
      type: 'text',
    });
    expect(itemDatumRes.status()).toBe(201);
    const itemDatum = await itemDatumRes.json();

    const ratingRes = await client.post('/api/data', {
      item: `/api/items/${item.id}`,
      label: 'Rating',
      value: '9',
      type: 'rating',
    });
    expect(ratingRes.status()).toBe(201);

    const priceRes = await client.post('/api/data', {
      item: `/api/items/${item.id}`,
      label: 'Price',
      value: '19.99',
      currency: 'EUR',
      type: 'price',
    });
    expect(priceRes.status()).toBe(201);

    // Validation error: both collection & item -> 422 with unprefixed violations
    const bothErr = await client.post('/api/data', {
      collection: `/api/collections/${col.id}`,
      item: `/api/items/${item.id}`,
      label: 'Bad',
      value: 'x',
      type: 'text',
    });
    expect(bothErr.status()).toBe(422);
    const errBody = await bothErr.json();
    expect(Array.isArray(errBody.violations)).toBe(true);

    // Validation error: invalid rating
    const badRating = await client.post('/api/data', {
      item: `/api/items/${item.id}`,
      label: 'Bad Rating',
      value: '99',
      type: 'rating',
    });
    expect(badRating.status()).toBe(422);

    // Subresources
    expect((await (await client.get(`/api/collections/${col.id}/data`)).json()).totalItems).toBe(1);
    expect((await (await client.get(`/api/items/${item.id}/data`)).json()).totalItems).toBe(3);
    expect((await (await client.get(`/api/data/${colDatum.id}/collection`)).json()).id).toBe(
      col.id
    );
    expect((await (await client.get(`/api/data/${itemDatum.id}/item`)).json()).id).toBe(item.id);

    // Multipart uploads: fileImage, fileFile, fileVideo
    const imgDatum = await (
      await client.post('/api/data', {
        item: `/api/items/${item.id}`,
        label: 'Extra Photo',
        type: 'image',
      })
    ).json();
    const imgUp = await client.uploadMultipart(
      `/api/data/${imgDatum.id}/image`,
      'fileImage',
      'extra.png',
      'image/png',
      createTestPng(400, 400)
    );
    expect(imgUp.status()).toBe(201);
    expect((await imgUp.json()).image).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    const fileDatum = await (
      await client.post('/api/data', {
        item: `/api/items/${item.id}`,
        label: 'Manual',
        type: 'file',
      })
    ).json();
    const fileUp = await client.uploadMultipart(
      `/api/data/${fileDatum.id}/file`,
      'fileFile',
      'manual.txt',
      'text/plain',
      createTestTextFile()
    );
    expect(fileUp.status()).toBe(201);
    const fileBody = await fileUp.json();
    expect(fileBody.file).toMatch(/^uploads\/[0-9a-f-]{36}\//);
    expect(fileBody.originalFilename).toBe('manual.txt');

    const vidDatum = await (
      await client.post('/api/data', {
        item: `/api/items/${item.id}`,
        label: 'Clip',
        type: 'video',
      })
    ).json();
    const vidUp = await client.uploadMultipart(
      `/api/data/${vidDatum.id}/video`,
      'fileVideo',
      'clip.mp4',
      'video/mp4',
      createTestMp4()
    );
    expect(vidUp.status()).toBe(201);
    expect((await vidUp.json()).video).toMatch(/^uploads\/[0-9a-f-]{36}\//);

    // PATCH & DELETE
    const patchRes = await client.patch(`/api/data/${itemDatum.id}`, { value: 'F. Herbert' });
    expect(patchRes.status()).toBe(200);
    expect((await patchRes.json()).value).toBe('F. Herbert');
    expect((await client.delete(`/api/data/${itemDatum.id}`)).status()).toBe(204);
  });
});

test.describe('@api-templates @api-choice-lists Templates, Fields & Choice Lists API', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('Templates, Fields, default collection template & ChoiceLists CRUD @api-templates @api-choice-lists', async ({
    request,
  }) => {
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);

    // ChoiceList CRUD
    const clRes = await client.post('/api/choice_lists', {
      name: 'Condition',
      choices: ['Mint', 'Good', 'Fair'],
    });
    expect(clRes.status()).toBe(201);
    const cl = await clRes.json();
    expect(cl.choices).toEqual(['Mint', 'Good', 'Fair']);

    const clPatch = await client.patch(`/api/choice_lists/${cl.id}`, {
      choices: ['Mint', 'Near Mint', 'Good'],
    });
    expect(clPatch.status()).toBe(200);
    expect((await clPatch.json()).choices).toEqual(['Mint', 'Near Mint', 'Good']);

    // Template CRUD
    const tplRes = await client.post('/api/templates', { name: 'Book Template' });
    expect(tplRes.status()).toBe(201);
    const tpl = await tplRes.json();

    // Field CRUD
    const fieldRes = await client.post('/api/fields', {
      name: 'ISBN',
      type: 'text',
      position: 0,
      template: `/api/templates/${tpl.id}`,
      visibility: 'public',
    });
    expect(fieldRes.status()).toBe(201);
    const field = await fieldRes.json();

    // Subresources: /templates/{id}/fields & /fields/{id}/template
    const tplFields = await client.get(`/api/templates/${tpl.id}/fields`);
    expect(tplFields.status()).toBe(200);
    expect((await tplFields.json()).totalItems).toBe(1);

    const fieldTpl = await client.get(`/api/fields/${field.id}/template`);
    expect(fieldTpl.status()).toBe(200);
    expect((await fieldTpl.json()).id).toBe(tpl.id);

    // Link Collection.itemsDefaultTemplate & fetch subresource
    const col = await (
      await client.post('/api/collections', {
        title: 'Library',
        itemsDefaultTemplate: `/api/templates/${tpl.id}`,
      })
    ).json();
    const defTpl = await client.get(`/api/collections/${col.id}/items_default_template`);
    expect(defTpl.status()).toBe(200);
    expect((await defTpl.json()).id).toBe(tpl.id);

    // Cleanup
    expect((await client.delete(`/api/fields/${field.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/templates/${tpl.id}`)).status()).toBe(204);
    expect((await client.delete(`/api/choice_lists/${cl.id}`)).status()).toBe(204);
  });
});
