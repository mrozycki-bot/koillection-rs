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
  }

  async logout(): Promise<void> {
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

  // --- Stage 3+ placeholders ---

  async createCollection(_opts: {
    title: string;
    parentId?: string;
    visibility?: 'public' | 'internal' | 'private';
    displayMode?: 'grid' | 'list';
  }): Promise<string> {
    throw new Error('Not implemented in Stage 2');
  }

  async openCollection(_id: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createItem(_opts: {
    collectionId: string;
    name: string;
    quantity?: number;
    description?: string;
    visibility?: 'public' | 'internal' | 'private';
  }): Promise<string> {
    throw new Error('Not implemented in Stage 2');
  }

  async openItem(_id: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async expectCollectionItemVisible(_name: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createChoiceList(_name: string, _choices: string[]): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createTemplate(_name: string, _fieldName: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openSignaturesPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async expectSignatureVisible(_itemName: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createTagCategory(_label: string, _colorHexWithHash?: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openTagsPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async batchTagCollection(_collectionId: string, _tagLabel: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createWishlist(
    _name: string,
    _visibility?: 'public' | 'internal' | 'private'
  ): Promise<string> {
    throw new Error('Not implemented in Stage 2');
  }

  async createWish(_wishlistId: string, _name: string, _price?: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async transferFirstWishToCollection(_wishlistId: string, _collectionId: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createAlbum(
    _title: string,
    _visibility?: 'public' | 'internal' | 'private'
  ): Promise<string> {
    throw new Error('Not implemented in Stage 2');
  }

  async createPhoto(_albumId: string, _title: string, _imageBuffer: Buffer): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async expectAlbumPhotoVisible(_title: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async lendItem(_itemId: string, _lentTo: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openLoansPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async markFirstLoanReturned(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createInventory(_name: string): Promise<string> {
    throw new Error('Not implemented in Stage 2');
  }

  async openHistoryPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openSharedUserProfile(_username: string): Promise<number> {
    throw new Error('Not implemented in Stage 2');
  }

  async openSharedCollection(_username: string, _collectionId: string): Promise<number> {
    throw new Error('Not implemented in Stage 2');
  }

  async quickSearch(_term: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async expectSearchResultVisible(_name: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openAdvancedSearchPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openStatisticsPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openToolsPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async importCsvIntoCollection(
    _collectionId: string,
    _csvContent: string,
    _zipBuffer?: Buffer
  ): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openImportsPage(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async createItemScraper(_opts: {
    name: string;
    contentType: 'html' | 'json';
    namePath: string;
  }): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async scrapeItemFromFile(
    _collectionId: string,
    _scraperName: string,
    _filename: string,
    _mimeType: string,
    _content: Buffer
  ): Promise<string> {
    throw new Error('Not implemented in Stage 2');
  }

  async attemptScrapeItemFromUrl(
    _collectionId: string,
    _scraperName: string,
    _url: string
  ): Promise<string> {
    throw new Error('Not implemented in Stage 2');
  }

  async updateSettings(_opts: {
    visibility?: 'public' | 'internal' | 'private';
    theme?: 'light' | 'dark' | 'browser';
    wishlistsEnabled?: boolean;
  }): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async openAdminDashboard(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async adminCreateUser(_username: string, _email: string, _password: string): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async adminUpdateConfiguration(_opts: {
    appName?: string;
    enableScraping?: boolean;
  }): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }

  async adminRefreshCaches(): Promise<void> {
    throw new Error('Not implemented in Stage 2');
  }
}
