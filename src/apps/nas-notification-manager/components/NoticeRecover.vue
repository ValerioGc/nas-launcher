<script setup lang="ts">

import { computed, ref } from 'vue';
import { request } from '@/api/client';
import { t } from '@/i18n';
import { failureMessage } from '@/utils/failureMessage';
import { recoverableProcess } from '../text';
import type { AppNotification } from '../types';

interface Props {
  item: AppNotification;
}

const props = defineProps<Props>();

/** A service may take its time to restart, and the launcher waits for it. */
const RESTART_WAIT_MS = 120_000;

const process = computed(() => recoverableProcess(props.item));
const busy = ref(false);
const outcome = ref('');

/** Restarts the process, unless it answers again by the time the launcher checks. */
async function recover() {
  if (!process.value || busy.value) {
    return;
  }
  busy.value = true;
  outcome.value = '';
  try {
    const result = await request<{ restarted: boolean }>(
      `/processes/${encodeURIComponent(process.value)}/recover`,
      { method: 'POST', signal: AbortSignal.timeout(RESTART_WAIT_MS) },
    );
    outcome.value = t(result.restarted ? 'processRestarted' : 'processAnswering');
  } catch (reason) {
    outcome.value = t('processRestartFailed', { reason: failureMessage(reason) });
  } finally {
    busy.value = false;
  }
}

</script>

<template>
  <span v-if="process" class="notice_recover">
    <button
      type="button"
      :disabled="busy"
      :data-testid="`notice_recover_${props.item.id}`"
      @click="recover"
    >
      {{ t('restartProcess') }}
    </button>
    <span v-if="outcome" role="status" class="muted">{{ outcome }}</span>
  </span>
</template>

<style scoped lang="scss">

.notice_recover {
  @extend %fx_base;
  flex-wrap: wrap;
  gap: $space_2;
}

</style>
