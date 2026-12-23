import { mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it } from 'vitest';
import CommonSegmented from '@/components/commons/CommonSegmented.vue';
import { setLocale } from '@/i18n';

const options = [
  { value: 'start', label: 'start', icon: '/start.svg' },
  { value: 'shutdown', label: 'shutdown' },
];

beforeEach(() => setLocale('en'));

describe('CommonSegmented', () => {
  it('shows every option translated, as a labelled group, with the chosen one pressed', () => {
    const wrapper = mount(CommonSegmented, {
      props: { options, label: 'Action', modelValue: 'shutdown', testid: 'choice' },
    });

    expect(wrapper.element.tagName).toBe('FIELDSET');
    expect(wrapper.attributes('aria-label')).toBe('Action');
    expect(wrapper.findAll('button').map((button) => button.text())).toEqual([
      'Start',
      'Shut down',
    ]);
    expect(wrapper.get('[data-testid="choice_shutdown"]').attributes('aria-pressed')).toBe('true');
    expect(wrapper.get('[data-testid="choice_start"]').attributes('aria-pressed')).toBe('false');
    expect(wrapper.findAll('[data-testid="common_icon"]')).toHaveLength(1);
  });

  it('chooses the option that is pressed', async () => {
    const wrapper = mount(CommonSegmented, {
      props: { options, label: 'Action', modelValue: 'shutdown', testid: 'choice' },
    });

    await wrapper.get('[data-testid="choice_start"]').trigger('click');
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual(['start']);
    await wrapper.get('[data-testid="choice_shutdown"]').trigger('click');
    expect(wrapper.emitted('update:modelValue')?.[1]).toEqual(['shutdown']);
  });

  it('shows only the icons with their name as tooltip, and goes back to the empty value', async () => {
    const wrapper = mount(CommonSegmented, {
      props: {
        options: [{ value: 'start', label: 'start', icon: '/start.svg' }],
        label: 'Action',
        modelValue: '',
        empty: '',
        iconOnly: true,
        testid: 'choice',
        'onUpdate:modelValue': (value: string) => wrapper.setProps({ modelValue: value }),
      },
    });
    const start = wrapper.get('[data-testid="choice_start"]');

    expect(start.text()).toBe('');
    expect(start.attributes('title')).toBe('Start');
    expect(start.attributes('aria-label')).toBe('Start');
    expect(start.get('[data-testid="common_icon"]').classes()).toEqual(
      expect.arrayContaining(['common_icon_medium']),
    );
    expect(start.get('[data-testid="common_icon"]').classes()).not.toContain('common_icon_tinted');
    await start.trigger('click');
    expect(start.attributes('aria-pressed')).toBe('true');
    await start.trigger('click');
    expect(wrapper.emitted('update:modelValue')).toEqual([['start'], ['']]);
    expect(start.attributes('aria-pressed')).toBe('false');
  });
});
