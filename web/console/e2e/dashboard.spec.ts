/**
 * End-to-end tests of the dashboard and of the user menu, for an administrator and for another user.
 *
 * What they guarantee:
 *  - the charts, whose figures the server gives to administrators only, are not shown as empty cards to the others;
 *  - a long account name (a sign-in with a provider can name the account after its e-mail address) stays inside the menu.
 */
import { expect, Page, test } from '@playwright/test';
import { Api, login, PASSWORD, uniq } from './helpers';

let api: Api;
test.beforeAll(async ({ baseURL }) => { api = await Api.create(baseURL!); });
test.afterAll(async () => { await api.cleanup(); });

/** Records the requests for the figures of the charts. */
function chartRequests(page: Page): string[] {
  const urls: string[] = [];
  page.on('request', (r) => { if (/\/api\/peers\/(count|cpus)/.test(r.url())) urls.push(r.url()); });
  return urls;
}

test('an administrator sees the charts', async ({ page }) => {
  const requests = chartRequests(page);
  await login(page);
  await expect(page.locator('#peersChart')).toBeVisible();
  await expect(page.locator('#cpusChart')).toBeVisible();
  // five platforms and the processors
  await expect.poll(() => requests.length).toBe(6);
});

test('another user gets the recent devices without empty charts', async ({ page }) => {
  const name = uniq('user');
  await api.createUser(name, 'Default');
  const requests = chartRequests(page);
  await login(page, name, PASSWORD);
  await expect(page.getByRole('heading', { name: 'Last connected devices' })).toBeVisible();
  await expect(page.locator('canvas')).toHaveCount(0);
  expect(requests).toEqual([]);
});

test('a long account name stays inside the user menu', async ({ page }) => {
  const name = `${uniq('a-rather-long-account-name')}@a-long-domain-name.example.org`;
  await api.createUser(name, 'Default');
  await login(page, name, PASSWORD);
  await page.getByRole('button', { name: 'Open user menu' }).click();
  const menu = page.getByRole('menu');
  await expect(menu).toBeVisible();
  const entry = menu.getByRole('menuitem').first();
  await expect(entry).toHaveAttribute('title', new RegExp(name));
  const [outer, inner] = [await menu.boundingBox(), await entry.boundingBox()];
  expect(inner!.x + inner!.width).toBeLessThanOrEqual(outer!.x + outer!.width);
  // the text itself is cut with an ellipsis instead of being drawn over the border
  expect(await entry.evaluate((e) => getComputedStyle(e).overflowX)).toBe('hidden');
});
