<script setup lang="ts">

import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { t } from '@/i18n';
import { request } from '@/api/client';
import { CONFIRMATION_HEADER, confirmPassword } from '@/api/gateway';
import { usePolling } from '@/composables/usePolling';
import { useServerStore } from '@/stores/serverStore';
import { RESET_ACTIONS } from '../resetActions';
import type { ResetAction, ResetState } from '../types/reset';

import AlertBanner from '@/components/alerts/AlertBanner.vue';
import CommonModal from '@/components/commons/CommonModal.vue';
import CommonPasswordInput from '@/components/commons/CommonPasswordInput.vue';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';
import { passwordFailure } from '../passwordFailure';

const props = defineProps<{ action: ResetAction }>();
const open = defineModel<boolean>({ required: true });

const POLL_MS = 2000;
const { path, testid, removed, wizard } = RESET_ACTIONS[props.action];

type Phase = 'confirm' | 'sending' | 'running' | 'refused';

const phase = ref<Phase>('confirm');
const password = ref('');
const failure = ref('');

const server = useServerStore();
watch(phase, (current) => {
  server.awaited = current === 'running';
});
onBeforeUnmount(() => {
  server.awaited = false;
});

const closable = computed(() => phase.value === 'confirm' || phase.value === 'refused');
const shown = computed({
  get: () => open.value,
  set: (value: boolean) => {
    if (closable.value) {
      if (!value) {
        phase.value = 'confirm';
      }
      open.value = value;
    }
  },
});

async function reset() {
  failure.value = '';
  phase.value = 'sending';
  try {
    const code = await confirmPassword(password.value);
    await request<ResetState>(path, {
      method: 'POST',
      body: '{}',
      headers: { [CONFIRMATION_HEADER]: code },
    });
    phase.value = 'running';
  } catch (error) {
    failure.value = passwordFailure(error);
    phase.value = 'confirm';
  } finally {
    password.value = '';
  }
}

/** The wizard takes the same address. A plain fetch, since nothing is signed in any more. */
async function waitForWizard() {
  try {
    const answer = await fetch('/api/wizard', { signal: AbortSignal.timeout(POLL_MS) });
    if (answer.ok) {
      globalThis.location.assign('/');
    }
  } catch {
    // Nobody answers yet.
  }
}

/** Once the work goes on the launcher stops, so only an answer that says it failed counts. */
async function checkReset() {
  try {
    const answer = await fetch(`/api${path}`, { signal: AbortSignal.timeout(POLL_MS) });
    const state: unknown = answer.ok ? await answer.json() : null;
    if (typeof state === 'object' && state !== null && 'failed' in state && state.failed === true) {
      phase.value = 'refused';
    }
  } catch {
    // The launcher is stopping, or already gone.
  }
}

usePolling(
  () => {
    if (phase.value === 'running') {
      if (wizard) {
        waitForWizard();
      }
      checkReset();
    }
  },
  computed(() => POLL_MS),
);

</script>

<template>
  <CommonModal v-model="shown" :title="t(`${action}Title`)" :hide-close-button="!closable">
    <AlertBanner
      v-if="phase === 'refused'"
      tone="error"
      aria-live="polite"
      :data-testid="`${testid}_refused`"
    >
      {{ t(`${action}Refused`) }}
    </AlertBanner>

    <div v-else-if="phase === 'running'" class="system_reset_waiting" aria-live="polite">
      <CommonSpinner size="small" compact />
      <p :data-testid="`${testid}_running`">{{ t(`${action}Running`) }}</p>
    </div>

    <form
      v-else
      :id="`${testid}_form`"
      class="app_stack"
      :data-testid="`${testid}_form`"
      @submit.prevent="reset"
    >
      <p class="muted">{{ t(`${action}Intro`) }}</p>
      <AlertBanner tone="warning" :title="t(`${action}Removes`)">
        <ul class="system_reset_list">
          <li v-for="key in removed" :key="key">{{ t(key) }}</li>
        </ul>
      </AlertBanner>
      <AlertBanner v-if="action === 'removal'" tone="warning">
        {{ t('removalNetwork') }}
      </AlertBanner>
      <AlertBanner tone="info" :title="t('factoryResetKeepsTitle')">
        {{ t(`${action}Keeps`) }}
      </AlertBanner>

      <div class="system_reset_field">
        <label :for="`${testid}_password`">{{ t('accountPassword') }}</label>
        <CommonPasswordInput
          :id="`${testid}_password`"
          v-model="password"
          username=""
          required
          maxlength="128"
          :aria-describedby="`${testid}_password_note`"
          :disabled="phase === 'sending'"
          :data-testid="`${testid}_password`"
        />
        <small :id="`${testid}_password_note`" class="muted">
          {{ t(`${action}PasswordNote`) }}
        </small>
      </div>

      <AlertBanner v-if="failure" tone="error" compact :data-testid="`${testid}_failed`">
        {{ failure }}
      </AlertBanner>
    </form>

    <template v-if="phase === 'refused'" #footer>
      <button type="button" :data-testid="`${testid}_close`" @click="shown = false">
        {{ t('close') }}
      </button>
    </template>
    <template v-else-if="phase !== 'running'" #footer>
      <button type="button" :disabled="phase === 'sending'" @click="open = false">
        {{ t('cancel') }}
      </button>
      <button
        type="submit"
        :form="`${testid}_form`"
        class="danger"
        :disabled="!password || phase === 'sending'"
        :data-testid="`${testid}_confirm`"
      >
        <CommonSpinner v-if="phase === 'sending'" size="small" compact />
        {{ t(`${action}Confirm`) }}
      </button>
    </template>
  </CommonModal>
</template>

<style scoped lang="scss">

.system_reset_list {
  @extend %bullet_list;
  --bullet-tone: var(--alert-tone);
}

.system_reset_field {
  display: grid;
  gap: $space_2;

  label {
    font-weight: 600;
  }
}

.system_reset_waiting {
  @extend %fx_base;
  gap: $space_3;
}

</style>
