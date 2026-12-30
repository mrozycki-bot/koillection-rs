import { test, expect, Page } from '@playwright/test';
import { resetDatabase, seedUser, closePool, DEFAULT_PASSWORD } from '../../../fixtures/shared/db';
import { createAdapter } from '../../../adapters';

test.afterAll(async () => {
  await closePool();
});

/** Signs in on the page of the mock provider. */
async function continueAs(page: Page, subject: string) {
  await expect(page).toHaveTitle('Mock provider');
  await page.getByLabel('Account').fill(subject);
  await page.getByRole('button', { name: 'Continue' }).click();
}

// Legacy PHP has no login through a provider.
test.describe('@ui-oidc Login with OpenID Connect', () => {
  test.beforeEach(async () => {
    await resetDatabase();
    await seedUser({ username: 'alice' });
  });

  test('a user links an account, signs in with it, and unlinks it @ui-oidc', async ({ page }) => {
    const app = createAdapter(page);
    await app.login('alice', DEFAULT_PASSWORD);
    await app.expectLoggedIn();

    await page.goto('/profile');
    const password = page.getByTestId('profile-oidc-password');
    const submit = page.getByTestId('profile-oidc-submit');
    await expect(submit).toHaveText('Link account');
    await password.fill('WrongPassword1!');
    await submit.click();
    await expect(page.getByTestId('profile-oidc-error')).toHaveText(/current password is incorrect/);
    await password.fill(DEFAULT_PASSWORD);
    await submit.click();
    await continueAs(page, 'subject-1');
    await expect(page).toHaveURL(/\/profile$/);
    await expect(submit).toHaveText('Unlink');

    await app.logout();
    await expect(page.getByTestId('login-oidc')).toHaveText('Use the mock provider');
    await page.getByTestId('login-stay-signed-in').uncheck();
    await page.getByTestId('login-oidc').click();
    await continueAs(page, 'subject-1');
    await app.expectLoggedIn();
    const cookies = await page.context().cookies();
    const login = cookies.find((cookie) => cookie.name === 'koi_token');
    expect(login!.expires - Date.now() / 1000).toBeLessThan(86_401);

    await page.goto('/profile');
    await password.fill(DEFAULT_PASSWORD);
    await submit.click();
    await expect(submit).toHaveText('Link account');
    await expect(password).toHaveValue('');
  });

  test('the login page explains what went wrong @ui-oidc', async ({ page }) => {
    await page.goto('/login');
    await page.getByTestId('login-oidc').click();
    await continueAs(page, 'subject-2');
    await expect(page.getByTestId('login-error')).toContainText('not linked');

    await page.getByTestId('login-oidc').click();
    await page.getByRole('button', { name: 'Cancel' }).click();
    await expect(page.getByTestId('login-error')).toContainText('cancelled');

    // The password still works, and an unknown problem is no error
    const app = createAdapter(page);
    await page.goto('/login?oidcProblem=something');
    await expect(page.getByTestId('login-form')).toBeVisible();
    await expect(page.getByTestId('login-error')).toHaveCount(0);
    await app.login('alice', DEFAULT_PASSWORD);
    await app.expectLoggedIn();
  });
});
