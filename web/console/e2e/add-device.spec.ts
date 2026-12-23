/**
 * "Add a device" (Devices page): the settings shown are the server's, and the settings code decodes to the
 * same values as the "set it by hand" fields, the way a RustDesk client decodes it.
 */
import { test, expect, Page } from '@playwright/test';
import { login } from './helpers';

/** What the client does with a settings code: reverse it, then decode URL-safe base64 to JSON. */
function decodeSettings(code: string): Record<string, string> {
  const reversed = [...code].reverse().join('').replace(/-/g, '+').replace(/_/g, '/');
  return JSON.parse(Buffer.from(reversed, 'base64').toString('utf8'));
}

async function openDialog(page: Page, unfold = true) {
  await page.getByRole('link', { name: 'Devices', exact: true }).click();
  await page.getByRole('button', { name: 'Add a device' }).click();
  const dialog = page.locator('[data-test=add-device]');
  const official = dialog.locator('[data-test=official-client]');
  await expect(official).toBeVisible();
  // a server with its own download page folds the official client
  if (unfold && await official.evaluate((e) => e.tagName === 'DETAILS')) {
    await dialog.getByText('Other ways, with the official RustDesk client').click();
  }
  if (unfold) await expect(dialog.getByRole('tab', { name: 'Windows' })).toBeVisible();
  return dialog;
}

/** Answers `/api/client-config` with the values of the server, but this download page. */
async function withDownloadPage(page: Page, downloadPage: string | null) {
  await page.route('**/api/client-config', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), download_page: downloadPage } });
  });
}

test('the dialog shows the settings of the server and a code that decodes to them', async ({ page, request, baseURL }) => {
  await login(page);
  const dialog = await openDialog(page);
  await dialog.getByRole('tab', { name: 'Windows' }).click();

  const code = (await dialog.locator('[data-test=settings-code] code').textContent())!.trim();
  const settings = decodeSettings(code);
  // the same values as the fields to type by hand
  await dialog.getByText('Or set it by hand').click();
  for (const [label, value] of [
    ['ID server', settings.host], ['Relay server', settings.relay], ['API server', settings.api], ['Key', settings.key],
  ]) {
    expect(value, label).toBeTruthy();
    await expect(dialog.locator('dd').filter({ hasText: value }).first()).toBeVisible();
  }
  expect(settings.api).toBe(baseURL!.replace(/\/$/, ''));
  await expect(dialog.locator('[data-test=installer-name] code')).toHaveText(`rustdesk-licensed-${code}.exe`);
  await expect(dialog.locator('[data-test=config-command] code')).toContainText(`--config ${code}`);
  // the scripted-install hint talks about two commands on Windows only
  await dialog.getByText('Install on many devices').click();
  await expect(dialog.getByText(/the first command installs RustDesk silently/)).toBeVisible();
  await dialog.getByRole('tab', { name: 'macOS' }).click();
  await expect(dialog.getByText(/on a device where RustDesk is installed/)).toBeVisible();
  await expect(dialog.getByText(/the first command installs/)).toHaveCount(0);
  await dialog.getByRole('tab', { name: 'Windows' }).click();

  // the note about signing in follows the --logged-in-only setting of the server
  const token = await page.evaluate(() => JSON.parse(sessionStorage.getItem('sctgdesk.session')!).accessToken);
  const answer = await request.get('/api/client-config', { headers: { authorization: `Bearer ${token}` } });
  const loggedInOnly = (await answer.json()).logged_in_only;
  await expect(dialog.getByText(loggedInOnly ? /only lets signed-in users control/ : /only needed for the address book/)).toBeVisible();

  // the endpoint is for signed-in users only
  expect((await request.get('/api/client-config')).status()).toBe(401);
});

test('Copy settings puts the code on the clipboard', async ({ page, context, browserName }) => {
  test.skip(browserName !== 'chromium', 'clipboard permissions are a Chromium feature');
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await login(page);
  const dialog = await openDialog(page);
  const code = (await dialog.locator('[data-test=settings-code] code').textContent())!.trim();
  await dialog.getByRole('button', { name: 'Copy settings' }).click();
  await expect(dialog.getByRole('button', { name: 'Copied' })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(code);
});

test('Close and Escape close the dialog', async ({ page }) => {
  await login(page);
  let dialog = await openDialog(page);
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(dialog).toBeHidden();
  dialog = await openDialog(page);
  await page.keyboard.press('Escape');
  await expect(dialog).toBeHidden();
});

test('a download page of the server comes first and folds the official client', async ({ page }) => {
  await withDownloadPage(page, 'https://desk.example.org/get');
  await login(page);
  const dialog = await openDialog(page, false);
  await expect(dialog.getByRole('link', { name: 'Open the download page' })).toHaveAttribute('href', 'https://desk.example.org/get');
  await expect(dialog.getByRole('tab', { name: 'Windows' })).toBeHidden();
  await dialog.getByText('Other ways, with the official RustDesk client').click();
  await expect(dialog.getByRole('tab', { name: 'Windows' })).toBeVisible();
  await expect(dialog.locator('[data-test=settings-code]')).toBeVisible();
});

test('without a download page the official client is shown directly', async ({ page }) => {
  await withDownloadPage(page, null);
  await login(page);
  const dialog = await openDialog(page, false);
  await expect(dialog.locator('[data-test=own-client]')).toHaveCount(0);
  await expect(dialog.getByRole('tab', { name: 'Windows' })).toBeVisible();
});
