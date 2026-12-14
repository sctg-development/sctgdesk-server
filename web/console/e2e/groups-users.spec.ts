/**
 * End-to-end tests of the user and group screens of the web console (issue #110: "a user is not added to a
 * group", "Cancel does not always work").
 *
 * What they guarantee:
 *  - every modal closes with Cancel, Escape and a click outside, and a cancelled edit changes nothing;
 *  - the group chosen for a user is the one stored (checked through the API, not only on screen) and is the one
 *    shown again when the user is edited, whatever the order in which the network answers.
 */
import { expect, test } from '@playwright/test';
import { Api, actionsMenu, login, openSection, PASSWORD, rowOf, uniq } from './helpers';

let api: Api;
test.beforeAll(async ({ baseURL }) => { api = await Api.create(baseURL!); });
test.afterAll(async () => { await api.cleanup(); });
test.beforeEach(async ({ page }) => { await login(page); });

const dialog = (page: import('@playwright/test').Page) => page.getByRole('dialog');

test.describe('groups', () => {
  test('Cancel closes the edit-group dialog and saves nothing', async ({ page }) => {
    const name = uniq('grp');
    await api.createGroup(name, 'before');
    await openSection(page, 'Groups');
    await rowOf(page, name).getByText('Edit').click();
    await expect(dialog(page).locator('#name')).toHaveValue(name);
    await dialog(page).locator('#note').fill('typed but cancelled');
    await dialog(page).getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog(page)).toHaveCount(0);
    expect((await api.listGroups()).find((g) => g.name === name)?.note).toBe('before');
    // the page is usable again (a stuck modal leaves it inert)
    await rowOf(page, name).getByText('Edit').click();
    await expect(dialog(page).locator('#name')).toBeVisible();
  });

  for (const how of ['Escape', 'click outside'] as const) {
    test(`${how} closes the edit-group dialog`, async ({ page }) => {
      const name = uniq('grp');
      await api.createGroup(name);
      await openSection(page, 'Groups');
      await rowOf(page, name).getByText('Edit').click();
      await expect(dialog(page).locator('#name')).toBeVisible();
      if (how === 'Escape') await page.keyboard.press('Escape');
      else await page.mouse.click(5, 5);
      await expect(dialog(page)).toHaveCount(0);
    });
  }

  test('Cancel closes the add-group dialog, then a group can be added and edited', async ({ page }) => {
    const name = uniq('grp');
    await openSection(page, 'Groups');
    await actionsMenu(page, /Add group/);
    await dialog(page).locator('#name').fill(name);
    await dialog(page).getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(rowOf(page, name)).toHaveCount(0);

    await actionsMenu(page, /Add group/);
    await dialog(page).locator('#name').fill(name);
    await dialog(page).locator('#note').fill('created');
    api.trackGroup(name);
    await dialog(page).getByRole('button', { name: 'Add' }).click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(rowOf(page, name)).toBeVisible();

    await rowOf(page, name).getByText('Edit').click();
    // wait for the group to be loaded, otherwise its answer overwrites what is typed
    await expect(dialog(page).locator('#name')).toHaveValue(name);
    await dialog(page).locator('#note').fill('updated');
    await dialog(page).getByRole('button', { name: 'Update' }).click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(rowOf(page, name)).toContainText('updated');
    expect((await api.listGroups()).find((g) => g.name === name)?.note).toBe('updated');
  });
});

test.describe('group deletion', () => {
  test('a group with users is kept and explained, an empty one is deleted', async ({ page }) => {
    const grp = uniq('grp'), user = uniq('user');
    await api.createGroup(grp);
    await api.createUser(user, grp);
    await openSection(page, 'Groups');
    const messages: string[] = [];
    page.on('dialog', async (d) => { messages.push(d.message()); await d.accept(); });

    await rowOf(page, grp).getByText('Delete').click();
    await expect.poll(() => messages.length).toBe(2); // the confirmation, then the refusal
    expect(messages[1]).toMatch(/still has users/);
    await expect(rowOf(page, grp)).toBeVisible();

    // once empty, it goes
    const other = (await api.listGroups()).find((g) => g.name === 'Default')!;
    await api.moveUser(user, other.name);
    await rowOf(page, grp).getByText('Delete').click();
    await expect(rowOf(page, grp)).toHaveCount(0);
  });
});

test.describe('users', () => {
  test('a user added to a group is stored and listed in that group', async ({ page }) => {
    const grp = uniq('grp'), user = uniq('user');
    await api.createGroup(grp);
    await openSection(page, 'Users');
    await actionsMenu(page, /Add user/);
    await dialog(page).locator('#name').fill(user);
    await dialog(page).locator('#passwors').fill(PASSWORD);
    await dialog(page).locator('#confirm_password').fill(PASSWORD);
    await dialog(page).locator('#email').fill(`${user}@example.com`);
    await dialog(page).locator('#grp').selectOption({ label: grp });
    api.trackUser(user);
    await dialog(page).getByRole('button', { name: 'Add' }).click();
    await expect(dialog(page)).toHaveCount(0);
    await expect(rowOf(page, user).getByTestId('user-group')).toHaveText(grp);
    expect((await api.getUser(user)).group_name).toBe(grp);
  });

  test('moving a user to another group is stored, listed and shown again on edit', async ({ page }) => {
    const from = uniq('grpa'), to = uniq('grpb'), user = uniq('user');
    await api.createGroup(from);
    await api.createGroup(to);
    await api.createUser(user, from);
    await openSection(page, 'Users');
    await expect(rowOf(page, user).getByTestId('user-group')).toHaveText(from);

    await rowOf(page, user).getByText('Edit').click();
    await expect(dialog(page).locator('#grp')).toHaveValue(from);
    await dialog(page).locator('#grp').selectOption({ label: to });
    await dialog(page).getByRole('button', { name: 'Save' }).click();
    await expect(dialog(page)).toHaveCount(0);

    // listed without reloading the page, stored on the server, and preselected when reopened
    await expect(rowOf(page, user).getByTestId('user-group')).toHaveText(to);
    expect((await api.getUser(user)).group_name).toBe(to);
    await rowOf(page, user).getByText('Edit').click();
    await expect(dialog(page).locator('#grp')).toHaveValue(to);
  });

  test('editing another field keeps the group of the user', async ({ page }) => {
    const grp = uniq('grp'), user = uniq('user');
    await api.createGroup(grp);
    await api.createUser(user, grp);
    await openSection(page, 'Users');
    await rowOf(page, user).getByText('Edit').click();
    await expect(dialog(page).locator('#grp')).toHaveValue(grp);
    await dialog(page).locator('#note').fill('only the note changes');
    await dialog(page).getByRole('button', { name: 'Save' }).click();
    await expect(dialog(page)).toHaveCount(0);
    const stored = await api.getUser(user);
    expect(stored.group_name).toBe(grp);
    expect(stored.note).toBe('only the note changes');
  });

  // Regression of #110: the dialog used to show the first group when the group list answered last, and saving
  // moved the user there. Both network orders are forced.
  for (const slow of ['groups', 'user-list', 'users'] as const) {
    test(`the group is preselected when the ${slow} answer arrives late`, async ({ page }) => {
      const grp = uniq('grp'), user = uniq('user');
      await api.createGroup(grp);
      await api.createUser(user, grp);
      await openSection(page, 'Users');
      await page.route(new RegExp(`/api/${slow}(\\?|$)`), async (route) => {
        await new Promise((r) => setTimeout(r, 1500));
        await route.continue();
      });
      await rowOf(page, user).getByText('Edit').click();
      await expect(dialog(page).locator('#name')).toHaveValue(user, { timeout: 10_000 });
      await expect(dialog(page).locator('#grp')).toHaveValue(grp);
      await dialog(page).getByRole('button', { name: 'Save' }).click();
      await expect(dialog(page)).toHaveCount(0);
      expect((await api.getUser(user)).group_name).toBe(grp);
    });
  }

  test('Cancel, Escape and click outside close the edit-user dialog and change nothing', async ({ page }) => {
    const grp = uniq('grp'), other = uniq('grpb'), user = uniq('user');
    await api.createGroup(grp);
    await api.createGroup(other);
    await api.createUser(user, grp);
    await openSection(page, 'Users');
    for (const how of ['Cancel', 'Escape', 'click outside']) {
      await rowOf(page, user).getByText('Edit').click();
      await expect(dialog(page).locator('#name')).toHaveValue(user);
      await dialog(page).locator('#grp').selectOption({ label: other });
      if (how === 'Cancel') await dialog(page).getByRole('button', { name: 'Cancel' }).click();
      else if (how === 'Escape') await page.keyboard.press('Escape');
      else await page.mouse.click(5, 5);
      await expect(dialog(page), how).toHaveCount(0);
      expect((await api.getUser(user)).group_name, how).toBe(grp);
      await expect(rowOf(page, user).getByTestId('user-group')).toHaveText(grp);
    }
  });

  test('opening and cancelling the dialogs many times never leaves the page blocked', async ({ page }) => {
    const grp = uniq('grp'), user = uniq('user');
    await api.createGroup(grp);
    await api.createUser(user, grp);
    for (let i = 0; i < 5; i++) {
      await openSection(page, 'Groups');
      await rowOf(page, grp).getByText('Edit').click();
      await dialog(page).getByRole('button', { name: 'Cancel' }).click();
      await expect(dialog(page)).toHaveCount(0);
      await openSection(page, 'Users');
      await rowOf(page, user).getByText('Edit').click();
      await dialog(page).getByRole('button', { name: 'Cancel' }).click();
      await expect(dialog(page)).toHaveCount(0);
    }
  });

  test('a password mismatch is reported and nothing is saved', async ({ page }) => {
    const grp = uniq('grp'), other = uniq('grpb'), user = uniq('user');
    await api.createGroup(grp);
    await api.createGroup(other);
    await api.createUser(user, grp);
    await openSection(page, 'Users');
    await rowOf(page, user).getByText('Edit').click();
    await dialog(page).locator('#grp').selectOption({ label: other });
    await dialog(page).locator('#passwors').fill('one');
    await dialog(page).locator('#confirm_password').fill('two');
    // alert() blocks the click until it is handled, so the handler must be registered first
    let message = '';
    page.once('dialog', async (d) => { message = d.message(); await d.accept(); });
    await dialog(page).getByRole('button', { name: 'Save' }).click();
    await expect.poll(() => message).not.toBe('');
    await expect(dialog(page).locator('#name')).toBeVisible();
    expect((await api.getUser(user)).group_name).toBe(grp);
  });
});
