<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import { useI18n } from 'vue-i18n';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { checkForAppUpdate, downloadAndInstallAppUpdate, relaunchApp } from '@/updater';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';

const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

const { t } = useI18n();
const update = shallowRef<Awaited<ReturnType<typeof checkForAppUpdate>>>(null);
const installing = ref(false);
const percent = ref(0);
const failed = ref(false);
let timer: number | undefined;

async function findUpdate(): Promise<void> {
  if (update.value) return;

  try {
    update.value = await checkForAppUpdate();
  } catch (error) {
    console.error('Update check failed.', error);
  }
}

async function install(): Promise<void> {
  if (!update.value) return;
  installing.value = true;
  failed.value = false;

  try {
    await downloadAndInstallAppUpdate(update.value, ({ downloadedBytes, contentLength }) => {
      percent.value = contentLength ? Math.round((downloadedBytes / contentLength) * 100) : 0;
    });
    await relaunchApp();
  } catch (error) {
    console.error('Update failed.', error);
    failed.value = true;
  } finally {
    installing.value = false;
  }
}

onMounted(async () => {
  timer = window.setInterval(() => void findUpdate(), CHECK_INTERVAL_MS);
  await findUpdate();

  // The app starts hidden in the tray. Only at the start, a window that opens later would take the scanner's input.
  if (update.value) await getCurrentWindow().show();
});

onBeforeUnmount(() => {
  window.clearInterval(timer);
});
</script>

<template>
  <Alert v-if="update" class="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-3">
    <AlertDescription>
      {{ failed ? t('installUpdateFailed') : `${t('updateAvailablePrefix')}${update.version}` }}
    </AlertDescription>
    <Button size="sm" :disabled="installing" @click="install">
      {{
        installing ? `${t('updating')} ${percent}%` : `${t('updateToVersion')} ${update.version}`
      }}
    </Button>
  </Alert>
</template>
