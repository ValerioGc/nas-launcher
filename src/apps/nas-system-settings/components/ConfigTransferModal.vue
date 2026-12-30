<script setup lang="ts">

import { computed, onMounted, ref, shallowRef } from 'vue';
import { t } from '@/i18n';
import { request } from '@/api/client';
import {
  CONFIRMATION_HEADER,
  confirmPassword,
  saveSignInPolicy,
  signInPolicy,
} from '@/api/gateway';
import type { ConfigContent, LauncherConfig } from '../types/config';
import fileIcon from '@/assets/icons/file.svg';

import AlertBanner from '@/components/alerts/AlertBanner.vue';
import ConfigAppPicker from './ConfigAppPicker.vue';
import CommonIcon from '@/components/commons/CommonIcon.vue';
import CommonModal from '@/components/commons/CommonModal.vue';
import CommonPasswordInput from '@/components/commons/CommonPasswordInput.vue';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';
import {
  appsInside,
  isEncrypted,
  NotAConfigFile,
  readConfig,
  saveConfigFile,
  withApps,
  WrongFilePassword,
  writeConfig,
} from '../configFile';
import { passwordFailure } from '../passwordFailure';

interface Props {
  mode: 'export' | 'import';
}

const props = defineProps<Props>();

const IMPORT_EFFECTS = ['configImportAddresses', 'configImportApps', 'configImportKept'] as const;

const open = defineModel<boolean>({ required: true });

const password = ref('');
const filePassword = ref('');
const fileText = ref<string | null>(null);
const fileName = ref('');
const encrypted = ref(false);
/** What the file holds, once it is open. */
const content = shallowRef<ConfigContent | null>(null);
const busy = ref(false);
const failure = ref('');
const saved = ref('');
const exportable = ref<string[]>([]);
const chosenApps = ref<string[]>([]);

onMounted(async () => {
  if (props.mode === 'export') {
    exportable.value = await request<string[]>('/system/config/apps').catch(() => []);
  }
});

const ready = computed(() => {
  if (busy.value || password.value === '') {
    return false;
  }
  if (props.mode === 'export') {
    return true;
  }

  return content.value !== null || (fileText.value !== null && filePassword.value !== '');
});

const offersApps = computed(() => props.mode === 'export' || exportable.value.length > 0);
const askFilePassword = computed(() => props.mode === 'export' || encrypted.value);

const shown = computed({
  get: () => open.value,
  set: (value: boolean) => {
    if (!busy.value) {
      open.value = value;
    }
  },
});

function failed(error: unknown) {
  if (error instanceof NotAConfigFile) {
    return t('configNotAFile');
  }
  if (error instanceof WrongFilePassword) {
    return t('configWrongFilePassword');
  }
  return passwordFailure(error);
}

function close() {
  content.value = null;
  exportable.value = [];
  chosenApps.value = [];
}

/** Reads the file and offers the applications inside, all of them chosen. */
async function openFile() {
  const text = fileText.value;
  const opened = await readConfig(text ?? '', filePassword.value);
  if (text === fileText.value) {
    content.value = opened;
    exportable.value = appsInside(opened.config);
    chosenApps.value = [...exportable.value];
  }
}

/** Opens an encrypted file as soon as its password is entered. */
async function filePasswordEntered() {
  if (props.mode === 'export' || filePassword.value === '') {
    return;
  }
  failure.value = '';
  close();
  try {
    await openFile();
  } catch (error) {
    failure.value = failed(error);
  }
}

async function chosen(event: Event) {
  failure.value = '';
  fileText.value = null;
  filePassword.value = '';
  close();
  encrypted.value = false;
  const chosenFile = (event.target as HTMLInputElement).files?.[0];
  fileName.value = chosenFile?.name ?? '';
  if (!chosenFile) {
    return;
  }
  try {
    const text = await chosenFile.text();
    encrypted.value = isEncrypted(text);
    fileText.value = text;
    if (!encrypted.value) {
      await openFile();
    }
  } catch (error) {
    failure.value = failed(error);
  }
}

/**
 * Password checked by the gateway, configuration from the launcher and sign-in rule from the
 * gateway, all encrypted here when the file has a password.
 */
async function exportConfig() {
  const code = await confirmPassword(password.value);
  const apps = chosenApps.value.length
    ? `?apps=${encodeURIComponent(chosenApps.value.join(','))}`
    : '';

  const config = await request<LauncherConfig>(`/system/config${apps}`, {
    headers: { [CONFIRMATION_HEADER]: code },
  });

  const signIn = await signInPolicy().catch(() => null);
  saved.value = saveConfigFile(await writeConfig({ config, signIn }, filePassword.value));
}

async function importConfig() {
  if (!content.value) {
    await openFile();
    // The applications just listed are still to be chosen.
    if (exportable.value.length) {
      return;
    }
  }
  if (!content.value) {
    return;
  }
  const { config, signIn } = content.value;
  const code = await confirmPassword(password.value);

  await request<LauncherConfig>('/system/config', {
    method: 'POST',
    body: JSON.stringify(withApps(config, chosenApps.value)),
    headers: { [CONFIRMATION_HEADER]: code },
  });
  if (signIn) {
    await saveSignInPolicy(signIn);
  }

  globalThis.location.reload();
}

async function submit() {
  failure.value = '';
  busy.value = true;
  try {
    if (props.mode === 'export') {
      await exportConfig();
    } else {
      await importConfig();
    }
  } catch (error) {
    failure.value = failed(error);
  } finally {
    password.value = '';
    filePassword.value = '';
    busy.value = false;
  }
}

</script>

<template>
  <CommonModal
    v-model="shown"
    :title="t(mode === 'export' ? 'configExportTitle' : 'configImportTitle')"
    :hide-close-button="busy"
  >
    <AlertBanner v-if="saved" tone="success" data-testid="config_exported">
      {{ t('configExported', { file: saved }) }}
    </AlertBanner>

    <form
      v-else
      id="config_transfer_form"
      class="app_stack"
      data-testid="config_transfer_form"
      @submit.prevent="submit"
    >
      <p v-if="mode === 'export'" class="muted">{{ t('configExportNote') }}</p>
      <AlertBanner v-else tone="warning" :title="t('configImportNote')">
        <ul class="config_import_effects">
          <li v-for="key in IMPORT_EFFECTS" :key="key">{{ t(key) }}</li>
        </ul>
      </AlertBanner>

      <div v-if="mode === 'import'" class="config_field">
        <span id="config_file_label" class="config_label">{{ t('configFile') }}</span>
        <label class="config_file" :class="{ config_file_disabled: busy }" for="config_file">
          <CommonIcon :src="fileIcon" />
          <span class="config_file_name" :class="{ muted: !fileName }">
            {{ fileName || t('configNoFile') }}
          </span>
          <span class="config_file_button">{{ t('configChooseFile') }}</span>
          <input
            id="config_file"
            class="config_file_input"
            type="file"
            accept=".json,application/json"
            aria-labelledby="config_file_label"
            aria-describedby="config_file_note"
            :disabled="busy"
            data-testid="config_file"
            @change="chosen"
          />
        </label>
        <small id="config_file_note" class="muted">{{ t('configFileHint') }}</small>
      </div>

      <div v-if="askFilePassword" class="config_field">
        <label class="config_label" for="config_file_password">
          {{ t(mode === 'export' ? 'filePasswordOptional' : 'filePassword') }}
        </label>
        <CommonPasswordInput
          id="config_file_password"
          v-model="filePassword"
          :new-password="mode === 'export'"
          :required="mode === 'import' && !content"
          maxlength="128"
          aria-describedby="config_file_password_note"
          :disabled="busy"
          data-testid="config_file_password"
          @change="filePasswordEntered"
        />
        <small id="config_file_password_note" class="muted">
          {{ t(mode === 'export' ? 'filePasswordExportNote' : 'filePasswordImportNote') }}
        </small>
      </div>

      <ConfigAppPicker
        v-if="offersApps"
        v-model="chosenApps"
        :exportable="exportable"
        :only="mode === 'import'"
        :disabled="busy"
      />

      <div class="config_field">
        <label class="config_label" for="config_password">{{ t('accountPassword') }}</label>
        <CommonPasswordInput
          id="config_password"
          v-model="password"
          username=""
          required
          maxlength="128"
          aria-describedby="config_password_note"
          :disabled="busy"
          data-testid="config_password"
        />
        <small id="config_password_note" class="muted">{{ t('configPasswordNote') }}</small>
      </div>

      <AlertBanner v-if="failure" tone="error" compact data-testid="config_failed">
        {{ failure }}
      </AlertBanner>
    </form>

    <template #footer>
      <button v-if="saved" type="button" @click="open = false">{{ t('close') }}</button>
      <template v-else>
        <button type="button" :disabled="busy" @click="open = false">{{ t('cancel') }}</button>
        <button
          type="submit"
          form="config_transfer_form"
          :class="mode === 'export' ? 'primary' : 'danger'"
          :disabled="!ready"
          data-testid="config_transfer_confirm"
        >
          <CommonSpinner v-if="busy" size="small" compact />
          {{ t(mode === 'export' ? 'configExportAction' : 'configImportAction') }}
        </button>
      </template>
    </template>
  </CommonModal>
</template>

<style scoped lang="scss">

.config_import_effects {
  @extend %bullet_list;
  --bullet-tone: var(--alert-tone);
}

.config_field {
  display: grid;
  gap: $space_2;
}

.config_label {
  font-weight: 600;
}

.config_file {
  @extend %panel_sunken;
  display: flex;
  align-items: center;
  gap: $space_3;
  padding: $space_2 $space_3;
  cursor: pointer;

  &:has(:focus-visible) {
    @include focus-ring;
  }

  &.config_file_disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }
}

.config_file_name {
  @extend %truncated_text;
  flex: 1;
  min-width: 0;
}

.config_file_button {
  @extend %button;
  flex: none;
}

.config_file_input {
  @extend %visually_hidden;
}

</style>
