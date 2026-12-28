<script setup lang="ts">

import { computed } from 'vue';
import { t } from '@/i18n';
import { useServerStore } from '@/stores/serverStore';

import CommonModal from '@/components/commons/CommonModal.vue';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';

const server = useServerStore();
const shown = computed({
  get: () => server.offline,
  set: () => {},
});

</script>

<template>
  <CommonModal v-model="shown" :title="t('serverOfflineTitle')" hide-close-button>
    <div class="server_offline_content" role="alert" data-testid="server_offline">
      <CommonSpinner centered compact :label="t('serverOfflineWait')" />
      <p>{{ t('serverOffline') }}</p>
    </div>
  </CommonModal>
</template>

<style scoped lang="scss">

.server_offline_content {
  @extend %stack;
  gap: $space_4;
  text-align: center;

  p {
    margin: 0;
  }
}

</style>
