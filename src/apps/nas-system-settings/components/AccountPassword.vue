<script setup lang="ts">

import { computed, nextTick, ref } from 'vue';
import { t } from '@/i18n';
import { changePassword } from '@/api/account';
import { confirmPassword } from '@/api/gateway';

import AlertBanner from '@/components/alerts/AlertBanner.vue';
import CommonPasswordInput from '@/components/commons/CommonPasswordInput.vue';
import { passwordFailure } from '../passwordFailure';

const props = withDefaults(defineProps<{ username?: string }>(), { username: '' });

const editing = ref(false);
const current = ref('');
const next = ref('');
const repeated = ref('');
const busy = ref(false);
const failure = ref('');
const done = ref(false);
const form = ref<HTMLFormElement | null>(null);

const mismatch = computed(() => Boolean(repeated.value) && next.value !== repeated.value);
const valid = computed(
  () => next.value.length >= 8 && next.value.length <= 128 && next.value === repeated.value,
);

function clear() {
  current.value = '';
  next.value = '';
  repeated.value = '';
}

async function edit() {
  done.value = false;
  failure.value = '';
  editing.value = true;
  await nextTick();
  form.value?.querySelector<HTMLInputElement>('input:not([aria-hidden="true"])')?.focus();
}

function cancel() {
  editing.value = false;
  failure.value = '';
  clear();
}

async function submit() {
  busy.value = true;
  failure.value = '';
  try {
    const code = await confirmPassword(current.value);
    await changePassword(next.value, code);
    clear();
    editing.value = false;
    done.value = true;
  } catch (error) {
    current.value = '';
    failure.value = passwordFailure(error);
  } finally {
    busy.value = false;
  }
}

</script>

<template>
  <div class="account_row" data-testid="account_password">
    <div class="account_row_head">
      <div class="account_row_text">
        <span class="account_row_label">{{ t('accountPasswordTitle') }}</span>
        <strong aria-hidden="true">••••••••</strong>
      </div>
      <button v-if="!editing" type="button" data-testid="account_password_edit" @click="edit">
        {{ t('accountPasswordEdit') }}
      </button>
    </div>

    <form
      v-if="editing"
      ref="form"
      class="account_row_form"
      :aria-label="t('accountPasswordEdit')"
      @submit.prevent="submit"
    >
      <div class="settings_fields">
        <label class="settings_field settings_full" for="account_current_password">
          {{ t('accountCurrentPassword') }}
          <CommonPasswordInput
            id="account_current_password"
            v-model="current"
            :username="props.username"
            required
            maxlength="128"
            :disabled="busy"
            data-testid="account_current_password"
          />
        </label>

        <label class="settings_field" for="account_new_password">
          {{ t('passwordRecoveryNew') }}
          <CommonPasswordInput
            id="account_new_password"
            v-model="next"
            new-password
            required
            minlength="8"
            maxlength="128"
            :disabled="busy"
            data-testid="account_new_password"
          />
          <span class="muted">{{ t('fieldLength', { min: 8, max: 128 }) }}</span>
        </label>

        <label class="settings_field" for="account_repeat_password">
          {{ t('passwordRecoveryRepeat') }}
          <CommonPasswordInput
            id="account_repeat_password"
            v-model="repeated"
            new-password
            required
            maxlength="128"
            :disabled="busy"
            data-testid="account_repeat_password"
          />
        </label>
      </div>
      <AlertBanner v-if="mismatch" tone="warning" compact>
        {{ t('passwordRecoveryMismatch') }}
      </AlertBanner>
      <AlertBanner v-if="failure" tone="error" compact>{{ failure }}</AlertBanner>
      <div class="app_toolbar settings_actions">
        <button
          type="button"
          :disabled="busy"
          data-testid="account_password_cancel"
          @click="cancel"
        >
          {{ t('cancel') }}
        </button>
        <button
          type="submit"
          class="primary"
          :disabled="busy || !valid || !current"
          data-testid="account_password_save"
        >
          {{ t('save') }}
        </button>
      </div>
    </form>

    <AlertBanner v-if="done" tone="success" compact>{{ t('accountPasswordChanged') }}</AlertBanner>
  </div>
</template>
