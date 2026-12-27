<script setup lang="ts">

import { useClock } from '@/composables/useClock';

const props = defineProps<{ showDate?: boolean }>();

const { time, day } = useClock('short');

</script>

<template>
  <div class="header_clock" data-testid="header_clock">
    <p class="header_clock_text">
      <span class="header_clock_time">{{ time }}</span>
      <span v-if="props.showDate" class="header_clock_day">{{ day }}</span>
    </p>
  </div>
</template>

<style scoped lang="scss">

// Takes only the room the controls leave, and shows nothing when the text does not fit.
.header_clock {
  container-type: inline-size;
  flex: 1 1 0;
  max-width: $header_clock_width;
}

.header_clock_text {
  display: grid;
  justify-items: end;
  margin: 0;
  padding-right: $space_2;
  font-size: $text_small;
  font-variant-numeric: tabular-nums;
  line-height: 1.25;
  white-space: nowrap;
  user-select: none;
}

.header_clock_time {
  font-size: $text_label;
  font-weight: 600;
}

.header_clock_day {
  color: var(--surface-muted);
}

@container (max-width: #{$header_clock_min}) {
  .header_clock_text {
    display: none;
  }
}

</style>
