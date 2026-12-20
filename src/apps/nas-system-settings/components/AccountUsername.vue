<script setup lang="ts">

import { computed, nextTick, ref } from 'vue';
import { t } from '@/i18n';
import { changeUsername } from '@/api/account';
import { confirmPassword } from '@/api/gateway';
import type { AccountInfo } from '@/types/types';

import AlertBanner from '@/components/alerts/AlertBanner.vue';
import CommonModal from '@/components/commons/CommonModal.vue';
import CommonPasswordInput from '@/components/commons/CommonPasswordInput.vue';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';
import { passwordFailure } from '../passwordFailure';

const props = defineProps<{ account: AccountInfo }>();
const emit = defineEmits<{ changed: [account: AccountInfo] }>();

const USERNAME = /^[A-Za-z_][A-Za-z0-9._-]{2,24}$/;

const editing = ref(false);
const confirming = ref(false);
const username = ref('');
const password = ref('');
const busy = ref(false);
const failure = ref('');
const done = ref(false);
const field = ref<HTMLInputElement | null>(null);

const chosen = computed(() => username.value.trim());
const valid = computed(
  () => USERNAME.test(chosen.value) && chosen.value !== props.account.username,
);
const invalid = computed(() => chosen.value !== '' && !USERNAME.test(chosen.value));

async function edit() {
  username.value = props.account.username;
  done.value = false;
  editing.value = true;
  await nextTick();
  field.value?.select();
}

function cancel() {
  editing.value = false;
  username.value = '';
}

function ask() {
  if (!valid.value) {
    return;
  }
  password.value = '';
  failure.value = '';
  confirming.value = true;
}

async function confirm() {
  busy.value = true;
  failure.value = '';
  try {
    const code = await confirmPassword(password.value);
    emit('changed', await changeUsername(chosen.value, code));
    confirming.value = false;
    editing.value = false;
    username.value = '';
    done.value = true;
  } catch (error) {
    failure.value = passwordFailure(error);
  } finally {
    password.value = '';
    busy.value = false;
  }
}

</script>

<template>
  <div class="account_row" data-testid="account_username">
    <div class="account_row_head">
      <div class="account_row_text">
        <span class="account_row_label">{{ t('accountUsername') }}</span>
        <strong class="nas_selectable" data-testid="account_username_value">{{
          account.username
        }}</strong>
      </div>
      <button v-if="!editing" type="button" data-testid="account_username_edit" @click="edit">
        {{ t('accountUsernameEdit') }}
      </button>
    </div>

    <form v-if="editing" class="account_row_form" @submit.prevent="ask">
      <p class="muted">{{ t('accountUsernameNote') }}</p>
      <label class="settings_field">
        {{ t('accountNewUsername') }}
        <input
          ref="field"
          v-model="username"
          name="account_username"
          type="text"
          autocomplete="username"
          autocapitalize="none"
          maxlength="25"
          required
          :aria-invalid="invalid"
          aria-describedby="account_username_rules"
          data-testid="account_new_username"
        />
        <span v-if="invalid" id="account_username_rules" class="app_error" role="alert">
          {{ t('accountUsernameInvalid') }}
        </span>
        <span v-else id="account_username_rules" class="muted">
          {{ t('accountUsernameRules') }}
        </span>
      </label>
      <div class="app_toolbar settings_actions">
        <button type="button" data-testid="account_username_cancel" @click="cancel">
          {{ t('cancel') }}
        </button>
        <button
          type="submit"
          class="primary"
          :disabled="!valid"
          data-testid="account_username_save"
        >
          {{ t('save') }}
        </button>
      </div>
    </form>

    <AlertBanner v-if="done" tone="success" compact>
      {{ t('accountUsernameChanged') }}
    </AlertBanner>

    <CommonModal
      v-model="confirming"
      :title="t('accountUsernameConfirmTitle')"
      :hide-close-button="busy"
    >
      <form
        id="account_username_confirm"
        class="app_stack"
        data-testid="account_username_confirm"
        @submit.prevent="confirm"
      >
        <p class="muted">{{ t('accountUsernameConfirmNote', { name: chosen }) }}</p>
        <label class="account_confirm_field" for="account_username_password">
          {{ t('accountCurrentPassword') }}
          <CommonPasswordInput
            id="account_username_password"
            v-model="password"
            :username="account.username"
            required
            maxlength="128"
            :disabled="busy"
            data-testid="account_username_password"
          />
        </label>
        <AlertBanner v-if="failure" tone="error" compact>{{ failure }}</AlertBanner>
      </form>

      <template #footer>
        <button type="button" :disabled="busy" @click="confirming = false">
          {{ t('cancel') }}
        </button>
        <button
          type="submit"
          form="account_username_confirm"
          class="primary"
          :disabled="busy || !password"
          data-testid="account_username_confirm_save"
        >
          <CommonSpinner v-if="busy" size="small" compact />
          {{ t('confirm') }}
        </button>
      </template>
    </CommonModal>
  </div>
</template>

<style scoped lang="scss">

.account_confirm_field {
  display: grid;
  gap: $space_2;
}

</style>
