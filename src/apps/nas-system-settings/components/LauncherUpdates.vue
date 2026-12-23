<script setup lang="ts">

import { computed, ref, watch } from 'vue';
import { useResource } from '@/composables/useResource';
import { request } from '@/api/client';
import { t } from '@/i18n';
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
      <!-- With updates found, the check is repeated from the icon next to the update. -->
      <div v-if="pending.length" class="app_toolbar">
        <button
          type="button"
          :disabled="loading || checking || !repository"
          :aria-label="t('checkUpdates')"
          :title="t('checkUpdates')"
          data-testid="launcher_recheck"
          @click="check"
        >
          <CommonSpinner v-if="checking" size="small" compact />
          <CommonIcon v-else :src="refreshIcon" />
        </button>
        <button
          type="button"
          class="primary"
          :disabled="loading || checking"
          data-testid="launcher_update"
          @click="updating = true"
        >
          {{ t('updateLauncher') }}
        </button>
      </div>
      <button
        v-else
        type="button"
        :disabled="loading || checking || !repository"
        data-testid="launcher_check"
        @click="check"
      >
        <CommonSpinner v-if="checking" size="small" compact />
        {{ t('checkUpdates') }}
      </button>
    </header>

    <p class="muted">{{ t('launcherUpdatesDescription') }}</p>

    <NasComponentVersions
      v-if="data?.components.length"
      :components="data.components"
      testid="nas_components"
    />

    <p v-if="data" class="token_state" data-testid="launcher_token">
      <span class="muted">{{ t('launcherToken') }}</span>
      <CommonIcon
        :src="data.tokenConfigured ? successIcon : infoIcon"
        :label="t(data.tokenConfigured ? 'tokenConfigured' : 'tokenNotConfigured')"
        size="small"
      />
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
