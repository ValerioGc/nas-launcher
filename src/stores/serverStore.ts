import { defineStore } from 'pinia';
import { ref, watch } from 'vue';
import { request } from '@/api/client';
import type { components } from '@/types/api';

type BackendStatus = components['schemas']['BackendStatus'];

/** A short loss of the network, such as a computer waking up, is not told. */
const CONFIRM_MS = 2000;
const RETRY_MS = 5000;

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Whether the NAS answers. */
export const useServerStore = defineStore('server', () => {
  const offline = ref(false);
  /** A window of the launcher is already following a restart or a shutdown asked from here. */
  const awaited = ref(false);
  let startedAt: number | null = null;
  let checking = false;

  // The window that waited has already dealt with the restart.
  watch(awaited, () => {
    startedAt = null;
  });

  async function answers() {
    try {
      const status = await request<BackendStatus>('/status');
      if (startedAt !== null && status.started_at !== startedAt) {
        globalThis.location.reload();
      }
      startedAt = status.started_at;
      return true;
    } catch {
      return false;
    }
  }

  /**
   * Follows the NAS until it answers again. The page is loaded again only when the launcher was
   * restarted meanwhile, since the open applications may hold unsaved work.
   */
  async function check() {
    if (checking || awaited.value) {
      return;
    }
    checking = true;
    try {
      if (await answers()) {
        return;
      }
      await wait(CONFIRM_MS);
      while (!awaited.value && !(await answers())) {
        offline.value = !awaited.value;
        await wait(RETRY_MS);
      }
    } finally {
      offline.value = false;
      checking = false;
    }
  }

  return { offline, awaited, check };
});
