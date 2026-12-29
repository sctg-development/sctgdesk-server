/**
 * Helpers shared by the web console end-to-end tests.
 *
 * Data is prepared and cleaned through the HTTP API (fast, and independent from the screens under test); the
 * screens themselves are only driven through the browser.
 */
import { APIRequestContext, expect, Page, request } from '@playwright/test';
import { existsSync, readFileSync } from 'node:fs';
import { extname, resolve } from 'node:path';

export const PASSWORD = 'Pw-test-12345!';

const MIME: Record<string, string> = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.ico': 'image/x-icon', '.json': 'application/json', '.woff2': 'font/woff2',
};

export interface ApiGroup { guid: string; name: string; note: string }
export interface ApiUser { guid: string; name: string; group_name: string; note: string; email: string }

/** Unique, recognisable suffix so a crashed run can be cleaned by hand (everything created starts with "pw-"). */
export function uniq(prefix: string): string {
  return `pw-${prefix}-${Date.now().toString(36)}${Math.floor(Math.random() * 1296).toString(36)}`;
}

/**
 * Thin client of the admin API, authenticated with the administrator of the environment.
 * Remembers what it creates so that `cleanup()` can delete it, even when a test failed half way.
 */
export class Api {
  private users: string[] = [];
  private groups: string[] = [];
  private constructor(private ctx: APIRequestContext, private token: string) {}

  /** Logs in with TEST_USER / TEST_USER_PASSWORD. */
  static async create(baseURL: string): Promise<Api> {
    const ctx = await request.newContext({ baseURL });
    const res = await ctx.post('/api/login', {
      data: { username: process.env.TEST_USER, password: process.env.TEST_USER_PASSWORD, id: '', uuid: '' },
    });
    expect(res.ok(), 'API login with TEST_USER').toBeTruthy();
    return new Api(ctx, (await res.json()).access_token);
  }

  private headers() { return { authorization: `Bearer ${this.token}` }; }

  async listGroups(): Promise<ApiGroup[]> {
    const res = await this.ctx.get('/api/groups?current=1&pageSize=1000', { headers: this.headers() });
    return (await res.json()).data;
  }

  async listUsers(): Promise<ApiUser[]> {
    const res = await this.ctx.get('/api/user-list?current=1&pageSize=1000', { headers: this.headers() });
    return (await res.json()).data;
  }

  async getUser(name: string): Promise<ApiUser> {
    const user = (await this.listUsers()).find((u) => u.name === name);
    expect(user, `user ${name} exists`).toBeTruthy();
    return user!;
  }

  async createGroup(name: string, note = 'e2e'): Promise<ApiGroup> {
    const res = await this.ctx.post('/api/group', {
      headers: this.headers(), data: { name, note, allowed_incomings: [], allowed_outgoings: [] },
    });
    expect(res.ok(), `create group ${name}`).toBeTruthy();
    this.groups.push(name);
    return (await this.listGroups()).find((g) => g.name === name)!;
  }

  async createUser(name: string, group: string): Promise<ApiUser> {
    const res = await this.ctx.post('/api/user', {
      headers: this.headers(),
      data: { name, password: PASSWORD, 'confirm-password': PASSWORD, email: `${name}@example.com`, is_admin: false, group_name: group },
    });
    expect(res.ok(), `create user ${name}`).toBeTruthy();
    this.users.push(name);
    return this.getUser(name);
  }

  /** Moves an existing user to another group (by name). */
  async moveUser(name: string, group: string): Promise<void> {
    const user = await this.getUser(name);
    const res = await this.ctx.put('/api/user', { headers: this.headers(), data: { uuid: user.guid, group_name: group } });
    expect(res.ok(), `move ${name} to ${group}`).toBeTruthy();
  }

  /** Remembers a user created through the UI so that it is deleted at the end. */
  trackUser(name: string) { this.users.push(name); }
  /** Remembers a group created through the UI so that it is deleted at the end. */
  trackGroup(name: string) { this.groups.push(name); }

  /** Deletes everything this client created (users first: a group cannot be deleted while it has users). */
  async cleanup(): Promise<void> {
    const users = await this.listUsers();
    for (const name of this.users) {
      const u = users.find((x) => x.name === name);
      if (u) await this.ctx.delete('/api/user', { headers: this.headers(), data: { rows: [u.guid] } });
    }
    const groups = await this.listGroups();
    for (const name of this.groups) {
      const g = groups.find((x) => x.name === name);
      // the endpoint declares a JSON body it ignores: without one it answers 404
      if (g) await this.ctx.delete(`/api/group/${g.guid}`, { headers: this.headers(), data: [] });
    }
    await this.ctx.dispose();
  }
}

/**
 * Logs in through the login form. With E2E_LOCAL_DIST=1 the console is served from `dist/` instead of the server,
 * so an unreleased change can be tested against the real API.
 * Signs in the administrator of the environment, unless another account is given.
 */
export async function login(page: Page, name = process.env.TEST_USER!, password = process.env.TEST_USER_PASSWORD!): Promise<void> {
  if (process.env.E2E_LOCAL_DIST) {
    const dist = resolve(import.meta.dirname, '../dist');
    await page.route(/\/ui(\/.*)?$/, async (route) => {
      const path = new URL(route.request().url()).pathname.replace(/^\/ui\/?/, '');
      let file = resolve(dist, path);
      // single page application: any route that is not a file is served by index.html
      if (!path || !existsSync(file) || !extname(file)) file = resolve(dist, 'index.html');
      await route.fulfill({ body: readFileSync(file), contentType: MIME[extname(file)] ?? 'application/octet-stream' });
    });
  }
  await page.goto('/ui/login');
  await page.fill('#email', name);
  await page.fill('#password', password);
  await page.click('button[type=submit]');
  await page.waitForURL('**/ui/index');
}

/**
 * Opens a section of the console from the top menu.
 * The session lives in memory only, so a page reload logs out: always navigate through the menu.
 */
export async function openSection(page: Page, name: 'Users' | 'Groups'): Promise<void> {
  await page.getByRole('link', { name, exact: true }).click();
  await expect(page.getByRole('heading', { name, exact: true })).toBeVisible();
  await expect(page.getByRole('row').nth(1)).toBeVisible();
}

/** Clicks "Actions" then the given entry of the menu (Add user, Add group...). */
export async function actionsMenu(page: Page, item: RegExp): Promise<void> {
  await page.getByRole('button', { name: 'Actions' }).click();
  await page.getByRole('menuitem', { name: item }).click();
}

/** The table row of a user or a group, found by its (unique) name. */
export function rowOf(page: Page, name: string) {
  return page.getByRole('row').filter({ hasText: name });
}
