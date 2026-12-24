import { expect, Page } from '@playwright/test';
import { AppAdapter } from './adapter';

export class LegacyPhpAdapter implements AppAdapter {
  constructor(public readonly page: Page) {}

  private async selectOption(selector: string, value: string): Promise<void> {
    await this.page.locator(selector).selectOption(value, { force: true });
    await this.page.locator(selector).dispatchEvent('change');
  }

  private extractUuidFromUrl(url: string): string {
    const matches = url.match(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi);
    if (!matches || matches.length === 0) {
      throw new Error(`No UUID found in URL: ${url}`);
    }
    return matches[matches.length - 1];
  }

  async completeFirstConnection(username: string, email: string, password: string): Promise<void> {
    await this.page.goto('/');
    await expect(this.page).toHaveURL(/\/first-connection/);
    await this.page.fill('#user_username', username);
    await this.page.fill('#user_email', email);
    await this.page.fill('#user_plainPassword_first', password);
    await this.page.fill('#user_plainPassword_second', password);
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/collections/);
  }

  async login(login: string, password: string): Promise<void> {
    await this.page.goto('/');
    await this.page.fill('#login', login);
    await this.page.fill('#password', password);
    await this.page.click('button[type="submit"]');
  }

  async logout(): Promise<void> {
    await this.page.goto('/logout');
    await expect(this.page).toHaveURL(/\/$/);
  }

  async expectOnLoginPage(): Promise<void> {
    await expect(this.page.locator('#login')).toBeVisible();
  }

  async expectLoginError(): Promise<void> {
    await expect(this.page.locator('.error-helper')).toBeVisible();
  }

  async expectLoggedIn(): Promise<void> {
    await expect(this.page).toHaveURL(/\/collections/);
  }

  async createCollection(opts: {
    title: string;
    parentId?: string;
    visibility?: 'public' | 'internal' | 'private';
    displayMode?: 'grid' | 'list';
  }): Promise<string> {
    const url = opts.parentId ? `/collections/add?parent=${opts.parentId}` : '/collections/add';
    await this.page.goto(url);
    await this.page.fill('#collection_title', opts.title);
    if (opts.visibility) {
      await this.selectOption('#collection_visibility', opts.visibility);
    }
    if (opts.displayMode) {
      await this.selectOption('#collection_itemsDisplayConfiguration_displayMode', opts.displayMode);
    }
    await this.page.click('button[name="submit"]');
    await expect(this.page).toHaveURL(/\/collections\/[0-9a-f-]{36}/);
    return this.extractUuidFromUrl(this.page.url());
  }

  async openCollection(id: string): Promise<void> {
    await this.page.goto(`/collections/${id}`);
  }

  async createItem(opts: {
    collectionId: string;
    name: string;
    quantity?: number;
    description?: string;
    visibility?: 'public' | 'internal' | 'private';
  }): Promise<string> {
    await this.page.goto(`/items/add?collection=${opts.collectionId}`);
    await this.page.fill('#item_name', opts.name);
    if (opts.quantity !== undefined) {
      await this.page.fill('#item_quantity', String(opts.quantity));
    }
    if (opts.description !== undefined) {
      await this.page.fill('#item_description', opts.description);
    }
    if (opts.visibility) {
      await this.selectOption('#item_visibility', opts.visibility);
    }
    await this.page.click('button[type="submit"]:not([name="save_and_add_another"])');
    await expect(this.page).toHaveURL(new RegExp(`/collections/${opts.collectionId}`));
    const itemLink = this.page
      .locator(
        `[data-title="${opts.name}"] a[href^="/items/"], a[href^="/items/"]:has(img[title="${opts.name}"]), a[href^="/items/"]:has-text("${opts.name}")`
      )
      .first();
    const href = await itemLink.getAttribute('href');
    if (!href) {
      throw new Error(`Could not find created item link for "${opts.name}"`);
    }
    return this.extractUuidFromUrl(href);
  }

  async openItem(id: string): Promise<void> {
    await this.page.goto(`/items/${id}`);
  }

  async expectCollectionItemVisible(name: string): Promise<void> {
    const loc = this.page
      .locator(
        `[data-title="${name}"] a[href^="/items/"], a[href^="/items/"]:has(img[title="${name}"]), a[href^="/items/"]:has-text("${name}")`
      )
      .first();
    await expect(loc).toBeVisible();
  }

  async createChoiceList(name: string, choices: string[]): Promise<void> {
    await this.page.goto('/choice-lists/add');
    await this.page.fill('#choice_list_name', name);
    for (let i = 0; i < choices.length; i++) {
      await this.page.click('[data-action*="choice-list-value#add"]');
      const inputs = this.page.locator('input[name^="choice_list[choices]"]');
      await inputs.nth(i).fill(choices[i]);
    }
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/choice-lists/);
  }

  async createTemplate(name: string, fieldName: string): Promise<void> {
    await this.page.goto('/templates/add');
    await this.page.fill('#template_name', name);
    await this.page.click('[data-action*="template-field#add"]');
    await this.page.locator('input[name*="[name]"]').last().fill(fieldName);
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/templates/);
  }

  async openSignaturesPage(): Promise<void> {
    await this.page.goto('/signatures');
  }

  async expectSignatureVisible(itemName: string): Promise<void> {
    await expect(this.page.locator(`a[data-sub-html*="${itemName}"]`).first()).toBeVisible();
  }

  async createTagCategory(label: string, colorHexWithHash = '#3366ff'): Promise<void> {
    await this.page.goto('/tag-categories/add');
    await this.page.fill('#tag_category_label', label);
    await this.page.fill('#tag_category_color', colorHexWithHash);
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/tag-categories/);
  }

  async openTagsPage(): Promise<void> {
    await this.page.goto('/tags');
  }

  async batchTagCollection(collectionId: string, tagLabel: string): Promise<void> {
    await this.page.goto(`/collections/${collectionId}/batch-tagging`);
    const tagInput = this.page.locator('[data-autocomplete--tag-target="input"]');
    await tagInput.fill(tagLabel);
    await tagInput.press('Enter');
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(new RegExp(`/collections/${collectionId}`));
  }

  async createWishlist(
    name: string,
    visibility?: 'public' | 'internal' | 'private'
  ): Promise<string> {
    await this.page.goto('/wishlists/add');
    await this.page.fill('#wishlist_name', name);
    if (visibility) {
      await this.selectOption('#wishlist_visibility', visibility);
    }
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/wishlists\/[0-9a-f-]{36}/);
    return this.extractUuidFromUrl(this.page.url());
  }

  async createWish(wishlistId: string, name: string, price = '25'): Promise<void> {
    await this.page.goto(`/wishes/add?wishlist=${wishlistId}`);
    await this.page.fill('#wish_name', name);
    await this.page.fill('#wish_price', price);
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(new RegExp(`/wishlists/${wishlistId}`));
  }

  async transferFirstWishToCollection(wishlistId: string, collectionId: string): Promise<void> {
    await this.page.goto(`/wishlists/${wishlistId}`);
    await this.page.locator('a[href*="/transfer"]').first().click();
    await expect(this.page).toHaveURL(/\/wishes\/[0-9a-f-]{36}\/transfer/);
    await this.selectOption('#item_collection', collectionId);
    await this.page.click('button[type="submit"]:not([name="save_and_add_another"])');
    await expect(this.page).toHaveURL(/\/items\/[0-9a-f-]{36}/);
  }

  async createAlbum(
    title: string,
    visibility?: 'public' | 'internal' | 'private'
  ): Promise<string> {
    await this.page.goto('/albums/add');
    await this.page.fill('#album_title', title);
    if (visibility) {
      await this.selectOption('#album_visibility', visibility);
    }
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/albums\/[0-9a-f-]{36}/);
    return this.extractUuidFromUrl(this.page.url());
  }

  async createPhoto(albumId: string, title: string, imageBuffer: Buffer): Promise<void> {
    await this.page.goto(`/photos/add?album=${albumId}`);
    await this.page.fill('#photo_title', title);
    await this.page.setInputFiles('#photo_file', {
      name: 'photo.png',
      mimeType: 'image/png',
      buffer: imageBuffer,
    });
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(new RegExp(`/albums/${albumId}`));
  }

  async expectAlbumPhotoVisible(title: string): Promise<void> {
    await expect(
      this.page.locator(`[data-sub-html*="${title}"], [title*="${title}"], img[alt*="${title}"]`).first()
    ).toBeVisible();
  }

  async lendItem(itemId: string, lentTo: string): Promise<void> {
    await this.page.goto(`/items/${itemId}/loan`);
    await this.page.fill('#loan_lentTo', lentTo);
    await this.page.fill('#loan_lentAt', '2026-01-15');
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(new RegExp(`/items/${itemId}`));
    await this.openLoansPage();
  }

  async openLoansPage(): Promise<void> {
    await this.page.goto('/loans');
  }

  async markFirstLoanReturned(): Promise<void> {
    await this.page.locator('a[href*="/returned"]').first().click();
    await expect(this.page).toHaveURL(/\/loans/);
  }

  async createInventory(name: string): Promise<string> {
    await this.page.goto('/inventories/add');
    await this.page.fill('#inventory_name', name);
    await this.page.locator('input[data-id="all"]').check({ force: true });
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/inventories\/[0-9a-f-]{36}/);
    return this.extractUuidFromUrl(this.page.url());
  }

  async openHistoryPage(): Promise<void> {
    await this.page.goto(
      '/history?search_history[classes][]=collection&search_history[classes][]=item&search_history[types][]=create&search_history[types][]=delete'
    );
  }

  async openSharedUserProfile(username: string): Promise<number> {
    const res = await this.page.goto(`/user/${username}`);
    return res?.status() ?? 0;
  }

  async openSharedCollection(username: string, collectionId: string): Promise<number> {
    const res = await this.page.goto(`/user/${username}/collections/${collectionId}`);
    return res?.status() ?? 0;
  }

  async openSharedItem(username: string, itemId: string): Promise<number> {
    const res = await this.page.goto(`/user/${username}/items/${itemId}`);
    return res?.status() ?? 0;
  }

  async openSharedPage(username: string, path: string): Promise<number> {
    const res = await this.page.goto(`/user/${username}/${path}`);
    return res?.status() ?? 0;
  }

  async quickSearch(term: string): Promise<void> {
    await this.page.goto('/search');
    await this.page.locator('.content-block #search_term').fill(term);
    await this.page.locator('.content-block button[type="submit"]').first().click();
    await expect(this.page).toHaveURL(/search%5Bterm%5D|search\[term\]/);
  }

  async expectSearchResultVisible(name: string): Promise<void> {
    await expect(
      this.page
        .locator(
          `[data-title*="${name}"], img[title*="${name}"], a[title*="${name}"], a:has-text("${name}"), td:has-text("${name}")`
        )
        .first()
    ).toBeVisible();
  }

  async openAdvancedSearchPage(): Promise<void> {
    await this.page.goto('/advanced-item-search');
  }

  async runAdvancedSearch(name: string): Promise<void> {
    await this.page.goto('/advanced-item-search');
    const filter = '#search_blocks_0_filters_0';
    await this.selectOption(`${filter}_type`, 'name');
    // The page loads these two fields after the type is chosen
    await this.selectOption('select[name="search[blocks][0][filters][0][operator]"]', 'contains');
    await this.page.locator('input[name="search[blocks][0][filters][0][value]"]').fill(name);
    // The grid shows the name of an item only as the title of its image
    await this.selectOption('#search_displayConfiguration_displayMode', 'list');
    await this.page.locator('.content-block button[name="submit"]').click();
    await expect(this.page.locator('.content-block h2.header')).toBeVisible();
  }

  async openStatisticsPage(): Promise<void> {
    await this.page.goto('/statistics');
  }

  async openToolsPage(): Promise<void> {
    await this.page.goto('/tools');
  }

  async importCsvIntoCollection(
    collectionId: string,
    csvContent: string,
    zipBuffer?: Buffer
  ): Promise<void> {
    await this.page.goto(`/collections/${collectionId}/import`);
    await this.page.setInputFiles('#import_upload_fileFile', {
      name: 'items.csv',
      mimeType: 'text/csv',
      buffer: Buffer.from(csvContent, 'utf-8'),
    });
    if (zipBuffer) {
      await this.page.setInputFiles('#import_upload_archiveFile', {
        name: 'images.zip',
        mimeType: 'application/zip',
        buffer: zipBuffer,
      });
    }
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/mapping/);
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/preview/);
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/imports/);
  }

  async openImportsPage(): Promise<void> {
    await this.page.goto('/imports');
  }

  async createItemScraper(opts: {
    name: string;
    contentType: 'html' | 'json';
    namePath: string;
  }): Promise<void> {
    await this.page.goto('/scrapers/item-scrapers/add');
    await this.page.fill('#scraper_name', opts.name);
    await this.selectOption('#scraper_contentType', opts.contentType);
    await this.page.fill('#scraper_namePath', opts.namePath);
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/scrapers\/item-scrapers/);
  }

  async scrapeItemFromFile(
    collectionId: string,
    scraperName: string,
    filename: string,
    mimeType: string,
    content: Buffer
  ): Promise<string> {
    await this.page.goto(`/items/add?collection=${collectionId}`);
    await this.page.click('a[href="#scrap"]');
    await this.page.click('a[data-action="click->scraping#showFileInput"]');
    await this.page.locator('#scraping_item_scraper').selectOption({ label: scraperName }, { force: true });
    await this.page.locator('#scraping_item_scraper').dispatchEvent('change');
    await this.page.setInputFiles('#scraping_file', {
      name: filename,
      mimeType,
      buffer: content,
    });
    const respPromise = this.page.waitForResponse((r) =>
      r.url().includes('/scrapers/item-scrapers/scrap')
    );
    await this.page.click('button[form="scraping"]');
    await respPromise;
    await expect(this.page.locator('#item_name')).not.toHaveValue('');
    return this.page.locator('#item_name').inputValue();
  }

  async attemptScrapeItemFromUrl(
    collectionId: string,
    scraperName: string,
    url: string
  ): Promise<string> {
    await this.page.goto(`/items/add?collection=${collectionId}`);
    await this.page.click('a[href="#scrap"]');
    await this.page.locator('#scraping_item_scraper').selectOption({ label: scraperName }, { force: true });
    await this.page.locator('#scraping_item_scraper').dispatchEvent('change');
    await this.page.fill('#scraping_item_url', url);
    const respPromise = this.page.waitForResponse((r) =>
      r.url().includes('/scrapers/item-scrapers/scrap')
    );
    await this.page.click('button[form="scraping"]');
    const resp = await respPromise;
    const body = await resp.json();
    return String(body.error ?? body.message ?? resp.status());
  }

  async updateSettings(opts: {
    visibility?: 'public' | 'internal' | 'private';
    theme?: 'light' | 'dark' | 'browser';
    wishlistsEnabled?: boolean;
  }): Promise<void> {
    await this.page.goto('/settings');
    if (opts.visibility) {
      await this.selectOption('#settings_visibility', opts.visibility);
    }
    if (opts.theme) {
      await this.selectOption('#settings_theme', opts.theme);
    }
    if (opts.wishlistsEnabled !== undefined) {
      const cb = this.page.locator('#settings_wishlistsFeatureEnabled');
      if (opts.wishlistsEnabled) {
        await cb.check({ force: true });
      } else {
        await cb.uncheck({ force: true });
      }
    }
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/settings/);
  }

  async openAdminDashboard(): Promise<void> {
    await this.page.goto('/admin');
  }

  async adminCreateUser(username: string, email: string, password: string): Promise<void> {
    await this.page.goto('/admin/users/add');
    await this.page.fill('#user_username', username);
    await this.page.fill('#user_email', email);
    await this.page.fill('#user_plainPassword_first', password);
    await this.page.fill('#user_plainPassword_second', password);
    await this.page.click('button[name="submit"]');
    await expect(this.page).toHaveURL(/\/admin\/users/);
  }

  async adminUpdateConfiguration(opts: {
    appName?: string;
    enableScraping?: boolean;
  }): Promise<void> {
    await this.page.goto('/admin/configuration');
    if (opts.appName !== undefined) {
      await this.page.fill('#configuration_admin_appName_value', opts.appName);
    }
    if (opts.enableScraping !== undefined) {
      const cb = this.page.locator('#configuration_admin_enableScraping_value');
      if (opts.enableScraping) {
        await cb.check({ force: true });
      } else {
        await cb.uncheck({ force: true });
      }
    }
    await this.page.click('button[type="submit"]');
    await expect(this.page).toHaveURL(/\/admin\/configuration/);
  }

  async adminRefreshCaches(): Promise<void> {
    await this.page.goto('/admin/refresh-caches');
    await expect(this.page).toHaveURL(/\/admin/);
  }
}
