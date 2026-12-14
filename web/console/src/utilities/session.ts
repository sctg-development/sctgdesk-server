/*!
=========================================================
* © 2024-2026 Ronan LE MEILLAT for SCTG Development
=========================================================
Persistence of the sign-in across a page reload.

The access token used to live in memory only, so every reload (F5, a new deployment, a browser restoring tabs)
logged the user out. It is now mirrored in `sessionStorage`:
 - it is per tab and erased when the tab is closed, so a token never outlives the browsing session and is never
   shared with other tabs (unlike `localStorage`);
 - it stays readable by any script of the page, as it already was in memory: it is not a protection against XSS,
   which the content security of the console has to provide.
An expired or revoked token is detected on the first rejected request (see `installSessionExpiryHandler`).
*/
import axios from 'axios'
import { Router } from 'vue-router'
import { Configuration, UserInfo } from '@/api'
import { useUserStore } from '@/stores/sctgDeskStore'
import { useProfileStore } from '@/stores/profileStore'
import { basePath } from '@/utilities/api'

const STORAGE_KEY = 'sctgdesk.session'

interface StoredSession {
  user: UserInfo
  accessToken: string
}

/**
 * Remembers the current session (call it after every successful sign-in, password or OIDC).
 * Storage failures (private mode, quota) are ignored: the session then simply stays in memory.
 */
export function saveSession(): void {
  const store = useUserStore()
  const accessToken = store.api_configuration?.accessToken
  if (!store.user || typeof accessToken !== 'string') return
  try {
    sessionStorage.setItem(STORAGE_KEY, JSON.stringify({ user: store.user, accessToken } satisfies StoredSession))
  } catch {
    // keep going without persistence
  }
}

/** Forgets the persisted session (sign out, expired token). Does not touch the in-memory store. */
export function clearStoredSession(): void {
  try {
    sessionStorage.removeItem(STORAGE_KEY)
  } catch {
    // nothing to clear
  }
}

/**
 * Puts the persisted session, if any, back in the user store. Must run after Pinia is installed and before the
 * first navigation, because the router guard only lets a signed-in user reach the pages.
 *
 * @returns true when a session was restored.
 */
export function restoreSession(): boolean {
  let stored: StoredSession | null = null
  try {
    stored = JSON.parse(sessionStorage.getItem(STORAGE_KEY) ?? 'null')
  } catch {
    stored = null
  }
  if (!stored?.user || typeof stored.accessToken !== 'string') {
    clearStoredSession()
    return false
  }
  const store = useUserStore()
  store.user = stored.user
  store.api_configuration = new Configuration({ basePath, accessToken: stored.accessToken })
  // The avatar, the web client address and the saved language are not persisted: fetch them again.
  void useProfileStore().load()
  return true
}

/** Drops the session everywhere: persisted copy, user store, profile. */
export function endSession(): void {
  clearStoredSession()
  const store = useUserStore()
  store.user = null
  store.api_configuration = null
  useProfileStore().reset()
}

/**
 * Sends the user back to the login page when the server no longer accepts the token.
 *
 * A 401 alone is not enough to decide: the API also answers 401 to a signed-in non-administrator who calls an
 * administrator endpoint. The token is therefore checked on an endpoint every user may call before ending the
 * session. Login requests are left alone (a wrong password is a 401 too).
 */
export function installSessionExpiryHandler(router: Router): void {
  let checking = false
  axios.interceptors.response.use(undefined, async (error) => {
    const url: string = error?.config?.url ?? ''
    if (error?.response?.status === 401 && !checking && !url.includes('/api/login') && useUserStore().api_configuration) {
      checking = true
      try {
        const token = useUserStore().api_configuration?.accessToken
        const probe = await axios.get(`${basePath}/api/user/profile`, {
          headers: { Authorization: `Bearer ${token}` },
          validateStatus: () => true,
        })
        if (probe.status === 401) {
          endSession()
          await router.push({ name: 'login' })
        }
      } finally {
        checking = false
      }
    }
    return Promise.reject(error)
  })
}
