<!--
=========================================================
* © 2024-2026 Ronan LE MEILLAT for SCTG Development
=========================================================
This website use:
- Vite, Vue3, FontAwesome 6, TailwindCss 3
- And many others
-->
<!--
A read-only value with a Copy button. The value is shown in a monospace box that scrolls sideways when it is
long, so a settings code or a file name can be checked before it is copied.
-->
<template>
  <div class="flex items-stretch gap-2">
    <code class="min-w-0 flex-1 overflow-x-auto whitespace-nowrap rounded-md border border-gray-200 bg-gray-50 px-2 py-1.5 text-xs text-gray-800"
      data-test="copy-value">{{ props.value }}</code>
    <button type="button" @click="copy()"
      class="shrink-0 rounded-md border border-indigo-600 px-3 py-1 text-xs font-medium text-indigo-600 hover:bg-indigo-600 hover:text-white">
      {{ copied ? t('addDevice.copied') : (props.label ?? t('addDevice.copy')) }}
    </button>
  </div>
</template>

<script setup lang="ts">
import { ref } from 'vue';
import { t } from '@/i18n';

const props = defineProps<{ value: string; label?: string }>();
const copied = ref(false);

/** Copies the value; without the Clipboard API (plain http) a hidden text area and execCommand do it. */
async function copy(): Promise<void> {
  try {
    await navigator.clipboard.writeText(props.value);
  } catch {
    const area = document.createElement('textarea');
    area.value = props.value;
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    document.execCommand('copy');
    area.remove();
  }
  copied.value = true;
  setTimeout(() => (copied.value = false), 1500);
}
</script>
