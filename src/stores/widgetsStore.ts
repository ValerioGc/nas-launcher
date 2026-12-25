import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { request } from '@/api/client';
import { t } from '@/i18n';
import type { WidgetSettings } from '@/types/types';

export const useWidgetsStore = defineStore('widgets', () => {
  const settings = ref<WidgetSettings | null>(null);
  const saving = ref(false);
  const error = ref('');
  const pollingMs = computed(() => (settings.value?.pollingSeconds ?? 10) * 1000);

  async function load() {
    try {
      settings.value = await request<WidgetSettings>('/settings/widgets');
      error.value = '';
    } catch {
      error.value = t('requestFailed');
    }
  }

  async function save(value: WidgetSettings) {
    saving.value = true;
    try {
      settings.value = await request<WidgetSettings>('/settings/widgets', {
        method: 'PUT',
        body: JSON.stringify(value),
      });
      error.value = '';
      return true;
    } catch {
      error.value = t('requestFailed');
      return false;
    } finally {
      saving.value = false;
    }
  }

  return { settings, saving, error, pollingMs, load, save };
});
