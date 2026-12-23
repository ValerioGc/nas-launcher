import { mount } from '@vue/test-utils';
import { beforeEach, expect, it } from 'vitest';
import NasComponentVersions from '@/apps/nas-system-settings/components/NasComponentVersions.vue';
import { setLocale } from '@/i18n';

beforeEach(() => setLocale('it'));

it('shows the installed version of every component and the newer one beside it', () => {
  const wrapper = mount(NasComponentVersions, {
    props: {
      testid: 'plan',
      rowTestid: 'plan_component',
      components: [
        {
          component: 'launcher',
          currentVersion: '0.9.9',
          availableVersion: '0.9.11',
          repository: 'ValerioGc/nas-launcher',
        },
        {
          component: 'wizard',
          currentVersion: null,
          availableVersion: null,
          repository: 'ValerioGc/nas-wizard',
        },
      ],
    },
  });

  const launcher = wrapper.get('[data-testid="plan_component_launcher"]');
  expect(wrapper.get('[data-testid="plan"]').element.tagName).toBe('UL');
  expect(launcher.classes()).toContain('component_outdated');
  expect(launcher.get('.component_name').text()).toBe('Launcher e interfaccia');
  expect(launcher.get('.installed_version').attributes('title')).toBe('Versione installata');
  expect(launcher.get('.installed_version').classes()).toContain('muted');
  expect(launcher.get('.update_version').text()).toBe('0.9.11');
  expect(launcher.get('.update_version').attributes('title')).toBe('Versione disponibile');
  expect(launcher.find('[data-testid="common_icon"]').exists()).toBe(true);

  const wizard = wrapper.get('[data-testid="plan_component_wizard"]');
  expect(wizard.classes()).not.toContain('component_outdated');
  expect(wizard.get('.installed_version').text()).toBe('-');
  expect(wizard.find('.update_version').exists()).toBe(false);
});

it('names the rows of the settings list by default', () => {
  const wrapper = mount(NasComponentVersions, {
    props: {
      testid: 'list',
      components: [
        {
          component: 'gateway',
          currentVersion: '0.9.5',
          availableVersion: null,
          repository: 'ValerioGc/nas-gateway',
        },
      ],
    },
  });
  const gateway = wrapper.get('[data-testid="nas_component_gateway"]');
  expect(gateway.get('.installed_version').classes()).not.toContain('muted');
});
