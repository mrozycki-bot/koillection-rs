import { Page } from '@playwright/test';

export interface AppAdapter {
  readonly page: Page;

  // Auth
  completeFirstConnection(username: string, email: string, password: string): Promise<void>;
  login(login: string, password: string): Promise<void>;
  logout(): Promise<void>;
  expectOnLoginPage(): Promise<void>;
  expectLoginError(): Promise<void>;
  expectLoggedIn(): Promise<void>;

  // Collections & Items
  createCollection(opts: {
    title: string;
    parentId?: string;
    visibility?: 'public' | 'internal' | 'private';
    displayMode?: 'grid' | 'list';
  }): Promise<string>;
  openCollection(id: string): Promise<void>;
  createItem(opts: {
    collectionId: string;
    name: string;
    quantity?: number;
    description?: string;
    visibility?: 'public' | 'internal' | 'private';
  }): Promise<string>;
  openItem(id: string): Promise<void>;
  expectCollectionItemVisible(name: string): Promise<void>;

  // Templates, ChoiceLists & Signatures
  createChoiceList(name: string, choices: string[]): Promise<void>;
  createTemplate(name: string, fieldName: string): Promise<void>;
  openSignaturesPage(): Promise<void>;
  expectSignatureVisible(itemName: string): Promise<void>;

  // Tags & Categories
  createTagCategory(label: string, colorHexWithHash?: string): Promise<void>;
  openTagsPage(): Promise<void>;
  batchTagCollection(collectionId: string, tagLabel: string): Promise<void>;

  // Wishlists & Albums
  createWishlist(name: string, visibility?: 'public' | 'internal' | 'private'): Promise<string>;
  createWish(wishlistId: string, name: string, price?: string): Promise<void>;
  transferFirstWishToCollection(wishlistId: string, collectionId: string): Promise<void>;
  createAlbum(title: string, visibility?: 'public' | 'internal' | 'private'): Promise<string>;
  createPhoto(albumId: string, title: string, imageBuffer: Buffer): Promise<void>;
  expectAlbumPhotoVisible(title: string): Promise<void>;

  // Loans, Inventories, History & Sharing
  lendItem(itemId: string, lentTo: string): Promise<void>;
  openLoansPage(): Promise<void>;
  markFirstLoanReturned(): Promise<void>;
  createInventory(name: string): Promise<string>;
  openHistoryPage(): Promise<void>;
  openSharedUserProfile(username: string): Promise<number>;
  openSharedCollection(username: string, collectionId: string): Promise<number>;
  openSharedItem(username: string, itemId: string): Promise<number>;
  /** Opens a page below `/user/{username}/`, such as `tags`, and returns its status. */
  openSharedPage(username: string, path: string): Promise<number>;

  // Search, Advanced Search & Statistics
  quickSearch(term: string): Promise<void>;
  expectSearchResultVisible(name: string): Promise<void>;
  openAdvancedSearchPage(): Promise<void>;
  /** Runs a search for items whose name contains `name`. */
  runAdvancedSearch(name: string): Promise<void>;
  openStatisticsPage(): Promise<void>;

  // Tools, Exports & Imports
  openToolsPage(): Promise<void>;
  importCsvIntoCollection(collectionId: string, csvContent: string, zipBuffer?: Buffer): Promise<void>;
  openImportsPage(): Promise<void>;

  // Scraping
  createItemScraper(opts: {
    name: string;
    contentType: 'html' | 'json';
    namePath: string;
  }): Promise<void>;
  scrapeItemFromFile(
    collectionId: string,
    scraperName: string,
    filename: string,
    mimeType: string,
    content: Buffer
  ): Promise<string>;
  attemptScrapeItemFromUrl(
    collectionId: string,
    scraperName: string,
    url: string
  ): Promise<string>;

  // Profile, Settings & Admin
  updateSettings(opts: {
    visibility?: 'public' | 'internal' | 'private';
    theme?: 'light' | 'dark' | 'browser';
    wishlistsEnabled?: boolean;
  }): Promise<void>;
  openAdminDashboard(): Promise<void>;
  adminCreateUser(username: string, email: string, password: string): Promise<void>;
  adminUpdateConfiguration(opts: { appName?: string; enableScraping?: boolean }): Promise<void>;
  adminRefreshCaches(): Promise<void>;
}
