import { onBeforeUnmount } from 'vue';

/** Runs `action` once the calls stop for `delayMs`. The timer goes with the component. */
export function useDebounced(action: () => void, delayMs: number) {
  let timer: ReturnType<typeof setTimeout> | undefined;

  function cancel() {
    window.clearTimeout(timer);
    timer = undefined;
  }

  function schedule() {
    cancel();
    timer = setTimeout(action, delayMs);
  }

  onBeforeUnmount(cancel);

  return { schedule, cancel };
}
