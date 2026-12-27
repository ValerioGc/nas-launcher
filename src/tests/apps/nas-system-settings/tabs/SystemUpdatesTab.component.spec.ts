import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import SystemUpdatesTab from '@/apps/nas-system-settings/components/tabs/SystemUpdatesTab.vue';
import { request } from '@/api/client';
import { formatDate, setLocale } from '@/i18n';
import type { SystemUpdates } from '@/apps/nas-system-settings/types/update';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

const bash = { id: 'bash', current: '5.2.37-1', version: '5.2.37-2', level: 'stable' as const };
const idle: SystemUpdates = { packages: [bash], running: null, manageable: true, checkedAt: null };

function answer(...states: SystemUpdates[]) {
  const queue = [...states];
  vi.mocked(request)
    .mockReset()
    .mockImplementation(async () => (queue.length > 1 ? queue.shift() : queue[0]) as never);
}

function mountTab() {
  return mount(SystemUpdatesTab, {
    global: { stubs: { AutomaticCheck: true, LauncherUpdates: true } },
  });
}

beforeEach(() => {
  setLocale('it');
  vi.useFakeTimers();
});

afterEach(() => vi.useRealTimers());

describe('system updates', () => {
  it('puts the automatic check before the updates', async () => {
    answer(idle);
    const wrapper = mountTab();
    await flushPromises();
    const sections = wrapper.findAll(
      'automatic-check-stub, launcher-updates-stub, [data-testid="system_updates"]',
    );

    expect(sections.map((section) => section.element.localName)).toEqual([
      'automatic-check-stub',
      'launcher-updates-stub',
      'section',
    ]);
    wrapper.unmount();
  });

  it('lists each package with the installed and the new version', async () => {
    answer(idle);
    const wrapper = mountTab();
    await flushPromises();

    const row = wrapper.get('[data-testid="system_packages_row_bash"]');
    expect(row.text()).toContain('5.2.37-1');
    expect(row.text()).toContain('5.2.37-2');
    expect(wrapper.find('[data-testid="system_updates_readonly"]').exists()).toBe(false);
    wrapper.unmount();
  });

  it('installs only the packages that were chosen', async () => {
    answer(idle, { ...idle, running: 'upgrade' });
    const wrapper = mountTab();
    await flushPromises();
    expect(
      wrapper.get('[data-testid="system_updates_apply"]').attributes('disabled'),
    ).toBeDefined();

    await wrapper.get('[data-testid="system_packages_row_bash"] input').setValue(true);
    await wrapper.get('[data-testid="system_updates_apply"]').trigger('click');
    await flushPromises();

    expect(request).toHaveBeenCalledWith('/system/updates', {
      method: 'POST',
      body: '{"ids":["bash"]}',
    });
  });

  it('selects and clears every package with one switch, counting a partial choice', async () => {
    const zlib = { ...bash, id: 'zlib1g', current: '1.3', version: '1.3.1' };
    answer({ ...idle, packages: [bash, zlib] });
    const wrapper = mountTab();
    await flushPromises();
    const all = wrapper.get('[data-testid="system_updates_all_input"]');
    const box = all.element as HTMLInputElement;
    const count = () => wrapper.get('[data-testid="system_updates_count"]').text();

    expect(box.checked).toBe(false);
    expect(count()).toBe('0 di 2 selezionati');

    await wrapper.get('[data-testid="system_packages_row_bash"] input').setValue(true);
    expect(box.checked).toBe(false);
    expect(count()).toBe('1 di 2 selezionati');

    await all.setValue(true);
    expect(box.checked).toBe(true);
    expect(count()).toBe('2 di 2 selezionati');
    await wrapper.get('[data-testid="system_updates_apply"]').trigger('click');
    expect(request).toHaveBeenCalledWith('/system/updates', {
      method: 'POST',
      body: '{"ids":["bash","zlib1g"]}',
    });
    await flushPromises();

    await all.setValue(true);
    await all.setValue(false);
    expect(count()).toBe('0 di 2 selezionati');
    expect(
      wrapper.get('[data-testid="system_updates_apply"]').attributes('disabled'),
    ).toBeDefined();
    wrapper.unmount();
  });

  it('shows the job in progress on the list and reads it again until it is over', async () => {
    answer(
      { ...idle, running: 'refresh' },
      { ...idle, running: 'refresh' },
      { packages: [], running: null, manageable: true, checkedAt: null },
    );
    const wrapper = mountTab();
    await flushPromises();

    expect(wrapper.get('[data-testid="system_updates_running"]').text()).toContain(
      'Aggiornamento dell’elenco',
    );
    expect(wrapper.get('.system_updates_list').attributes('aria-busy')).toBe('true');
    expect(
      wrapper.get('[data-testid="system_packages_row_bash"] input').attributes('disabled'),
    ).toBeDefined();
    expect(
      wrapper.get('[data-testid="system_updates_all_input"]').attributes('disabled'),
    ).toBeDefined();
    expect(
      wrapper.get('[data-testid="system_updates_refresh"]').attributes('disabled'),
    ).toBeDefined();
    expect(
      wrapper.get('[data-testid="system_updates_apply"]').attributes('disabled'),
    ).toBeDefined();

    await vi.advanceTimersByTimeAsync(3000);
    await vi.advanceTimersByTimeAsync(3000);
    await flushPromises();

    expect(wrapper.find('[data-testid="system_updates_running"]').exists()).toBe(false);
    expect(wrapper.get('[data-testid="system_updates_none"]').text()).toContain('aggiornato');
    wrapper.unmount();
  });

  it('refreshes the package list on request', async () => {
    answer({ ...idle, packages: [] });
    const wrapper = mountTab();
    await flushPromises();

    await wrapper.get('[data-testid="system_updates_refresh"]').trigger('click');
    expect(request).toHaveBeenCalledWith('/system/updates/refresh', {
      method: 'POST',
      body: '{}',
    });
    wrapper.unmount();
  });

  it('checks again with pending packages without installing them', async () => {
    const newer = { ...bash, version: '5.2.37-3' };
    const refreshing = { ...idle, running: 'refresh' as const };
    answer(idle, refreshing, refreshing, { ...idle, packages: [newer] });
    const wrapper = mountTab();
    await flushPromises();

    const button = wrapper.get('[data-testid="system_updates_refresh"]');
    expect(button.attributes('aria-label')).toBe('Controlla aggiornamenti');
    expect(button.attributes('title')).toBe('Controlla aggiornamenti');
    expect(button.attributes('disabled')).toBeUndefined();
    await button.trigger('click');
    await flushPromises();

    expect(request).toHaveBeenCalledWith('/system/updates/refresh', {
      method: 'POST',
      body: '{}',
    });
    expect(request).not.toHaveBeenCalledWith(
      '/system/updates',
      expect.objectContaining({ method: 'POST' }),
    );
    expect(button.attributes('disabled')).toBeDefined();

    await vi.advanceTimersByTimeAsync(3000);
    await flushPromises();
    expect(wrapper.get('[data-testid="system_packages_row_bash"]').text()).toContain(newer.version);
    expect(button.attributes('disabled')).toBeUndefined();
    wrapper.unmount();
  });

  it('says why nothing can be installed where the mode is not real', async () => {
    answer({ ...idle, manageable: false, packages: [] });
    const wrapper = mountTab();
    await flushPromises();

    expect(wrapper.get('[data-testid="system_updates_readonly"]').text()).toContain(
      'non disponibile in questa installazione',
    );
    expect(
      wrapper.get('[data-testid="system_updates_refresh"]').attributes('disabled'),
    ).toBeDefined();
    wrapper.unmount();
  });

  it('offers to install only when apt has something to install', async () => {
    answer({ ...idle, packages: [] });
    const wrapper = mountTab();
    await flushPromises();

    expect(wrapper.find('[data-testid="system_updates_apply"]').exists()).toBe(false);
    expect(wrapper.find('[data-testid="system_updates_refresh"]').exists()).toBe(true);
    wrapper.unmount();
  });

  it('shows when the package index was last refreshed', async () => {
    answer(idle);
    const never = mountTab();
    await flushPromises();
    expect(never.get('[data-testid="system_updates_checked"]').text()).toBe(
      'Nessun controllo eseguito',
    );
    never.unmount();

    const at = Date.UTC(2026, 11, 23, 8, 0);
    answer({ ...idle, checkedAt: at });
    const checked = mountTab();
    await flushPromises();
    expect(checked.get('[data-testid="system_updates_checked"]').text()).toBe(
      `Ultimo controllo ${formatDate(at)}`,
    );
    checked.unmount();
  });
});
