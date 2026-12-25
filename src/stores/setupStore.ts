import { defineStore } from 'pinia';
import { ref } from 'vue';
import { request } from '@/api/client';
import type { SetupPhase, SetupState } from '@/types/types';

/** The wait for the steps the launcher runs after the wizard, shown instead of the sign-in. */
export const useSetupStore = defineStore('setup', () => {
  const state = ref<SetupState | null>(null);

  async function load() {
    state.value = await request<SetupState>('/setup');
    return state.value;
  }

  /**
   * Not asked again once ready. A launcher that does not answer counts as ready, because the
   * sign-in page reports it.
   */
  async function check(): Promise<SetupPhase> {
    if (state.value?.ready) {
      return 'ready';
    }
    try {
      const current = await load();
      if (!current.completed) {
        return 'unconfigured';
      }
      return current.ready ? 'ready' : 'preparing';
    } catch {
      return 'ready';
    }
  }

  return { state, load, check };
});
