import { onBeforeUnmount, onMounted } from 'vue';

type Place = 'back' | 'here' | 'forward';

const placeOf = (state: unknown) => (state as { nasConsole?: Place } | null)?.nasConsole;

/**
 * Gives the back and forward buttons of the browser to `travel`. The page stays on the middle one
 * of three entries of the history and returns there after every press, so the buttons never leave
 * the console.
 */
export function useBackForward(travel: (step: -1 | 1) => void) {
  function pressed(event: PopStateEvent) {
    const place = placeOf(event.state);
    if (place === 'back') {
      travel(-1);
      window.history.go(1);
    } else if (place === 'forward') {
      travel(1);
      window.history.go(-1);
    }
  }

  onMounted(() => {
    window.addEventListener('popstate', pressed);
    // A page loaded again finds its entries still there.
    if (placeOf(window.history.state)) {
      return;
    }
    const entry = (nasConsole: Place) => ({ ...window.history.state, nasConsole });
    window.history.replaceState(entry('back'), '');
    window.history.pushState(entry('here'), '');
    window.history.pushState(entry('forward'), '');
    window.history.go(-1);
  });

  onBeforeUnmount(() => window.removeEventListener('popstate', pressed));
}
