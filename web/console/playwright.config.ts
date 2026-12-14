/**
 * Playwright configuration of the web console end-to-end tests.
 *
 * The tests drive a REAL server (they create and delete their own users and groups, all prefixed with `pw-`), so
 * they never run by default in CI. Environment variables:
 *  - E2E_BASE_URL   origin of the server (default: https://api.sctgdesk.k-cloud.pp.ua)
 *  - TEST_USER / TEST_USER_PASSWORD   an administrator account (read from `.env.local` at the repository root
 *                   when not set; that file must never be committed)
 *  - E2E_LOCAL_DIST=1   serve `dist/` (npm run build) in place of the console shipped by the server, to test a
 *                   change before it is released while still using the real API
 */
import { defineConfig } from '@playwright/test';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const envFile = resolve(import.meta.dirname, '../../.env.local');
if (existsSync(envFile)) {
  for (const line of readFileSync(envFile, 'utf8').split('\n')) {
    const m = line.match(/^\s*([A-Z_]+)\s*=\s*(.*)\s*$/);
    if (m && process.env[m[1]] === undefined) process.env[m[1]] = m[2].replace(/^['"]|['"]$/g, '');
  }
}

export default defineConfig({
  testDir: './e2e',
  // The tests share one server and one admin account: run them one after the other.
  workers: 1,
  fullyParallel: false,
  retries: 0,
  timeout: 60_000,
  reporter: [['list']],
  use: {
    baseURL: process.env.E2E_BASE_URL ?? 'https://api.sctgdesk.k-cloud.pp.ua',
    locale: 'en-US',
    viewport: { width: 1400, height: 1000 },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
  },
});
