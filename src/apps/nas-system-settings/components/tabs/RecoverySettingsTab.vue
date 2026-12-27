<script setup lang="ts">

import { t } from '@/i18n';

import ConfigTransfer from '../ConfigTransfer.vue';
import SettingsTabLayout from '../SettingsTabLayout.vue';
import SystemReset from '../SystemReset.vue';

</script>

<template>
  <SettingsTabLayout as="section" :title="t('recovery')">
    <p class="muted">{{ t('recoveryNote') }}</p>

    <ConfigTransfer />

    <SystemReset action="factoryReset" />

    <SystemReset action="removal" />
  </SettingsTabLayout>
</template>
