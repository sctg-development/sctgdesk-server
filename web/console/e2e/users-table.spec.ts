/**
 * End-to-end tests of the layout of the users table.
 *
 * What they guarantee:
 *  - a long name and a long e-mail address (accounts created by a sign-in with a provider often have both) do not push
 *    the buttons of the Actions column out of the page;
 *  - the text of a button stays readable while the mouse is over it.
 */
import { expect, test } from '@playwright/test';
import { Api, login, openSection, rowOf, uniq } from './helpers';

let api: Api;
test.beforeAll(async ({ baseURL }) => { api = await Api.create(baseURL!); });
test.afterAll(async () => { await api.cleanup(); });

// from the narrowest laptop screen in use to the width where the page stops growing
for (const width of [1280, 1440]) {
  test(`long names leave the actions visible at ${width} px`, async ({ page }) => {
    // no hyphen in the long part: the browser would break the line there, which hides the problem
    const name = `${uniq('u')}firstname.lastname@universidadatlantico.org`;
    await api.createUser(name, 'Default');
    await page.setViewportSize({ width, height: 900 });
    await login(page);
    await openSection(page, 'Users');
    await expect(rowOf(page, name)).toBeVisible();
    // the frame around the table scrolls when the table is wider than the page, which hides the last column
    const hidden = await page.locator('table').evaluate((table) => table.parentElement!.scrollWidth - table.parentElement!.clientWidth);
    expect(hidden).toBe(0);
  });
}

for (const section of ['Users', 'Groups'] as const) {
  test(`the buttons of ${section} stay readable under the mouse`, async ({ page }) => {
    await login(page);
    await openSection(page, section);
    const button = page.getByRole('row').nth(1).getByText('Delete', { exact: true });
    await button.hover();
    const { color, background } = await button.evaluate((e) => {
      const style = getComputedStyle(e);
      return { color: style.color, background: style.backgroundColor };
    });
    expect(background).not.toBe('rgba(0, 0, 0, 0)');
    expect(background).not.toBe(color);
  });
}
