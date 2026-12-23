<script setup lang="ts" generic="T extends string">

import { t } from '@/i18n';

import CommonIcon from '@/components/commons/CommonIcon.vue';

interface Option {
  value: T;
  label: string;
  icon?: string;
}

interface Props {
  options: Option[];
  label: string;
  testid?: string;
  /** Only the icons, in their own colors, with the label as tooltip and accessible name. */
  iconOnly?: boolean;
  /** The value a second press on the chosen option goes back to. */
  empty?: T;
}

const props = withDefaults(defineProps<Props>(), {
  testid: undefined,
  iconOnly: false,
  empty: undefined,
});

const model = defineModel<T>({ required: true });

function choose(value: T) {
  model.value = props.empty !== undefined && model.value === value ? props.empty : value;
}

</script>

<template>
  <fieldset class="common_segmented" :aria-label="label">
    <button
      v-for="option in options"
      :key="option.value"
      type="button"
      class="common_segmented_option"
      :aria-pressed="model === option.value"
      :aria-label="iconOnly ? t(option.label) : undefined"
      :title="iconOnly ? t(option.label) : undefined"
      :data-testid="testid && `${testid}_${option.value}`"
      @click="choose(option.value)"
    >
      <CommonIcon
        v-if="option.icon"
        :src="option.icon"
        :size="iconOnly ? 'medium' : 'small'"
        :tinted="!iconOnly"
      />
      <template v-if="!iconOnly">{{ t(option.label) }}</template>
    </button>
  </fieldset>
</template>

<style scoped lang="scss">

.common_segmented {
  @extend %fieldset_reset;
  display: flex;
  flex-wrap: wrap;
  gap: $space_2;
  padding: $space_2 * 0.5;
  border: $border_thin solid var(--surface-border);
  border-radius: $radius_control;
  background: var(--surface-sunken);

  &_option {
    @extend %button;
    flex: 1;
    border-color: transparent;
    background: transparent;
    white-space: nowrap;

    &[aria-pressed='true'] {
      border-color: var(--accent);
      background: var(--surface);
      color: var(--accent);
    }
  }
}

</style>
