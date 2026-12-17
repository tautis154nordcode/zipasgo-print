import { relaunch } from '@tauri-apps/plugin-process';
import { check, type DownloadEvent, type Update } from '@tauri-apps/plugin-updater';

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'not-available'
  | 'downloading'
  | 'installed'
  | 'error';

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  date?: string;
  body?: string;
}

export interface UpdateProgress {
  downloadedBytes: number;
  contentLength: number | null;
}

export interface DownloadUpdateResult {
  downloadedBytes: number;
  contentLength: number | null;
}

/** Checks whether the configured Tauri update endpoint has an update. */
export async function checkForAppUpdate(): Promise<Update | null> {
  return check();
}

/** Maps the Tauri update object to the smaller shape the UI needs. */
export function toUpdateInfo(update: Update): UpdateInfo {
  return {
    version: update.version,
    currentVersion: update.currentVersion,
    date: update.date,
    body: update.body,
  };
}

/** Downloads and installs the update, reporting byte progress to the UI. */
export async function downloadAndInstallAppUpdate(
  update: Update,
  onProgress: (progress: UpdateProgress) => void,
): Promise<DownloadUpdateResult> {
  let downloadedBytes = 0;
  let contentLength: number | null = null;

  await update.downloadAndInstall((event: DownloadEvent) => {
    if (event.event === 'Started') {
      downloadedBytes = 0;
      contentLength = event.data.contentLength ?? null;
      onProgress({ downloadedBytes, contentLength });
      return;
    }

    if (event.event === 'Progress') {
      downloadedBytes += event.data.chunkLength;
      onProgress({ downloadedBytes, contentLength });
    }
  });

  return { downloadedBytes, contentLength };
}

/** Restarts the desktop app after the update is installed. */
export function relaunchApp(): Promise<void> {
  return relaunch();
}
