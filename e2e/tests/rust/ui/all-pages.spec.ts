import { test, expect, Page, BrowserContext } from '@playwright/test';
import {
  resetDatabase,
  seedInventory,
  seedUser,
  uuidv7,
  closePool,
  getPool,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

const LONG_NAME = 'Complete recordings of the harbour street ensemble, volume three: rarities';
const LONG_WORD = 'Donaudampfschifffahrtselektrizitaetenhauptbetriebswerkbauunterbeamtengesellschaft';
const PHONE = { width: 360, height: 740 };
const TABS = 5;

// The address of every page as in crates/web/src/router.rs, the entry for its `:id`, and its title.
// scripts/test_check.py fails when one is missing.
const OWN_PAGES: [route: string, entry: string, title: string][] = [
  ['/', '', 'Collections'],
  ['/login', '', 'Collections'],
  ['/collections', '', 'Collections'],
  ['/collections/add', '', 'Add collection'],
  ['/collections/:id', 'collection', LONG_NAME],
  ['/collections/:id/edit', 'collection', 'Edit collection'],
  ['/collections/:id/batch-tagging', 'collection', 'Tag all items'],
  ['/collections/:id/import', 'collection', `Import into ${LONG_NAME}`],
  ['/collections/:id/import/:draft_id/mapping', 'collection', `Import into ${LONG_NAME}`],
  ['/collections/:id/import/:draft_id/preview', 'collection', `Import into ${LONG_NAME}`],
  ['/collections/:id/items/add', 'collection', 'Add item'],
  ['/items/:id', 'item', LONG_WORD],
  ['/items/:id/edit', 'item', 'Edit item'],
  ['/tags', '', 'Tags'],
  ['/tags/add', '', 'Add tag'],
  ['/tags/:id', 'tag', LONG_WORD],
  ['/tags/:id/edit', 'tag', 'Edit tag'],
  ['/tag-categories', '', 'Tag categories'],
  ['/tag-categories/add', '', 'Add category'],
  ['/tag-categories/:id/edit', 'category', 'Edit category'],
  ['/templates', '', 'Templates'],
  ['/templates/add', '', 'Add template'],
  ['/templates/:id/edit', 'template', 'Edit template'],
  ['/choice-lists', '', 'Choice lists'],
  ['/choice-lists/add', '', 'Add choice list'],
  ['/choice-lists/:id/edit', 'choiceList', 'Edit choice list'],
  ['/signatures', '', 'Signatures'],
  ['/wishlists', '', 'Wishlists'],
  ['/wishlists/add', '', 'Add wishlist'],
  ['/wishlists/:id', 'wishlist', LONG_NAME],
  ['/wishlists/:id/edit', 'wishlist', 'Edit wishlist'],
  ['/wishlists/:id/wishes/add', 'wishlist', 'Add wish'],
  ['/wishes/:id/edit', 'wish', 'Edit wish'],
  ['/albums', '', 'Albums'],
  ['/albums/add', '', 'Add album'],
  ['/albums/:id', 'album', LONG_NAME],
  ['/albums/:id/edit', 'album', 'Edit album'],
  ['/albums/:id/photos/add', 'album', 'Add photo'],
  ['/photos/:id/edit', 'photo', 'Edit photo'],
  ['/loans', '', 'Loans'],
  ['/items/:id/loan', 'item', `Lend ${LONG_WORD}`],
  ['/inventories', '', 'Inventories'],
  ['/inventories/add', '', 'Start inventory'],
  ['/inventories/:id', 'inventory', LONG_NAME],
  ['/history', '', 'History'],
  ['/search', '', 'Search'],
  ['/advanced-item-search', '', 'Advanced search'],
  ['/advanced-item-search/:id', 'search', 'Advanced search'],
  ['/statistics', '', 'Statistics'],
  ['/more', '', 'More'],
  ['/tools', '', 'Import and export'],
  ['/tools/printable-list', '', 'List for printing'],
  ['/tools/github-pages', '', 'Website in a git repository'],
  ['/imports', '', 'Imports'],
  ['/scrapers', '', 'Scrapers'],
  ['/scrapers/add', '', 'Add scraper'],
  ['/scrapers/:id/edit', 'scraper', 'Edit scraper'],
  ['/profile', '', 'Profile'],
  ['/settings', '', 'Settings'],
  ['/admin', '', 'Administration'],
  ['/admin/users', '', 'Users'],
  ['/admin/users/add', '', 'Add user'],
  ['/admin/users/:id/edit', 'user', 'Edit user'],
  ['/admin/configuration', '', 'Configuration'],
  ['/admin/errors', '', 'Errors'],
  ['/admin/errors/:id', 'error', 'Error details'],
  ['/404', '', 'Collections'],
];
const PUBLIC_PAGES: [route: string, entry: string, title: string][] = [
  ['/user/:username', '', 'Collections of alice'],
  ['/user/:username/collections', '', 'Collections of alice'],
  ['/user/:username/collections/:id', 'collection', LONG_NAME],
  ['/user/:username/collections/:id/items', 'collection', 'Items'],
  ['/user/:username/items/:id', 'item', LONG_WORD],
  ['/user/:username/tags', '', 'Tags'],
  ['/user/:username/tags/:id', 'tag', LONG_WORD],
  ['/user/:username/tags/:tag_id/items/:item_id', '', LONG_WORD],
  ['/user/:username/wishlists', '', 'Wishlists'],
  ['/user/:username/wishlists/:id', 'wishlist', LONG_NAME],
  ['/user/:username/albums', '', 'Albums'],
  ['/user/:username/albums/:id', 'album', LONG_NAME],
  ['/user/:username/signatures', '', 'Signatures'],
  ['/user/:username/search', '', 'Search'],
  ['/user/:username/statistics', '', 'Statistics'],
];

const ROLES = [
  'button',
  'checkbox',
  'combobox',
  'dialog',
  'heading',
  'img',
  'link',
  'navigation',
  'progressbar',
  'radio',
  'searchbox',
  'spinbutton',
  'textbox',
] as const;

/** What is wrong with the page: too wide for the phone, no single title, or something without a name. */
async function findProblems(page: Page): Promise<string[]> {
  const problems = await page.evaluate(() => {
    const found = [];
    const width = document.documentElement.scrollWidth;
    if (width > window.innerWidth) found.push(`${width} px wide`);
    const titles = document.querySelectorAll('h1').length;
    if (titles !== 1) found.push(`${titles} titles`);
    // Playwright knows no role for these
    for (const input of document.querySelectorAll<HTMLInputElement>(
      'input:is([type=file], [type=date], [type=color], [type=password])'
    )) {
      const names = [...(input.labels ?? [])].map((label) => label.textContent);
      if (!names.join('').trim() && !input.ariaLabel) found.push(`no name: ${input.outerHTML}`);
    }
    for (const element of document.querySelectorAll('[aria-describedby], [aria-labelledby]')) {
      // Closed dialogs are empty
      if (!element.checkVisibility()) continue;
      const ids = `${element.getAttribute('aria-describedby') ?? ''} ${element.getAttribute('aria-labelledby') ?? ''}`;
      for (const id of ids.split(' ').filter(Boolean)) {
        if (!document.getElementById(id)) found.push(`no element with the id ${id}`);
      }
    }
    return found;
  });
  const unnamed = await Promise.all(
    ROLES.map((role) =>
      page.getByRole(role, { name: /^\s*$/ }).evaluateAll((all) => all.map((e) => e.outerHTML.slice(0, 200)))
    )
  );
  return problems.concat(unnamed.flat().map((html) => `no name: ${html}`));
}

// These use the pages of the web app of koillection-rs.
test.describe('@ui-all-pages Every page on a phone', () => {
  let entries: Record<string, string>;

  test.beforeEach(async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public', roles: ['ROLE_ADMIN'] });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const create = async (path: string, data: Record<string, unknown>): Promise<string> => {
      const res = await client.post(path, { visibility: 'public', ...data });
      expect(res.status(), await res.text()).toBe(201);
      return (await res.json()).id;
    };

    const category = await create('/api/tag_categories', { label: LONG_WORD, color: '#3366ff' });
    const tag = await create('/api/tags', {
      label: LONG_WORD,
      description: LONG_NAME,
      category: `/api/tag_categories/${category}`,
    });
    const choiceList = await create('/api/choice_lists', { name: LONG_WORD, choices: [LONG_NAME] });
    const template = await create('/api/templates', { name: LONG_WORD });
    const collection = await create('/api/collections', { title: LONG_NAME });
    const parent = `/api/collections/${collection}`;
    await create('/api/collections', { title: LONG_WORD, parent });
    const tags = [`/api/tags/${tag}`];
    const item = await create('/api/items', { name: LONG_WORD, collection: parent, tags });
    const fields = [
      ['text', LONG_WORD, LONG_WORD],
      ['link', 'Shop', `https://shop.example.test/${LONG_WORD}`],
      ['price', 'Paid', '1234567.50', { currency: 'EUR' }],
      ['rating', 'Rating', '7'],
      ['date', 'Bought', '2026-01-15'],
      ['checkbox', 'Signed', '1'],
      ['choice-list', 'Grade', `["${LONG_NAME}"]`, { choiceList: `/api/choice_lists/${choiceList}` }],
    ] as const;
    for (const [position, [type, label, value, more]] of fields.entries()) {
      await create('/api/data', { item: `/api/items/${item}`, type, label, value, position, ...more });
    }
    const wishlist = await create('/api/wishlists', { name: LONG_NAME });
    const wish = await create('/api/wishes', {
      name: LONG_WORD,
      wishlist: `/api/wishlists/${wishlist}`,
      comment: LONG_WORD,
      url: `https://shop.example.test/${LONG_WORD}`,
    });
    const album = await create('/api/albums', { title: LONG_NAME });
    const photo = await create('/api/photos', { title: LONG_WORD, album: `/api/albums/${album}` });
    const lent = { item: `/api/items/${item}`, lentTo: LONG_WORD, lentAt: '2026-01-15T10:00:00+00:00' };
    expect((await client.post('/api/loans', lent)).ok()).toBe(true);
    const scraper = await create('/api/scrapers', {
      name: LONG_WORD,
      type: 'item',
      contentType: 'html',
      dataPaths: [{ name: LONG_WORD, type: 'text', path: '#//h1#', position: 0 }],
    });
    const search = await create('/api/advanced-searches', {
      name: LONG_WORD,
      blocks: [{ filters: [{ type: 'name', operator: 'contains', value: '' }] }],
    });
    const inventory = await seedInventory(alice.id, LONG_NAME, [
      { id: collection, title: LONG_NAME, items: [{ id: item, name: LONG_WORD, checked: false }], children: [] },
    ]);
    const error = uuidv7();
    await getPool().query(
      `INSERT INTO koi_error (id, message, level, level_name, trace, count, last_occurrence_at, created_at)
       VALUES ($1, $2, 400, 'ERROR', '[]', 1, now(), now())`,
      [error, LONG_WORD]
    );
    const upload = await client.uploadMultipart(
      `/api/collections/${collection}/imports/upload`,
      'file',
      'items.csv',
      'text/csv',
      Buffer.from(`name,${LONG_WORD}\n${LONG_WORD},${LONG_NAME}`)
    );
    expect(upload.status(), await upload.text()).toBe(201);
    const draft = (await upload.json()).id;
    entries = {
      album, category, choiceList, collection, draft, error, inventory, item, photo, scraper, search,
      tag, template, user: alice.id, wish, wishlist,
    };
    await page.setViewportSize(PHONE);
  });

  /** Opens the pages in several tabs, because there are many. */
  async function check(context: BrowserContext, pages: typeof OWN_PAGES) {
    const left = [...pages];
    const problems: string[] = [];
    const visit = async () => {
      const page = await context.newPage();
      await page.setViewportSize(PHONE);
      for (let next = left.shift(); next; next = left.shift()) {
        const [route, entry, title] = next;
        const path = route
          .replace(':username', 'alice')
          .replace(':draft_id', entries.draft)
          .replace(':tag_id', entries.tag)
          .replace(':item_id', entries.item)
          .replace(':id', entries[entry]);
        await page.goto(path);
        await expect(page.locator('h1'), route).toHaveText(title);
        await expect(page.locator('.sk, .loading-screen'), route).toHaveCount(0);
        for (const problem of await findProblems(page)) problems.push(`${route}: ${problem}`);
      }
      await page.close();
    };
    await Promise.all(Array.from({ length: TABS }, visit));
    expect(problems).toEqual([]);
  }

  const half = Math.ceil(OWN_PAGES.length / 2);
  for (const [part, pages] of [OWN_PAGES.slice(0, half), OWN_PAGES.slice(half)].entries()) {
    test(`own pages fit and name their controls, part ${part + 1} @ui-all-pages`, async ({ page, context }) => {
      const app = createAdapter(page);
      await app.login('alice', 'Password123!');
      await app.expectLoggedIn();
      await check(context, pages);
    });
  }

  test('public pages fit and name their controls @ui-all-pages', async ({ page, context }) => {
    await check(context, PUBLIC_PAGES);
    await page.goto('/login');
    await expect(page.locator('h1')).toHaveText('Sign in');
    expect(await findProblems(page)).toEqual([]);
  });
});

test('the first page of a new instance fits and names its controls @ui-all-pages', async ({ page }) => {
  await resetDatabase();
  await page.goto('/first-connection');
  await expect(page.locator('h1')).toHaveText('Create the first account');
  expect(await findProblems(page)).toEqual([]);
});
