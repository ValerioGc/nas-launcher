<script setup lang="ts">

import { ref } from 'vue';
import { useResource } from '@/composables/useResource';
import { t } from '@/i18n';
import { RESET_ACTIONS } from '../resetActions';
import type { ResetAction, ResetState } from '../types/reset';

import AlertBanner from '@/components/alerts/AlertBanner.vue';
import CommonIcon from '@/components/commons/CommonIcon.vue';
import SettingsStatus from './SettingsStatus.vue';
import SystemResetModal from './SystemResetModal.vue';

const props = defineProps<{ action: ResetAction }>();

const { path, testid, icon } = RESET_ACTIONS[props.action];
const { data, loading, error } = useResource<ResetState | null>(path, null);

const confirming = ref(false);

</script>

<template>
  <section class="app_panel settings_group" :aria-label="t(action)" :data-testid="testid">
    <h2>{{ t(action) }}</h2>
    <p class="muted">{{ t(`${action}Note`) }}</p>

    <AlertBanner v-if="data?.reason" tone="info" compact :data-testid="`${testid}_unavailable`">
      {{ t(`${action}_${data.reason}`) }}
    </AlertBanner>

    <div class="app_toolbar">
      <button
        type="button"
        class="danger"
        :disabled="!data?.available"
        :data-testid="`${testid}_button`"
        @click="confirming = true"
      >
        <CommonIcon :src="icon" size="small" tinted />
        {{ t(`${action}Action`) }}
      </button>
    </div>

    <SettingsStatus :loading="loading" :error="error" />

    <SystemResetModal v-if="confirming" v-model="confirming" :action="action" />
  </section>
</template>
