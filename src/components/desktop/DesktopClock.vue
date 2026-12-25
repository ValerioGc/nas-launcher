<script setup lang="ts">

import { useClock } from '@/composables/useClock';

const props = defineProps<{ showDate?: boolean }>();

const { time, day } = useClock('long');

</script>

<template>
  <div class="desktop_clock" data-testid="desktop_clock">
    <p class="desktop_clock_time">{{ time }}</p>
    <p v-if="props.showDate" class="desktop_clock_day" data-testid="desktop_clock_day">
      {{ day }}
    </p>
  </div>
</template>

<style scoped lang="scss">

.desktop_clock {
  @extend %stack;
  gap: $space_2;
  margin-block: $space_4 $space_8;
  color: var(--desktop-ink, var(--theme-foreground));
  text-shadow: var(--desktop-ink-shadow, none);
  text-align: center;
  user-select: none;

  p {
    margin: 0;
  }
}

.desktop_clock_time {
  font-size: $desktop_clock_size;
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  letter-spacing: -0.02em;
  line-height: 1;
}

.desktop_clock_day {
  font-size: $text_large;
  font-weight: 600;

  &::first-letter {
    text-transform: uppercase;
  }
}

</style>
