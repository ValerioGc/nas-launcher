<script setup lang="ts">

import { computed, ref, watch } from 'vue';
import { useResource } from '@/composables/useResource';
import { request } from '@/api/client';
import { formatDate, t } from '@/i18n';
import type { NasUpdates } from '../types/update';

import LauncherUpdateModal from './LauncherUpdateModal.vue';
import NasComponentVersions from './NasComponentVersions.vue';
import SettingsStatus from './SettingsStatus.vue';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';
import CommonIcon from '@/components/commons/CommonIcon.vue';
import successIcon from '@/assets/icons/status/success.svg';
import infoIcon from '@/assets/icons/status/info.svg';
import refreshIcon from '@/assets/icons/system/refresh.svg';
import { failureMessage } from '@/utils/failureMessage';

const { data, loading, error, load } = useResource<NasUpdates | null>('/launcher/updates', null);

const checking = ref(false);
const checkError = ref('');
const updating = ref(false);

const repository = computed(
  () => data.value?.components.find((item) => item.component === 'launcher')?.repository ?? '',
);

const pending = computed(
  () => data.value?.components.filter((item) => item.availableVersion) ?? [],
);

const checkedAt = computed(() =>
  data.value?.checkedAt
    ? t('lastCheck', { when: formatDate(data.value.checkedAt) })
    : t('neverChecked'),
);

const token = computed(() =>
  data.value?.tokenConfigured
    ? { icon: successIcon, state: t('launcherTokenSet'), hint: t('launcherTokenSetHint') }
    : { icon: infoIcon, state: t('launcherTokenMissing'), hint: t('launcherTokenMissingHint') },
);

// An update of the engine alone ends without a new sign-in, and the list shows its new version.
watch(updating, (open) => {
  if (!open) {
    void load();
  }
});

/**
 * Asks the repository of every component for its latest release.
 */
async function check() {
  checking.value = true;
  checkError.value = '';
  try {
    await request<NasUpdates>('/launcher/updates/check', { method: 'POST', body: '{}' });
    await load();
  } catch (error_) {
    checkError.value = failureMessage(error_);
  } finally {
    checking.value = false;
  }
}

</script>

<template>
  <section
    class="app_panel settings_group"
    :aria-label="t('launcherUpdates')"
    data-testid="launcher_updates"
  >
    <header class="settings_heading">
      <h2>{{ t('launcherUpdates') }}</h2>
      <div class="app_toolbar">
        <button
          type="button"
          :disabled="loading || checking || !repository"
          :aria-label="t('checkUpdates')"
          :title="t('checkUpdates')"
          data-testid="launcher_check"
          @click="check"
        >
          <CommonSpinner v-if="checking" size="small" compact />
          <CommonIcon v-else :src="refreshIcon" />
        </button>
        <button
          v-if="pending.length"
          type="button"
          class="primary"
          :disabled="loading || checking"
          data-testid="launcher_update"
          @click="updating = true"
        >
          {{ t('updateLauncher') }}
        </button>
      </div>
    </header>

    <p v-if="data" class="muted" data-testid="launcher_checked">{{ checkedAt }}</p>

    <NasComponentVersions
      v-if="data?.components.length"
      :components="data.components"
      testid="nas_components"
    />

    <p v-if="data" class="token_state" :title="token.hint" data-testid="launcher_token">
      <span class="muted">{{ t('launcherToken') }}</span>
      <CommonIcon :src="token.icon" size="small" />
      <span data-testid="launcher_token_state">{{ token.state }}</span>
      <span class="visually_hidden">{{ token.hint }}</span>
    </p>

    <SettingsStatus :loading="loading" :error="error || checkError" />

    <p v-if="data && !repository" class="muted" data-testid="launcher_no_source">
      {{ t('launcherNoRepository') }}
    </p>

    <LauncherUpdateModal
      v-if="updating && pending.length"
      v-model="updating"
      :components="pending"
    />
  </section>
</template>

<style scoped lang="scss">

.token_state {
  display: flex;
  align-items: center;
  gap: $space_2;
  margin: 0;
}

</style>
