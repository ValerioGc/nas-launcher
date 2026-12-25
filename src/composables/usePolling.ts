import { onBeforeUnmount, onMounted, watch, type Ref } from 'vue';

/** Repeats `action` while the page is visible, and at once when it comes back into view. */
export function usePolling(action: () => void, intervalMs: Ref<number>) {
  let timer: ReturnType<typeof setInterval> | undefined;

  const visible = () => document.visibilityState === 'visible';

  function stop() {
    if (timer !== undefined) {
      clearInterval(timer);
      timer = undefined;
    }
  }

  function start() {
    stop();

    timer = setInterval(() => {
      if (visible()) {
        action();
      }
    }, intervalMs.value);
  }

  function resume() {
    if (visible()) {
      action();
      start();
    }
  }

  onMounted(() => {
    start();
    document.addEventListener('visibilitychange', resume);
  });

  watch(intervalMs, start);

  onBeforeUnmount(() => {
    stop();
    document.removeEventListener('visibilitychange', resume);
  });

  return { start, stop };
}
