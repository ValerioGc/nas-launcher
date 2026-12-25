import { computed, ref } from 'vue';
import { useSettingsStore } from '@/apps/nas-system-settings/store';
import { formatDay, formatTime } from '@/i18n';
import { usePolling } from './usePolling';

const MINUTE_MS = 60_000;
const TICK_MS = 1000;

const currentMinute = () => Math.floor(Date.now() / MINUTE_MS);

/**
 * The time and the day to show, in the language and in the format of the general settings. They change once a minute, and a
 * page that comes back into view is right at once.
 *
 * @param style - Whether the names of the day and of the month are whole or shortened.
 */
export function useClock(style: 'long' | 'short') {
  const settings = useSettingsStore();
  const minute = ref(currentMinute());

  usePolling(() => {
    minute.value = currentMinute();
  }, ref(TICK_MS));

  return {
    time: computed(() =>
      formatTime(minute.value * MINUTE_MS, settings.general?.clockFormat ?? 'h24'),
    ),
    day: computed(() => formatDay(minute.value * MINUTE_MS, style)),
  };
}
