/**
 * The server keeps the last active administrator: the console says so instead of a bare "failed".
 *
 * The answers of the API are simulated, and the request never reaches the server: these tests may run on a shared
 * server, where really deleting an administrator could succeed. `a_deleted_default_admin_does_not_come_back`
 * (tests/hbbs_e2e.rs) checks that the server gives this answer.
 */
import { expect, test, type Page } from '@playwright/test';
import { login, openSection, rowOf } from './helpers';

const USER = process.env.TEST_USER!;
const REFUSED = { msg: 'error: The last active administrator must be kept', total: 0, data: '[{}]' };
const REASON = /last active administrator/;

/** Accepts every dialog and returns the texts of the alerts. */
function alerts(page: Page): string[] {
  const texts: string[] = [];
  page.on('dialog', async (d) => {
    if (d.type() === 'alert') texts.push(d.message());
    await d.accept();
  });
  return texts;
}

test.beforeEach(async ({ page }) => {
  await page.route('**/api/enable-users', (route) => route.fulfill({ json: REFUSED }));
  await page.route('**/api/user', (route) => {
    const method = route.request().method();
    if (method === 'DELETE') return route.fulfill({ json: REFUSED });
    if (method === 'PUT') return route.fulfill({ status: 409, body: '' });
    return route.continue();
  });
  await login(page);
  await openSection(page, 'Users');
});

for (const action of ['Delete', 'Deactivate'] as const) {
  test(`${action} explains that the last administrator is kept`, async ({ page }) => {
    const texts = alerts(page);
    await rowOf(page, USER).getByText(action, { exact: true }).click();
    await expect.poll(() => texts).toEqual([expect.stringMatching(REASON)]);
  });
}

test('an edit explains that the last administrator is kept, and stays open', async ({ page }) => {
  const texts = alerts(page);
  await rowOf(page, USER).getByText('Edit', { exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.locator('#name')).toHaveValue(USER);
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect.poll(() => texts).toEqual([expect.stringMatching(REASON)]);
  await expect(dialog.locator('#name')).toBeVisible();
});
