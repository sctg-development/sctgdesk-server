/**
 * End-to-end tests of the sign-in session of the web console: it survives a reload, ends on sign out, and an
 * invalid token sends the user back to the login page. They also check that the pages raise no JavaScript error.
 */
import { expect, test } from '@playwright/test';
import { login, openSection } from './helpers';

test('the dashboard raises no uncaught JavaScript error', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await login(page);
  await openSection(page, 'Users');
  await openSection(page, 'Groups');
  await page.getByRole('link', { name: 'Dashboard', exact: true }).click();
  await page.waitForTimeout(1500);
  expect(errors).toEqual([]);
});

test('a page reload keeps the user signed in', async ({ page }) => {
  await login(page);
  await page.reload();
  await expect(page).toHaveURL(/\/ui\/index$/);
  await openSection(page, 'Users');
});

test('signing out forgets the session, also after a reload', async ({ page }) => {
  await login(page);
  await page.getByRole('button', { name: 'Open user menu' }).click();
  await page.getByText('Sign out').click();
  await expect(page).toHaveURL(/\/ui\/login$/);
  expect(await page.evaluate(() => sessionStorage.getItem('sctgdesk.session'))).toBeNull();
  await page.goto('/ui/index');
  await expect(page).toHaveURL(/\/ui\/login$/);
});

test('an invalid stored token sends the user back to the login page', async ({ page }) => {
  await login(page);
  await page.evaluate(() => {
    const s = JSON.parse(sessionStorage.getItem('sctgdesk.session')!);
    s.accessToken = 'not-a-valid-token';
    sessionStorage.setItem('sctgdesk.session', JSON.stringify(s));
  });
  await page.reload();
  await expect(page).toHaveURL(/\/ui\/login$/);
  expect(await page.evaluate(() => sessionStorage.getItem('sctgdesk.session'))).toBeNull();
});

test('a wrong password stays on the login page and stores nothing', async ({ page }) => {
  await page.goto('/ui/login');
  await page.fill('#email', process.env.TEST_USER!);
  await page.fill('#password', 'definitely-not-the-password');
  await page.click('button[type=submit]');
  await expect(page.locator('#loginResult')).not.toBeEmpty();
  await expect(page).toHaveURL(/\/ui\/login$/);
  expect(await page.evaluate(() => sessionStorage.getItem('sctgdesk.session'))).toBeNull();
});
