import { expect, Page } from '@playwright/test';
import { AppAdapter } from './adapter';

export class YewSpaAdapter implements AppAdapter {
  constructor(public readonly page: Page) {}

  // --- Auth (Stage 2) ---

  async completeFirstConnection(username: string, email: string, password: string): Promise<void> {
    await this.page.goto('/');
    await expect(this.page).toHaveURL(/\/first-connection/);
    await this.page.getByTestId('fc-username').fill(username);
    await this.page.getByTestId('fc-email').fill(email);
    await this.page.getByTestId('fc-password').fill(password);
    await this.page.getByTestId('fc-password-confirm').fill(password);
    await this.page.getByTestId('fc-submit').click();
    await expect(this.page).toHaveURL(/\/collections/);
  }

  async login(login: string, password: string): Promise<void> {
    await this.page.goto('/login');
    await this.page.getByTestId('login-identifier').fill(login);
    await this.page.getByTestId('login-password').fill(password);
    await this.page.getByTestId('login-submit').click();
    await expect(
      this.page.getByTestId('app-shell').or(this.page.getByTestId('login-error'))
    ).toBeVisible();
  }

  async logout(): Promise<void> {
    await this.page.getByTestId('account-menu').click();
    await this.page.getByTestId('logout-button').click();
    await expect(this.page).toHaveURL(/\/login/);
  }

  async expectOnLoginPage(): Promise<void> {
    await expect(this.page.getByTestId('login-form')).toBeVisible();
  }

  async expectLoginError(): Promise<void> {
    await expect(this.page.getByTestId('login-error')).toBeVisible();
  }

  async expectLoggedIn(): Promise<void> {
    await expect(this.page).toHaveURL(/\/collections/);
    await expect(this.page.getByTestId('app-shell')).toBeVisible();
  }

  // --- Collections & Items (Stage 3) ---

  async createCollection(opts: {
    title: string;
    parentId?: string;
    visibility?: 'public' | 'internal' | 'private';
    displayMode?: 'grid' | 'list';
  }): Promise<string> {
    await this.page.goto('/collections/add');
    await expect(this.page.getByTestId('collection-form')).toBeVisible();
    await this.page.getByTestId('collection-title-input').fill(opts.title);

    if (opts.parentId) {
      const parentSelect = this.page.getByTestId('collection-parent-select');
      await expect(parentSelect.locator(`option[value="${opts.parentId}"]`)).toBeAttached();
      await parentSelect.selectOption(opts.parentId);
    }
    if (opts.visibility) {
      await this.page.getByTestId('collection-visibility-select').selectOption(opts.visibility);
    }
    if (opts.displayMode) {
      await this.page.getByTestId('collection-display-mode-select').selectOption(opts.displayMode);
    }

    await this.page.getByTestId('collection-submit').click();
    await expect(this.page).toHaveURL(/\/collections\/[0-9a-f-]{36}/);
    const match = this.page.url().match(/\/collections\/([0-9a-f-]{36})/);
    if (!match) {
      throw new Error(`Could not extract collection ID from URL: ${this.page.url()}`);
    }
    return match[1];
  }

  async openCollection(id: string): Promise<void> {
    await this.page.goto(`/collections/${id}`);
    await expect(this.page.getByTestId('collection-detail')).toBeVisible();
    await expect(this.page.getByTestId('collection-title')).toBeVisible();
  }

  async createItem(opts: {
    collectionId: string;
    name: string;
    quantity?: number;
    description?: string;
    visibility?: 'public' | 'internal' | 'private';
  }): Promise<string> {
    await this.page.goto(`/collections/${opts.collectionId}/items/add`);
    await expect(this.page.getByTestId('item-form')).toBeVisible();
    await this.page.getByTestId('item-name-input').fill(opts.name);

    if (opts.quantity !== undefined) {
      await this.page.getByTestId('item-quantity-input').fill(String(opts.quantity));
    }
    if (opts.description !== undefined) {
      await this.page.getByTestId('item-description-input').fill(opts.description);
    }
    if (opts.visibility) {
      await this.page.getByTestId('item-visibility-select').selectOption(opts.visibility);
    }

    await this.page.getByTestId('item-submit').click();
    await expect(this.page).toHaveURL(/\/items\/[0-9a-f-]{36}/);
    const match = this.page.url().match(/\/items\/([0-9a-f-]{36})/);
    if (!match) {
      throw new Error(`Could not extract item ID from URL: ${this.page.url()}`);
    }
    return match[1];
  }

  async openItem(id: string): Promise<void> {
    await this.page.goto(`/items/${id}`);
    await expect(this.page.getByTestId('item-detail')).toBeVisible();
    await expect(this.page.getByTestId('item-name')).toBeVisible();
  }

  async expectCollectionItemVisible(name: string): Promise<void> {
    await expect(this.page.getByTestId('collection-detail')).toContainText(name);
  }

  // --- Stage 4: Metadata, Templates, Choice Lists & Signatures ---

  async createChoiceList(name: string, choices: string[]): Promise<void> {
    await this.page.goto('/choice-lists/add');
    await expect(this.page.getByTestId('choice-list-form')).toBeVisible();
    await this.page.getByTestId('choice-list-name-input').fill(name);

    for (let i = 0; i < choices.length; i++) {
      if (i > 0) {
        await this.page.getByTestId('add-choice-btn').click();
      }
      await this.page.getByTestId(`choice-input-${i}`).fill(choices[i]);
    }

    await this.page.getByTestId('choice-list-submit').click();
    await expect(this.page).toHaveURL(/\/choice-lists$/);
    await expect(this.page.getByTestId('choice-lists-page')).toBeVisible();
  }

  async createTemplate(name: string, fieldName: string): Promise<void> {
    await this.page.goto('/templates/add');
    await expect(this.page.getByTestId('template-form')).toBeVisible();
    await this.page.getByTestId('template-name-input').fill(name);
    await this.page.getByTestId('add-field-btn').click();
    await this.page.getByTestId('field-name-input-0').fill(fieldName);
    await this.page.getByTestId('template-submit').click();
    await expect(this.page).toHaveURL(/\/templates$/);
    await expect(this.page.getByTestId('templates-page')).toBeVisible();
  }

  async openSignaturesPage(): Promise<void> {
    await this.page.goto('/signatures');
    await expect(this.page.getByTestId('signatures-page')).toBeVisible();
  }

  async expectSignatureVisible(itemName: string): Promise<void> {
    await expect(this.page.getByTestId('signatures-page')).toContainText(itemName);
  }

  // --- Stage 5: Tags, Tag Categories & Batch Tagging ---

  async createTagCategory(label: string, colorHexWithHash = '#3366ff'): Promise<void> {
    await this.page.goto('/tag-categories/add');
    await expect(this.page.getByTestId('tag-category-form')).toBeVisible();
    await this.page.getByTestId('tag-category-label-input').fill(label);
    await this.page.getByTestId('tag-category-color-input').fill(colorHexWithHash);
    await this.page.getByTestId('tag-category-submit').click();
    await expect(this.page).toHaveURL(/\/tag-categories$/);
    await expect(this.page.getByTestId('tag-categories-page')).toBeVisible();
  }

  async openTagsPage(): Promise<void> {
    await this.page.goto('/tags');
    await expect(this.page.getByTestId('tags-page')).toBeVisible();
  }

  async batchTagCollection(collectionId: string, tagLabel: string): Promise<void> {
    await this.page.goto(`/collections/${collectionId}/batch-tagging`);
    await expect(this.page.getByTestId('batch-tagging-form')).toBeVisible();
    const tagInput = this.page.getByTestId('batch-tag-input');
    await tagInput.fill(tagLabel);
    await tagInput.press('Enter');
    await this.page.getByTestId('batch-tag-submit').click();
    await expect(this.page).toHaveURL(new RegExp(`/collections/${collectionId}$`));
    await expect(this.page.getByTestId('collection-detail')).toBeVisible();
  }

  // --- Stage 6: Wishlists, Wishes, Albums & Photos ---

  async createWishlist(
    name: string,
    visibility?: 'public' | 'internal' | 'private'
  ): Promise<string> {
    await this.page.goto('/wishlists/add');
    await expect(this.page.getByTestId('wishlist-form')).toBeVisible();
    await this.page.getByTestId('wishlist-name-input').fill(name);
    if (visibility) {
      await this.page.getByTestId('wishlist-visibility-select').selectOption(visibility);
    }
    await this.page.getByTestId('wishlist-submit').click();
    await expect(this.page).toHaveURL(/\/wishlists\/[0-9a-f-]{36}/);
    const match = this.page.url().match(/\/wishlists\/([0-9a-f-]{36})/);
    if (!match) {
      throw new Error(`Could not extract wishlist ID from URL: ${this.page.url()}`);
    }
    return match[1];
  }

  async createWish(wishlistId: string, name: string, price?: string): Promise<void> {
    await this.page.goto(`/wishlists/${wishlistId}/wishes/add`);
    await expect(this.page.getByTestId('wish-form')).toBeVisible();
    await this.page.getByTestId('wish-name-input').fill(name);
    if (price !== undefined) {
      await this.page.getByTestId('wish-price-input').fill(price);
    }
    await this.page.getByTestId('wish-submit').click();
    await expect(this.page).toHaveURL(new RegExp(`/wishlists/${wishlistId}$`));
    await expect(this.page.getByTestId('wishlist-detail')).toBeVisible();
  }

  async transferFirstWishToCollection(wishlistId: string, collectionId: string): Promise<void> {
    await this.page.goto(`/wishlists/${wishlistId}`);
    await expect(this.page.getByTestId('wishlist-detail')).toBeVisible();
    await this.page.getByTestId('wish-menu').first().click();
    await this.page.getByTestId('transfer-wish-btn').click();
    await expect(this.page.getByTestId('transfer-wish-panel')).toBeVisible();
    const colSelect = this.page.getByTestId('transfer-collection-select');
    await expect(colSelect.locator(`option[value="${collectionId}"]`)).toBeAttached();
    await colSelect.selectOption(collectionId);
    await this.page.getByTestId('transfer-confirm-btn').click();
    await expect(this.page).toHaveURL(/\/items\/[0-9a-f-]{36}/);
    await expect(this.page.getByTestId('item-detail')).toBeVisible();
  }

  async createAlbum(
    title: string,
    visibility?: 'public' | 'internal' | 'private'
  ): Promise<string> {
    await this.page.goto('/albums/add');
    await expect(this.page.getByTestId('album-form')).toBeVisible();
    await this.page.getByTestId('album-title-input').fill(title);
    if (visibility) {
      await this.page.getByTestId('album-visibility-select').selectOption(visibility);
    }
    await this.page.getByTestId('album-submit').click();
    await expect(this.page).toHaveURL(/\/albums\/[0-9a-f-]{36}/);
    const match = this.page.url().match(/\/albums\/([0-9a-f-]{36})/);
    if (!match) {
      throw new Error(`Could not extract album ID from URL: ${this.page.url()}`);
    }
    return match[1];
  }

  async createPhoto(albumId: string, title: string, imageBuffer: Buffer): Promise<void> {
    await this.page.goto(`/albums/${albumId}/photos/add`);
    await expect(this.page.getByTestId('photo-form')).toBeVisible();
    await this.page.getByTestId('photo-title-input').fill(title);
    await this.page.getByTestId('photo-image-input').setInputFiles({
      name: 'photo.png',
      mimeType: 'image/png',
      buffer: imageBuffer,
    });
    await this.page.getByTestId('photo-submit').click();
    await expect(this.page).toHaveURL(new RegExp(`/albums/${albumId}$`));
    await expect(this.page.getByTestId('album-detail')).toBeVisible();
  }

  async expectAlbumPhotoVisible(title: string): Promise<void> {
    await expect(this.page.getByTestId('album-detail')).toContainText(title);
  }

  // --- Stage 7: Loans, Inventories, History & Sharing ---

  async lendItem(itemId: string, lentTo: string): Promise<void> {
    await this.page.goto(`/items/${itemId}/loan`);
    await expect(this.page.getByTestId('loan-form')).toBeVisible();
    await this.page.getByTestId('loan-lent-to-input').fill(lentTo);
    await this.page.getByTestId('loan-lent-at-input').fill('2026-01-15');
    await this.page.getByTestId('loan-submit').click();
    await expect(this.page).toHaveURL(/\/loans$/);
    await expect(this.page.getByTestId('loans-page')).toBeVisible();
    await expect(this.page.getByTestId('active-loans-section')).toContainText(lentTo);
  }

  async openLoansPage(): Promise<void> {
    await this.page.goto('/loans');
    await expect(this.page.getByTestId('loans-page')).toBeVisible();
  }

  async markFirstLoanReturned(): Promise<void> {
    const returnBtn = this.page.getByTestId('mark-loan-returned-btn').first();
    await expect(returnBtn).toBeVisible();
    await returnBtn.click();
    await expect(this.page.getByTestId('returned-loans-section')).toContainText('2026');
  }

  async createInventory(name: string): Promise<string> {
    await this.page.goto('/inventories/add');
    await expect(this.page.getByTestId('inventory-form')).toBeVisible();
    await this.page.getByTestId('inventory-name-input').fill(name);
    const allCheckbox = this.page.getByTestId('inventory-select-all');
    if (!(await allCheckbox.isChecked())) {
      await allCheckbox.check();
    }
    await this.page.getByTestId('inventory-submit').click();
    await expect(this.page).toHaveURL(/\/inventories\/[0-9a-f-]{36}/);
    await expect(this.page.getByTestId('inventory-detail')).toBeVisible();
    await expect(this.page.getByTestId('inventory-name')).toContainText(name);
    const match = this.page.url().match(/\/inventories\/([0-9a-f-]{36})/);
    if (!match) {
      throw new Error(`Could not extract inventory ID from URL: ${this.page.url()}`);
    }
    return match[1];
  }

  async openHistoryPage(): Promise<void> {
    await this.page.goto('/history');
    await expect(this.page.getByTestId('history-page')).toBeVisible();
    await expect(this.page.getByTestId('history-row').first()).toBeVisible();
  }

  async openSharedUserProfile(username: string): Promise<number> {
    const [apiResp] = await Promise.all([
      this.page.waitForResponse(
        (r) => r.url().endsWith(`/api/shared/${username}`) && r.request().method() === 'GET'
      ),
      this.page.goto(`/user/${username}`),
    ]);
    const status = apiResp.status();
    if (status === 200) {
      await expect(this.page.getByTestId('shared-profile-page')).toBeVisible();
    } else {
      await expect(this.page.getByTestId('shared-not-found')).toBeVisible();
    }
    return status;
  }

  async openSharedCollection(username: string, collectionId: string): Promise<number> {
    const [apiResp] = await Promise.all([
      this.page.waitForResponse(
        (r) =>
          r.url().endsWith(`/api/shared/${username}/collections/${collectionId}`) &&
          r.request().method() === 'GET'
      ),
      this.page.goto(`/user/${username}/collections/${collectionId}`),
    ]);
    const status = apiResp.status();
    if (status === 200) {
      await expect(this.page.getByTestId('shared-collection-detail')).toBeVisible();
    } else {
      await expect(this.page.getByTestId('shared-not-found')).toBeVisible();
    }
    return status;
  }

  async openSharedItem(username: string, itemId: string): Promise<number> {
    const [apiResp] = await Promise.all([
      this.page.waitForResponse(
        (r) =>
          r.url().endsWith(`/api/shared/${username}/items/${itemId}`) &&
          r.request().method() === 'GET'
      ),
      this.page.goto(`/user/${username}/items/${itemId}`),
    ]);
    const status = apiResp.status();
    if (status === 200) {
      await expect(this.page.getByTestId('shared-item-detail')).toBeVisible();
    } else {
      await expect(this.page.getByTestId('shared-not-found')).toBeVisible();
    }
    return status;
  }

  async openSharedPage(username: string, path: string): Promise<number> {
    const [apiResp] = await Promise.all([
      this.page.waitForResponse((r) => r.url().endsWith(`/api/shared/${username}/${path}`)),
      this.page.goto(`/user/${username}/${path}`),
    ]);
    const status = apiResp.status();
    await expect(this.page.getByTestId('shared-not-found')).toHaveCount(status === 200 ? 0 : 1);
    return status;
  }

  // --- Stage 8: Quick Search, Advanced Saved Searches & Statistics ---

  async quickSearch(term: string): Promise<void> {
    await this.page.goto('/search');
    await expect(this.page.getByTestId('search-page')).toBeVisible();
    await this.page.getByTestId('search-term-input').fill(term);
    await this.page.getByTestId('search-submit').click();
    await expect(this.page.getByTestId('search-results')).toBeVisible();
  }

  async expectSearchResultVisible(name: string): Promise<void> {
    await expect(this.page.getByTestId('search-results')).toContainText(name);
  }

  async openAdvancedSearchPage(): Promise<void> {
    await this.page.goto('/advanced-item-search');
    await expect(this.page.getByTestId('advanced-search-page')).toBeVisible();
  }

  async runAdvancedSearch(name: string): Promise<void> {
    await this.page.goto('/advanced-item-search');
    await expect(this.page.getByTestId('advanced-search-page')).toBeVisible();
    const filter = this.page.getByTestId('search-block-0').locator('.search-filter-row');
    await filter.locator('select').nth(0).selectOption('name');
    await filter.locator('select').nth(1).selectOption('contains');
    await filter.locator('input').fill(name);
    const [resp] = await Promise.all([
      this.page.waitForResponse(
        (r) => r.url().includes('/api/advanced-searches/execute') && r.request().method() === 'POST'
      ),
      this.page.getByTestId('advanced-search-run-btn').click(),
    ]);
    if (resp.status() !== 200) {
      throw new Error(`Advanced search execute returned ${resp.status()}: ${await resp.text()}`);
    }
    await expect(this.page.getByTestId('advanced-search-results')).toBeVisible();
  }

  async openStatisticsPage(): Promise<void> {
    await this.page.goto('/statistics');
    await expect(this.page.getByTestId('statistics-page')).toBeVisible();
    await expect(this.page.getByTestId('statistics-counters')).toBeVisible();
  }

  // --- Stage 9: Tools, Exports & Async Bulk Imports ---

  async openToolsPage(): Promise<void> {
    await this.page.goto('/tools');
    await expect(this.page.getByTestId('tools-page')).toBeVisible();
  }

  async importCsvIntoCollection(
    collectionId: string,
    csvContent: string,
    zipBuffer?: Buffer
  ): Promise<void> {
    await this.page.goto(`/collections/${collectionId}/import`);
    await expect(this.page.getByTestId('import-upload-page')).toBeVisible();

    await this.page.getByTestId('import-csv-input').setInputFiles({
      name: 'items.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(csvContent, 'utf-8'),
    });

    if (zipBuffer) {
      await this.page.getByTestId('import-archive-input').setInputFiles({
        name: 'images.zip',
        mimeType: 'application/zip',
        buffer: zipBuffer,
      });
    }

    await this.page.getByTestId('import-upload-submit').click();
    await expect(this.page).toHaveURL(/\/mapping/);
    await expect(this.page.getByTestId('import-mapping-form')).toBeVisible();

    await this.page.getByTestId('import-mapping-submit').click();
    await expect(this.page).toHaveURL(/\/preview/);
    await expect(this.page.getByTestId('import-preview-form')).toBeVisible();

    await this.page.getByTestId('import-execute-submit').click();
    await expect(this.page).toHaveURL(/\/imports$/);
    await expect(this.page.getByTestId('imports-page')).toBeVisible();
    await expect(this.page.getByTestId('imports-table')).toBeVisible();
  }

  async openImportsPage(): Promise<void> {
    await this.page.goto('/imports');
    await expect(this.page.getByTestId('imports-page')).toBeVisible();
  }

  // --- Stage 10: Custom Web & JSON Scraping Engine ---

  async createItemScraper(opts: {
    name: string;
    contentType: 'html' | 'json';
    namePath: string;
  }): Promise<void> {
    await this.page.goto('/scrapers/add');
    await expect(this.page.getByTestId('scraper-form')).toBeVisible();
    await this.page.getByTestId('scraper-name-input').fill(opts.name);
    await this.page.getByTestId('scraper-type-select').selectOption('item');
    await this.page.getByTestId('scraper-content-type-select').selectOption(opts.contentType);
    await this.page.getByTestId('scraper-name-path-input').fill(opts.namePath);
    await this.page.getByTestId('scraper-submit').click();
    await expect(this.page).toHaveURL(/\/scrapers$/);
    await expect(this.page.getByTestId('scrapers-page')).toBeVisible();
    await expect(this.page.getByTestId('scrapers-table')).toContainText(opts.name);
  }

  async scrapeItemFromFile(
    collectionId: string,
    scraperName: string,
    filename: string,
    mimeType: string,
    content: Buffer
  ): Promise<string> {
    await this.page.goto(`/collections/${collectionId}/items/add`);
    await expect(this.page.getByTestId('item-form')).toBeVisible();
    await expect(this.page.getByTestId('scrape-toggle-btn')).toBeVisible();
    await this.page.getByTestId('scrape-toggle-btn').click();
    await expect(this.page.getByTestId('scrape-panel')).toBeVisible();

    const select = this.page.getByTestId('scrape-scraper-select');
    await select.selectOption({ label: scraperName });

    await this.page.getByTestId('scrape-mode-file').click();
    await this.page.getByTestId('scrape-file-input').setInputFiles({
      name: filename,
      mimeType,
      buffer: content,
    });

    await this.page.getByTestId('scrape-submit-btn').click();
    await expect(this.page.getByTestId('scrape-success')).toBeVisible();
    await expect(this.page.getByTestId('item-name-input')).not.toHaveValue('');
    return this.page.getByTestId('item-name-input').inputValue();
  }

  async attemptScrapeItemFromUrl(
    collectionId: string,
    scraperName: string,
    url: string
  ): Promise<string> {
    await this.page.goto(`/collections/${collectionId}/items/add`);
    await expect(this.page.getByTestId('item-form')).toBeVisible();
    await expect(this.page.getByTestId('scrape-toggle-btn')).toBeVisible();
    await this.page.getByTestId('scrape-toggle-btn').click();
    await expect(this.page.getByTestId('scrape-panel')).toBeVisible();

    const select = this.page.getByTestId('scrape-scraper-select');
    await select.selectOption({ label: scraperName });

    await this.page.getByTestId('scrape-url-input').fill(url);
    await this.page.getByTestId('scrape-submit-btn').click();

    const errBanner = this.page.getByTestId('scrape-error');
    await expect(errBanner).toBeVisible();
    return (await errBanner.textContent()) ?? '';
  }

  // --- Stage 11: Profile, Settings & Admin ---

  async updateSettings(opts: {
    visibility?: 'public' | 'internal' | 'private';
    theme?: 'light' | 'dark' | 'browser';
    wishlistsEnabled?: boolean;
  }): Promise<void> {
    await this.page.goto('/settings');
    await expect(this.page.getByTestId('settings-form')).toBeVisible();

    if (opts.visibility) {
      await this.page.getByTestId('settings-visibility').selectOption(opts.visibility);
    }
    if (opts.theme) {
      await this.page.getByTestId('settings-theme').selectOption(opts.theme);
    }
    if (opts.wishlistsEnabled !== undefined) {
      const cb = this.page.getByTestId('settings-wishlists-enabled');
      if (opts.wishlistsEnabled) {
        await cb.check();
      } else {
        await cb.uncheck();
      }
    }

    await this.page.getByTestId('settings-submit').click();
    await expect(this.page.getByTestId('settings-success')).toBeVisible();
  }

  async openAdminDashboard(): Promise<void> {
    await this.page.goto('/admin');
    await expect(this.page.getByTestId('admin-dashboard-page')).toBeVisible();
    await expect(this.page.getByTestId('admin-counts-grid')).toBeVisible();
  }

  async adminCreateUser(username: string, email: string, password: string): Promise<void> {
    await this.page.goto('/admin/users/add');
    await expect(this.page.getByTestId('admin-user-form')).toBeVisible();
    await this.page.getByTestId('admin-user-username').fill(username);
    await this.page.getByTestId('admin-user-email').fill(email);
    await this.page.getByTestId('admin-user-password').fill(password);
    await this.page.getByTestId('admin-user-submit').click();
    await expect(this.page).toHaveURL(/\/admin\/users$/);
    await expect(this.page.getByTestId('admin-users-table')).toBeVisible();
  }

  async adminUpdateConfiguration(opts: {
    appName?: string;
    enableScraping?: boolean;
  }): Promise<void> {
    await this.page.goto('/admin/configuration');
    await expect(this.page.getByTestId('admin-config-form')).toBeVisible();

    if (opts.appName !== undefined) {
      await this.page.getByTestId('admin-config-app-name').fill(opts.appName);
    }
    if (opts.enableScraping !== undefined) {
      const cb = this.page.getByTestId('admin-config-enable-scraping');
      if (opts.enableScraping) {
        await cb.check();
      } else {
        await cb.uncheck();
      }
    }

    await this.page.getByTestId('admin-config-submit').click();
    await expect(this.page.getByTestId('admin-config-success')).toBeVisible();
  }

  async adminRefreshCaches(): Promise<void> {
    await this.page.goto('/admin');
    await expect(this.page.getByTestId('admin-refresh-caches-btn')).toBeVisible();
    await this.page.getByTestId('admin-refresh-caches-btn').click();
    await expect(this.page.getByTestId('admin-refresh-caches-success')).toBeVisible();
  }
}
