import { test, expect, Page } from '@playwright/test';
import {
  resetDatabase,
  seedUser,
  setConfiguration,
  setUserFeatures,
  closePool,
} from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

const LONG_NAME = 'Complete recordings of the harbour street ensemble, volume three: rarities';
const PHONE = { width: 360, height: 740 };

// These use the pages and test ids of the web app of koillection-rs.
test.describe('@ui-frame Menu, top bar and phone navigation', () => {
  let client: ApiClient;
  let books: string;
  let novels: string;
  let item: string;

  test.beforeEach(async ({ request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice', visibility: 'public' });
    client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    books = await create('/api/collections', { title: 'Books' });
    novels = await create('/api/collections', {
      title: 'Novels',
      parent: `/api/collections/${books}`,
    });
    item = await create('/api/items', { name: LONG_NAME, collection: `/api/collections/${novels}` });
  });

  async function create(path: string, data: unknown): Promise<string> {
    const res = await client.post(path, data);
    expect(res.status(), await res.text()).toBe(201);
    return (await res.json()).id;
  }

  async function login(page: Page) {
    const app = createAdapter(page);
    await app.login('alice', 'Password123!');
    await app.expectLoggedIn();
  }

  test('the menu shows where a page belongs @ui-frame', async ({ page }) => {
    await login(page);
    await expect(page).toHaveTitle('Collections · Koillection');
    await expect(page.getByTestId('nav-collections')).toHaveAttribute('aria-current', 'page');

    await page.goto(`/items/${item}`);
    const crumbs = page.getByRole('navigation', { name: 'Breadcrumb' });
    await expect(crumbs.getByRole('link')).toHaveText(['Collections', 'Books', 'Novels']);
    await expect(crumbs.locator('[aria-current=page]')).toHaveText(LONG_NAME);
    await expect(page.getByTestId('nav-collections')).toHaveAttribute('aria-current', 'page');

    await crumbs.getByRole('link', { name: 'Novels' }).click();
    await expect(page.getByTestId('collection-title')).toHaveText('Novels');
    await expect(crumbs.getByRole('link')).toHaveText(['Collections', 'Books']);

    // Pages without an entry of their own belong to the one that leads to them
    await page.getByTestId('nav-lists').click();
    await expect(page).toHaveURL(/\/templates$/);
    await page.getByTestId('nav-scrapers').click();
    await expect(page).toHaveURL(/\/scrapers$/);
    await expect(page.getByTestId('nav-scrapers')).toHaveAttribute('aria-current', 'page');
    await expect(page.getByTestId('nav-lists')).toHaveAttribute('aria-current', 'page');
    await expect(page.getByTestId('nav-collections')).not.toHaveAttribute('aria-current');
  });

  test('a new page gets the focus on its title @ui-frame', async ({ page }) => {
    await login(page);
    await page.getByTestId('nav-tags').click();
    await expect(page.getByRole('heading', { level: 1 })).toBeFocused();
    await expect(page.getByRole('heading', { level: 1 })).toContainText('Tags');

    // The title of an entry comes only with its data
    await page.goto('/collections');
    await page.getByRole('link', { name: 'Books' }).click();
    await expect(page.getByTestId('collection-title')).toBeFocused();

    // When the browser loads the page, its first Tab leads to the link over the menu
    await page.goto(`/collections/${novels}`);
    await expect(page.getByTestId('collection-title')).toBeVisible();
    await page.keyboard.press('Tab');
    const skip = page.getByRole('link', { name: 'Skip to content' });
    await expect(skip).toBeFocused();
    await expect(skip).toBeInViewport();
    await page.keyboard.press('Enter');
    await expect(page.getByRole('main')).toBeFocused();
    await expect(page).toHaveURL(new RegExp(`/collections/${novels}$`));
  });

  test('the page after the sign-in starts at its top @ui-frame', async ({ page }) => {
    // As low as a phone with its keyboard open, so that the form has to be scrolled
    await page.setViewportSize({ width: 360, height: 320 });
    await page.goto('/login');
    await page.getByTestId('login-identifier').fill('alice');
    await page.getByTestId('login-password').fill('Password123!');
    await page.getByTestId('login-submit').scrollIntoViewIfNeeded();
    expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(0);
    await page.getByTestId('login-submit').click();
    await expect(page.getByRole('heading', { level: 1, name: 'Collections' })).toBeFocused();
    expect(await page.evaluate(() => window.scrollY)).toBe(0);
  });

  test('keyboards of phones do not change usernames @ui-frame', async ({ page }) => {
    const expectVerbatim = async (testId: string) => {
      const field = page.getByTestId(testId);
      await expect(field).toHaveAttribute('autocapitalize', 'none');
      await expect(field).toHaveAttribute('autocorrect', 'off');
      await expect(field).toHaveAttribute('spellcheck', 'false');
    };
    await page.goto('/login');
    await expectVerbatim('login-identifier');
    await login(page);
    await page.goto('/profile');
    await expectVerbatim('profile-username-input');
  });

  test('the theme follows the device without reloading @ui-frame', async ({ page }) => {
    await page.emulateMedia({ colorScheme: 'light' });
    await login(page);
    const root = page.locator('html');
    await expect(root).toHaveAttribute('data-theme', 'light');
    await page.emulateMedia({ colorScheme: 'dark' });
    await expect(root).toHaveAttribute('data-theme', 'dark');
    await page.emulateMedia({ colorScheme: 'light' });
    await expect(root).toHaveAttribute('data-theme', 'light');
  });

  test('the account menu closes and gives the focus back @ui-frame', async ({ page }) => {
    await login(page);
    const button = page.getByRole('button', { name: 'Account' });
    await expect(button).toHaveAttribute('aria-expanded', 'false');
    await button.click();
    await expect(button).toHaveAttribute('aria-expanded', 'true');
    await expect(page.getByTestId('topbar-username')).toHaveText('alice');
    // Alice is no administrator
    await expect(page.getByTestId('nav-admin')).toHaveCount(0);

    await page.getByTestId('nav-settings').focus();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('nav-settings')).toHaveCount(0);
    await expect(button).toBeFocused();

    await button.click();
    await page.getByTestId('nav-settings').click();
    await expect(page).toHaveURL(/\/settings$/);
    await expect(page.getByTestId('nav-settings')).toHaveCount(0);
  });

  test('the search field of the menu suggests entries @ui-frame', async ({ page }) => {
    await login(page);
    const field = page.getByTestId('topbar-search-input');
    const suggestions = page.getByTestId('topbar-autocomplete-dropdown');
    await field.fill('Nov');
    await expect(suggestions.getByRole('button', { name: 'Novels' })).toBeVisible();
    await field.press('Escape');
    await expect(suggestions).toHaveCount(0);
    await expect(field).toHaveValue('Nov');

    await field.fill('Nove');
    await suggestions.getByRole('button', { name: 'Novels' }).click();
    await expect(page.getByTestId('collection-title')).toHaveText('Novels');

    await field.fill('harbour');
    await page.getByTestId('topbar-search-submit').click();
    await expect(page).toHaveURL(/\/search\?term=harbour$/);
  });

  test('logo and name of the administrator are in the menu @ui-frame', async ({ page }) => {
    await setConfiguration('app-name', 'Shelf of Alice');
    await login(page);
    await expect(page.getByTestId('sidebar-brand')).toHaveText('Shelf of Alice');
    await expect(page).toHaveTitle('Collections · Shelf of Alice');
  });

  test.describe('on a phone', () => {
    test.use({ viewport: PHONE });

    test('the bar at the bottom leads to all pages @ui-frame', async ({ page }) => {
      await login(page);
      await expect(page.getByTestId('nav-tags')).toBeHidden();
      await expect(page.getByTestId('bar-collections')).toHaveAttribute('aria-current', 'page');

      await page.getByTestId('bar-more').click();
      await expect(page).toHaveURL(/\/more$/);
      await page.getByTestId('more-tags').click();
      await expect(page.getByTestId('tags-page')).toBeVisible();
      await expect(page.getByTestId('bar-more')).toHaveAttribute('aria-current', 'page');

      await page.getByTestId('nav-search').click();
      await expect(page).toHaveURL(/\/search$/);

      // The top bar shows only the page directly above
      await page.goto(`/collections/${novels}`);
      const crumbs = page.getByTestId('collection-breadcrumbs');
      await expect(crumbs.getByText('Collections')).toBeHidden();
      await crumbs.getByRole('link', { name: 'Books' }).click();
      await expect(page.getByTestId('collection-title')).toHaveText('Books');

      await page.getByTestId('bar-more').click();
      await page.getByTestId('more-logout').click();
      await expect(page).toHaveURL(/\/login$/);
    });

    test('Add knows where a new entry goes @ui-frame', async ({ page }) => {
      await login(page);
      const dialog = page.getByRole('dialog', { name: 'Add' });

      // In a collection, a new item belongs to it
      await page.goto(`/collections/${novels}`);
      await page.getByTestId('bar-add').click();
      await dialog.getByTestId('add-item').click();
      await expect(page).toHaveURL(new RegExp(`/collections/${novels}/items/add$`));

      // Elsewhere, the user chooses the collection
      await page.goto('/tags');
      await page.getByTestId('bar-add').click();
      await dialog.getByTestId('add-item').click();
      await page.getByTestId('add-parent-select').selectOption({ label: 'Novels' });
      await page.getByTestId('add-continue').click();
      await expect(page).toHaveURL(new RegExp(`/collections/${novels}/items/add$`));

      // Without a wishlist, there is nothing to choose
      await page.goto('/tags');
      await page.getByTestId('bar-add').click();
      await dialog.getByTestId('add-wish').click();
      await expect(page.getByText('You have no wishlist yet.')).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.getByTestId('bar-add')).toBeFocused();
      await page.getByTestId('bar-add').click();
      await expect(dialog.getByTestId('add-item')).toBeVisible();
    });

    test('switched-off features are not offered @ui-frame', async ({ page }) => {
      await login(page);
      await expect(page.getByTestId('bar-wishlists')).toBeVisible();
      await expect(page.getByTestId('bar-tools')).toHaveCount(0);

      await setUserFeatures('alice', ['wishlists', 'albums', 'tags', 'import'], false);
      await page.goto('/collections');
      await expect(page.getByTestId('bar-tools')).toBeVisible();
      await expect(page.getByTestId('bar-wishlists')).toHaveCount(0);
      await page.getByTestId('bar-add').click();
      await expect(page.getByTestId('add-item')).toBeVisible();
      for (const kind of ['wish', 'photo', 'tag', 'csv']) {
        await expect(page.getByTestId(`add-${kind}`), kind).toHaveCount(0);
      }

      await page.goto('/more');
      await expect(page.getByTestId('more-tools')).toBeVisible();
      for (const entry of ['wishlists', 'albums', 'tags']) {
        await expect(page.getByTestId(`more-${entry}`), entry).toHaveCount(0);
      }
    });

    test('no page is wider than the screen @ui-frame', async ({ page }) => {
      const tag = await create('/api/tags', { label: LONG_NAME, visibility: 'public' });
      await login(page);
      const paths = [
        '/collections',
        `/collections/${novels}`,
        `/collections/${novels}/items/add`,
        `/items/${item}`,
        '/tags',
        `/tags/${tag}`,
        '/templates',
        '/advanced-search',
        '/tools',
        '/profile',
        '/more',
        '/user/alice/collections',
        '/user/alice/tags',
      ];
      for (const path of paths) {
        await page.goto(path);
        await expect(page.getByRole('heading', { level: 1 }), path).toBeVisible();
        await expect(page.locator('.sk'), path).toHaveCount(0);
        const width = await page.evaluate(() => document.documentElement.scrollWidth);
        expect(width, path).toBe(PHONE.width);
      }
    });
  });
});
