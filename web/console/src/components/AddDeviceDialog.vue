<!--
=========================================================
* © 2024-2026 Ronan LE MEILLAT for SCTG Development
=========================================================
This website use:
- Vite, Vue3, FontAwesome 6, TailwindCss 3
- And many others
-->
<!--
"Add a device": how to point a RustDesk client at this server, per platform. Nothing is created on the server:
a device registers itself the first time it connects, and then appears in the list of devices.
The values come from GET /api/client-config.
-->
<template>
  <TransitionRoot appear :show="true" as="template">
    <Dialog as="div" @close="emit('close')" class="relative z-10">
      <div class="fixed inset-0 bg-black/25" />
      <div class="fixed inset-0 overflow-y-auto">
        <div class="flex min-h-full items-center justify-center p-4">
          <DialogPanel data-test="add-device" class="w-full max-w-3xl transform overflow-hidden rounded-2xl bg-white p-6 text-left shadow-xl">
            <DialogTitle as="h3" class="text-lg font-medium leading-6 text-gray-900">{{ t('addDevice.title') }}</DialogTitle>
            <p class="mt-1 text-sm text-gray-600">{{ t('addDevice.intro') }}</p>

            <p v-if="loading" class="mt-4 text-sm text-gray-600">{{ t('addDevice.loading') }}</p>
            <p v-else-if="loadFailed" role="alert" class="mt-4 text-sm text-red-700">{{ t('addDevice.loadFailed') }}</p>
            <template v-else-if="cfg">
              <!-- The client of this server, when the administrator has set a download page -->
              <section v-if="cfg.download_page" class="mt-4" data-test="own-client">
                <h4 class="font-semibold text-gray-900">{{ t('addDevice.ownClient') }}</h4>
                <p class="mt-2 text-sm text-gray-700">{{ t('addDevice.ownClientHint') }}</p>
                <a :href="cfg.download_page" target="_blank" rel="noopener noreferrer"
                  class="mt-3 inline-block rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500">{{ t('addDevice.openDownloadPage') }}</a>
                <p class="mt-2 break-all text-xs text-gray-500">{{ cfg.download_page }}</p>
              </section>

              <!-- The official client: folded under "other ways" when the server has its own -->
              <component :is="cfg.download_page ? 'details' : 'div'" :class="{ 'mt-6': cfg.download_page }" data-test="official-client">
                <summary v-if="cfg.download_page" class="cursor-pointer font-semibold text-gray-900">{{ t('addDevice.otherWays') }}</summary>
                <p v-if="!cfg.config" role="alert" class="mt-4 rounded-md bg-amber-50 p-3 text-sm text-amber-800">
                  {{ cfg.id_server ? t('addDevice.noKey') : t('addDevice.noRelay') }}
                </p>

                <div class="mt-4 flex flex-wrap gap-1 border-b border-gray-200" role="tablist">
                  <button v-for="p in platforms" :key="p" type="button" role="tab" :aria-selected="platform === p"
                    @click="platform = p"
                    :class="[platform === p ? 'border-indigo-600 text-indigo-600' : 'border-transparent text-gray-600 hover:text-gray-900',
                      'border-b-2 px-3 py-2 text-sm font-medium']">{{ t('addDevice.platforms.' + p) }}</button>
                </div>

                <!-- New install -->
                <section class="mt-4">
                  <h4 class="font-semibold text-gray-900">{{ t('addDevice.newInstall') }}</h4>
                  <ol class="mt-2 list-decimal space-y-2 pl-5 text-sm text-gray-700">
                    <li>
                      {{ t('addDevice.download') }}
                      <span class="inline-flex flex-wrap gap-x-3">
                        <a v-for="link in downloads" :key="link.label" :href="link.url" target="_blank" rel="noopener noreferrer"
                          class="text-indigo-600 hover:underline">{{ link.label }}</a>
                      </span>
                    </li>
                    <template v-if="platform === 'windows' && cfg.config">
                      <li>
                        {{ t('addDevice.renameTo') }}
                        <CopyField :value="installerName" data-test="installer-name" />
                      </li>
                      <li>{{ t('addDevice.runIt') }}</li>
                    </template>
                    <li v-else-if="platform === 'mobile'">{{ t('addDevice.mobileStores') }}</li>
                    <li v-if="platform !== 'windows' || !cfg.config">{{ t('addDevice.thenConfigure') }}</li>
                  </ol>
                  <details v-if="cfg.config && platform !== 'mobile'" class="mt-3 text-sm text-gray-700">
                    <summary class="cursor-pointer font-medium text-gray-900">{{ t('addDevice.scripted') }}</summary>
                    <p class="mt-2">{{ platform === 'windows' ? t('addDevice.scriptedHintWindows') : t('addDevice.scriptedHint') }}</p>
                    <CopyField v-if="platform === 'windows'" class="mt-2" value="rustdesk.exe --silent-install" />
                    <CopyField class="mt-2" :value="configCommand" data-test="config-command" />
                  </details>
                </section>

                <!-- Already installed -->
                <section class="mt-6">
                  <h4 class="font-semibold text-gray-900">{{ t('addDevice.alreadyInstalled') }}</h4>
                  <template v-if="cfg.config">
                    <p class="mt-2 text-sm text-gray-700">{{ t('addDevice.importHint') }}</p>
                    <CopyField class="mt-2" :value="cfg.config" :label="t('addDevice.copySettings')" data-test="settings-code" />
                  </template>
                  <details class="mt-3 text-sm text-gray-700" :open="!cfg.config">
                    <summary class="cursor-pointer font-medium text-gray-900">{{ t('addDevice.byHand') }}</summary>
                    <dl class="mt-2 grid grid-cols-[auto_1fr] items-center gap-x-4 gap-y-2">
                      <template v-for="row in manualRows" :key="row.label">
                        <dt class="text-gray-600">{{ row.label }}</dt>
                        <dd><CopyField v-if="row.value" :value="row.value" /><span v-else class="text-gray-400">{{ t('addDevice.unknown') }}</span></dd>
                      </template>
                    </dl>
                  </details>
                </section>
              </component>

              <p class="mt-6 rounded-md bg-gray-50 p-3 text-sm text-gray-700">{{ cfg.logged_in_only ? t('addDevice.loginNoteLoggedInOnly') : t('addDevice.loginNote') }}</p>
            </template>

            <div class="mt-4 text-right">
              <button type="button" @click="emit('close')"
                class="rounded-md bg-gray-100 px-4 py-2 text-sm font-medium text-gray-900 hover:bg-gray-300">{{ t('addDevice.close') }}</button>
            </div>
          </DialogPanel>
        </div>
      </div>
    </Dialog>
  </TransitionRoot>
</template>

<script setup lang="ts">
import { Dialog, DialogPanel, DialogTitle, TransitionRoot } from '@headlessui/vue';
import { computed, onMounted, ref } from 'vue';
import { t } from '@/i18n';
import { apiRequest } from '@/utilities/http';
import CopyField from '@/components/CopyField.vue';

/** Answer of GET /api/client-config. */
interface ClientConfig {
  id_server: string | null;
  relay_server: string | null;
  api_server: string;
  key: string | null;
  config: string | null;
  client_version: string | null;
  /** The administrator's own download page, null when none is set. */
  download_page: string | null;
  logged_in_only: boolean;
}

type Platform = 'windows' | 'macos' | 'linux' | 'mobile';
const platforms: Platform[] = ['windows', 'macos', 'linux', 'mobile'];
const RELEASES = 'https://github.com/rustdesk/rustdesk/releases';

const emit = defineEmits(['close']);
const platform = ref<Platform>(guessPlatform());
const cfg = ref<ClientConfig | null>(null);
const loading = ref(true);
const loadFailed = ref(false);

onMounted(async () => {
  try {
    cfg.value = (await apiRequest<ClientConfig>('get', '/api/client-config')).data;
  } catch (error) {
    console.error(error);
    loadFailed.value = true;
  } finally {
    loading.value = false;
  }
});

/** The tab of the platform the browser runs on, Windows otherwise. */
function guessPlatform(): Platform {
  const ua = navigator.userAgent;
  if (/Android|iPhone|iPad/i.test(ua)) return 'mobile';
  if (/Mac OS X/i.test(ua)) return 'macos';
  if (/Linux/i.test(ua)) return 'linux';
  return 'windows';
}

/** Direct links to the official installers when the latest version is known, the release page otherwise. */
const downloads = computed(() => {
  const v = cfg.value?.client_version;
  const file = (name: string) => `${RELEASES}/download/${v}/rustdesk-${v}-${name}`;
  if (!v || platform.value === 'linux') return [{ label: t('addDevice.releasePage'), url: `${RELEASES}/latest` }];
  switch (platform.value) {
    case 'windows':
      return [{ label: `Windows x64 (${v})`, url: file('x86_64.exe') }, { label: 'Windows ARM64', url: file('aarch64.exe') }];
    case 'macos':
      return [{ label: `Apple silicon (${v})`, url: file('aarch64.dmg') }, { label: 'Intel', url: file('x86_64.dmg') }];
    default:
      // iOS: the App Store (see addDevice.mobileStores); Android: the APKs of the release
      return [{ label: `Android (${v})`, url: `${RELEASES}/tag/${v}` }];
  }
});

/** The name the Windows installer must have to configure itself. */
const installerName = computed(() => `rustdesk-licensed-${cfg.value?.config}.exe`);

/** The command that applies the settings to an installed client (administrator rights needed). */
const configCommand = computed(() => {
  const code = cfg.value?.config ?? '';
  switch (platform.value) {
    case 'windows':
      return `"C:\\Program Files\\RustDesk\\rustdesk.exe" --config ${code}`;
    case 'macos':
      return `sudo /Applications/RustDesk.app/Contents/MacOS/RustDesk --config ${code}`;
    default:
      return `sudo rustdesk --config ${code}`;
  }
});

/** The four values to type in Settings → Network → ID/Relay server. */
const manualRows = computed(() => [
  { label: t('addDevice.idServer'), value: cfg.value?.id_server },
  { label: t('addDevice.relayServer'), value: cfg.value?.relay_server },
  { label: t('addDevice.apiServer'), value: cfg.value?.api_server },
  { label: t('addDevice.key'), value: cfg.value?.key },
]);
</script>
