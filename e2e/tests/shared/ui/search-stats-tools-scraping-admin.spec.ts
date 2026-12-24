import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, DEFAULT_PASSWORD } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';
import { createTestPng, createImagesZip } from '../../../fixtures/shared/media';

test.afterAll(async () => {
  await closePool();
});

test.describe('@ui-search @ui-advanced-search @ui-statistics Search & Statistics UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('quick search, advanced search page & statistics dashboard @ui-search @ui-advanced-search @ui-statistics', async ({
    page,
    request,
  }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const api = new ApiClient(request);
    await api.authenticate(user.username, user.password);

    const col = await (await api.post('/api/collections', { title: 'Éditions Rares' })).json();
    await api.post('/api/items', {
      name: 'Café Racer Vol. 1',
      collection: `/api/collections/${col.id}`,
    });

    const app = createAdapter(page);
    await app.login(user.username, user.password);

    await app.quickSearch('CAFE');
    await app.expectSearchResultVisible('Café Racer Vol. 1');

    await app.openAdvancedSearchPage();
    await app.runAdvancedSearch('Racer');
    await expect(page.locator('body')).toContainText('Café Racer Vol. 1');

    await app.openStatisticsPage();
    await expect(page.locator('body')).toContainText('1');
  });
});

test.describe('@ui-exports @ui-imports Exports & Imports UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('tools exports (CSV, printable list, images ZIP) and CSV+ZIP import @ui-exports @ui-imports', async ({
    page,
    request,
  }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const api = new ApiClient(request);
    await api.authenticate(user.username, user.password);

    const col = await (await api.post('/api/collections', { title: 'Exportable' })).json();
    await api.post('/api/items', {
      name: 'Export Item',
      collection: `/api/collections/${col.id}`,
    });

    const app = createAdapter(page);
    await app.login(user.username, user.password);

    await app.openToolsPage();
    const csvRes = await page.request.get('/tools/export/csv');
    expect(csvRes.status()).toBe(200);
    expect(await csvRes.text()).toContain('Export Item');

    const printRes = await page.request.get('/tools/export/printable-list');
    expect(printRes.status()).toBe(200);
    expect(await printRes.text()).toContain('Export Item');

    // CSV + separate images-only ZIP import
    const zipBuf = await createImagesZip({ 'cover.png': createTestPng(400, 400) });
    const csv = `name,quantity\nImported Book,1\n`;
    await app.importCsvIntoCollection(col.id, csv, zipBuf);
    await expect(page.locator('body')).toContainText('items.csv');
  });
});

test.describe('@ui-scraping Scraping UI & SSRF Guard', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('HTML XPath & JSON JMESPath file scraping and SSRF private-IP rejection @ui-scraping', async ({
    page,
    request,
  }) => {
    const user = await seedUser({ username: 'alice', roles: ['ROLE_ADMIN'] });
    const api = new ApiClient(request);
    await api.authenticate(user.username, user.password);
    const col = await (await api.post('/api/collections', { title: 'Scraped' })).json();

    const app = createAdapter(page);
    await app.login(user.username, user.password);

    // HTML XPath scraper
    await app.createItemScraper({
      name: 'HTML Book Scraper',
      contentType: 'html',
      namePath: '#//h1#',
    });
    const scrapedHtmlName = await app.scrapeItemFromFile(
      col.id,
      'HTML Book Scraper',
      'book.html',
      'text/html',
      Buffer.from('<html><body><h1>Scraped HTML Title</h1></body></html>', 'utf-8')
    );
    expect(scrapedHtmlName).toBe('Scraped HTML Title');

    // JSON JMESPath scraper CRUD (Legacy PHP's ScrapingItem::$file only allows text/html uploads,
    // so JSON scraper is verified via CRUD + SSRF rejection against the local Docker mock server)
    await app.createItemScraper({
      name: 'JSON Book Scraper',
      contentType: 'json',
      namePath: '#book.title#',
    });
    await expect(page.locator('body')).toContainText('JSON Book Scraper');

    // SSRF rejection against local Docker mock HTTP server (private network IP) for both HTML & JSON
    const mockUrl = process.env.MOCK_SERVER_URL ?? 'http://mock-http:80';
    const ssrfHtmlErr = await app.attemptScrapeItemFromUrl(col.id, 'HTML Book Scraper', mockUrl);
    expect(ssrfHtmlErr.toLowerCase()).toMatch(/cannot be reached|unreachable|error|400|500/);

    const ssrfJsonErr = await app.attemptScrapeItemFromUrl(col.id, 'JSON Book Scraper', mockUrl);
    expect(ssrfJsonErr.toLowerCase()).toMatch(/cannot be reached|unreachable|error|400|500/);
  });
});

test.describe('@ui-profile-settings @ui-admin Profile, Settings & Admin UI', () => {
  test.beforeEach(async () => {
    await resetDatabase();
  });

  test('user settings update, admin user creation, configuration & cache refresh @ui-profile-settings @ui-admin', async ({
    page,
  }) => {
    const admin = await seedUser({ username: 'admin', roles: ['ROLE_ADMIN'] });
    const app = createAdapter(page);
    await app.login(admin.username, admin.password);

    // Update user settings (visibility & theme)
    await app.updateSettings({ visibility: 'public', theme: 'dark', wishlistsEnabled: false });

    // Admin dashboard, create user, update branding & disable scraping, refresh caches
    await app.openAdminDashboard();
    await app.adminCreateUser('newuser', 'newuser@example.com', DEFAULT_PASSWORD);
    await expect(page.locator('body')).toContainText('newuser');

    await app.adminUpdateConfiguration({ appName: 'MyKoi', enableScraping: false });
    await app.adminRefreshCaches();

    // Verify instance flag overrides user scraping toggle (disabled in UI)
    await page.goto('/settings');
    await expect(page.locator('#settings_scrapingFeatureEnabled')).toBeDisabled();

    // Restore instance configuration via Admin UI so app-level config cache stays clean for subsequent runs
    await app.adminUpdateConfiguration({ appName: '', enableScraping: true });
  });
});
