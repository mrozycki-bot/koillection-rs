import { test, expect } from '@playwright/test';
import { resetDatabase, seedUser, closePool, getPool } from '../../../fixtures/shared/db';
import { ApiClient } from '../../../fixtures/shared/api-client';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

// Legacy PHP links any address.
test.describe('@ui-wish-address Address of a wish', () => {
  test('only http and https addresses are links @ui-wish-address', async ({ page, request }) => {
    await resetDatabase();
    const user = await seedUser({ username: 'alice' });
    const client = new ApiClient(request);
    await client.authenticate(user.username, user.password);
    const wishlist = await (await client.post('/api/wishlists', { name: 'Birthday' })).json();
    const addWish = async (name: string, url: string | null): Promise<string> => {
      const res = await client.post('/api/wishes', {
        name,
        wishlist: `/api/wishlists/${wishlist.id}`,
        url,
      });
      expect(res.status()).toBe(201);
      return (await res.json()).id;
    };
    await addWish('Dune', 'https://example.com/dune');
    await addWish('Emma', 'www.example.com');
    const unsafe = await addWish('Ulysses', null);
    const script = 'javascript:alert(1)';
    await getPool().query('UPDATE koi_wish SET url = $1 WHERE id = $2', [script, unsafe]);

    const app = createAdapter(page);
    await app.login(user.username, user.password);
    await app.expectLoggedIn();
    await page.goto(`/wishlists/${wishlist.id}`);
    const address = (name: string) =>
      page.getByTestId('wish-card').filter({ hasText: name }).getByTestId('wish-url');
    await expect(address('Dune').getByRole('link')).toHaveAttribute(
      'href',
      'https://example.com/dune'
    );
    for (const [name, url] of [
      ['Emma', 'www.example.com'],
      ['Ulysses', script],
    ]) {
      await expect(address(name)).toHaveText(url);
      await expect(address(name).locator('a')).toHaveCount(0);
    }

    // The rest of the wish can still be edited
    await page.goto(`/wishes/${unsafe}/edit`);
    await expect(page.getByTestId('wish-url-input')).toHaveValue(script);
    await page.getByTestId('wish-name-input').fill('Finnegans Wake');
    await page.getByTestId('wish-submit').click();
    await expect(address('Finnegans Wake')).toHaveText(script);
  });
});
