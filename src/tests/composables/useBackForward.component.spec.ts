import { mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import { useBackForward } from '@/composables/useBackForward';

const travel = vi.fn();
const Page = defineComponent({
  setup() {
    useBackForward(travel);
    return () => h('main');
  },
});

function press(nasConsole?: string) {
  window.dispatchEvent(new PopStateEvent('popstate', { state: { nasConsole } }));
}

afterEach(() => {
  vi.restoreAllMocks();
  travel.mockReset();
  window.history.replaceState(null, '');
});

it('turns the buttons of the browser into steps and stays on the page', () => {
  const go = vi.spyOn(window.history, 'go').mockImplementation(() => {});
  const push = vi.spyOn(window.history, 'pushState');
  const page = mount(Page);
  expect(push).toHaveBeenCalledTimes(2);
  expect(go).toHaveBeenLastCalledWith(-1);

  press('here');
  expect(travel).not.toHaveBeenCalled();
  press('back');
  expect(travel).toHaveBeenLastCalledWith(-1);
  expect(go).toHaveBeenLastCalledWith(1);
  press('forward');
  expect(travel).toHaveBeenLastCalledWith(1);
  expect(go).toHaveBeenLastCalledWith(-1);

  page.unmount();
  press('back');
  expect(travel).toHaveBeenCalledTimes(2);

  mount(Page).unmount();
  expect(push).toHaveBeenCalledTimes(2);
});
