<script setup lang="ts">

import { t } from '@/i18n';
import type { UpdateFrequency } from '@/apps/nas-app-manager/types';

import CommonSwitch from '@/components/commons/CommonSwitch.vue';

const FREQUENCIES: UpdateFrequency[] = ['hourly', 'daily', 'weekly'];

interface Props {
  label: string;
  testid: string;
  disabled?: boolean;
}

withDefaults(defineProps<Props>(), { disabled: false });

const enabled = defineModel<boolean>('enabled', { required: true });
const frequency = defineModel<UpdateFrequency>('frequency', { required: true });

</script>

<template>
  <div class="periodic_check">
    <CommonSwitch
      v-model="enabled"
      :label="label"
      :disabled="disabled"
      :testid="`${testid}_auto_check`"
    />
    <select
      v-model="frequency"
      name="update_frequency"
      :aria-label="t('checkFrequency')"
      :disabled="disabled || !enabled"
      :data-testid="`${testid}_frequency`"
    >
      <option v-for="value in FREQUENCIES" :key="value" :value="value">
        {{ t(`frequency_${value}`) }}
      </option>
    </select>
  </div>
</template>

<style scoped lang="scss">

.periodic_check {
  @extend %fx_between_center;
  flex-wrap: wrap;
  gap: $space_3;
}

</style>
