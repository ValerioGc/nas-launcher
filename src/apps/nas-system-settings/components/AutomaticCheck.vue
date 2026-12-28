<script setup lang="ts">

import { t } from '@/i18n';
import { useResource } from '@/composables/useResource';
import type { AutomaticCheck } from '../types/update';

import CommonSwitch from '@/components/commons/CommonSwitch.vue';
import SettingsStatus from './SettingsStatus.vue';

const PATH = '/settings/update-check';

const { data, loading, error, busy, act } = useResource<AutomaticCheck | null>(PATH, null);

/** Shows the choice at once, and the saved one again when the NAS refuses it. */
async function save(onStart: boolean) {
  const saved = data.value;
  if (!saved) {
    return;
  }
  data.value = { onStart };
  if (!(await act(PATH, 'PUT', data.value))) {
    data.value = saved;
  }
}

</script>

<template>
  <section
    class="app_panel settings_group"
    :aria-label="t('automaticCheck')"
    data-testid="automatic_check"
  >
    <h2>{{ t('automaticCheck') }}</h2>
    <p class="muted">{{ t('automaticCheckNote') }}</p>

    <template v-if="data">
      <CommonSwitch
        :model-value="data.onStart"
        :label="t('checkOnStart')"
        :disabled="busy"
        testid="updates_on_start"
        @update:model-value="save"
      />
    </template>

    <SettingsStatus :loading="loading && !data" :error="error" />
  </section>
</template>
