import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
  'base64'
);

// These use the pages and test ids of the web app of koillection-rs.
test.describe('@ui-components Shared components', () => {
  test('the error of a field is connected to it @ui-components', async ({ page }) => {
    await resetDatabase();
    await page.goto('/first-connection');
    await page.getByTestId('fc-username').fill('alice');
    await page.getByTestId('fc-email').fill('alice@example.com');
    await page.getByTestId('fc-password').fill('Password123!');
    const repeated = page.getByTestId('fc-password-confirm');
    await repeated.fill('Password124!');
    await expect(repeated).not.toHaveAttribute('aria-invalid');

    await page.getByTestId('fc-submit').click();
    await expect(repeated).toHaveAttribute('aria-invalid', 'true');
    await expect(repeated).toHaveAccessibleDescription('The passwords do not match.');

    await repeated.fill('Password123!');
    await page.getByTestId('fc-submit').click();
    await expect(page.getByTestId('app-shell')).toBeVisible();
  });

  test('an image can be dropped on its field @ui-components', async ({ page, request }) => {
    await resetDatabase();
    const alice = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(alice.username, alice.password);
    const app = createAdapter(page);
    await app.login('alice', 'Password123!');
    await app.expectLoggedIn();

    await page.goto('/wishlists/add');
    await page.getByTestId('wishlist-name-input').fill('Wanted');
    const drop = async (name: string, type: string) => {
      const data = await page.evaluateHandle(
        ({ name, type, bytes }) => {
          const transfer = new DataTransfer();
          transfer.items.add(new File([new Uint8Array(bytes)], name, { type }));
          return transfer;
        },
        { name, type, bytes: [...PNG] }
      );
      await page.locator('.drop').dispatchEvent('drop', { dataTransfer: data });
    };
    await drop('notes.txt', 'text/plain');
    await expect(page.locator('.drop img')).toHaveCount(0);
    await drop('cover.png', 'image/png');
    await expect(page.getByText('cover.png is uploaded when you save.')).toBeVisible();
    await expect(page.locator('.drop img')).toBeVisible();

    await page.getByTestId('wishlist-submit').click();
    await expect(page).toHaveURL(/\/wishlists\/[0-9a-f-]{36}$/);
    const saved = await client.get(`/api/wishlists/${page.url().split('/').pop()}`);
    expect((await saved.json()).image).toBeTruthy();
  });
});
