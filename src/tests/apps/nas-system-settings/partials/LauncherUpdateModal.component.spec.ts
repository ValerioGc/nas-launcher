import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import LauncherUpdateModal from '@/apps/nas-system-settings/components/LauncherUpdateModal.vue';
import { request } from '@/api/client';
import { logout } from '@/api/gateway';
import { setLocale } from '@/i18n';

const endSession = vi.fn(async () => {});

vi.mock('@/api/client', () => ({ request: vi.fn() }));
vi.mock('@/api/gateway', () => ({ logout: vi.fn() }));
vi.mock('@/stores/shellStore', () => ({ useShellStore: () => ({ endSession }) }));

const task = (detail: string, state = 'running', progress: number | null = null) => ({
  id: 'nas-update',
  detail,
  state,
  progress,
});

const installed = (launcher: string, wizard: string, updating = false) => ({
  components: [
    { component: 'launcher', currentVersion: launcher },
    { component: 'wizard', currentVersion: wizard },
  ],
  updating,
});

let respond: (path: string) => unknown;

const ENGINE = [
  {
    component: 'cipher' as const,
    currentVersion: '0.1.0',
    availableVersion: '0.2.0',
    repository: 'ValerioGc/nas-cipher',
  },
];

function mountModal(components?: typeof ENGINE) {
  return mount(LauncherUpdateModal, {
    attachTo: document.body,
    props: {
      modelValue: true,
      components: components ?? [
        {
          component: 'launcher' as const,
          currentVersion: '0.1.6',
          availableVersion: '0.2.0',
          repository: 'ValerioGc/nas-launcher',
        },
        {
          component: 'wizard' as const,
          currentVersion: '0.1.3',
          availableVersion: '0.1.4',
          repository: 'ValerioGc/nas-wizard',
        },
      ],
    },
  });
}

const text = () => document.body.textContent ?? '';
const byTestId = (id: string) => document.querySelector<HTMLElement>(`[data-testid="${id}"]`);
const planned = (id: string) =>
  [
    ...(byTestId(id)?.querySelectorAll('.component_name, .installed_version, .update_version') ??
      []),
  ]
    .map((part) => part.textContent?.trim())
    .join(' ');

beforeEach(() => {
  setActivePinia(createPinia());
  setLocale('it');
  vi.useFakeTimers();
  endSession.mockClear();
  vi.mocked(logout).mockReset().mockResolvedValue();
  vi.mocked(request)
    .mockReset()
    .mockImplementation(async (path: string) => {
      const answer = respond(path);
      if (answer instanceof Error) {
        throw answer;
      }
      return answer as never;
    });
});

afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = '';
});

async function tick() {
  await vi.advanceTimersByTimeAsync(2000);
  await flushPromises();
}

async function started() {
  respond = (path) => (path === '/launcher/updates' ? { accepted: true, task: 'nas-update' } : []);
  const wrapper = mountModal();
  byTestId('launcher_update_start')?.click();
  await flushPromises();
  return wrapper;
}

describe('LauncherUpdateModal', () => {
  it('asks first, then follows the download and the check of the package', async () => {
    respond = (path) =>
      path === '/launcher/updates' ? { accepted: true, task: 'nas-update' } : [];
    const wrapper = mountModal();
    expect(text()).toContain('nuovo accesso');
    expect(planned('launcher_update_component_wizard')).toBe('Wizard 0.1.3 0.1.4');
    expect(request).not.toHaveBeenCalled();

    byTestId('launcher_update_start')?.click();
    await flushPromises();
    expect(request).toHaveBeenCalledWith('/launcher/updates', { method: 'POST', body: '{}' });
    expect(byTestId('launcher_update_step')?.textContent).toContain('Download in corso');
    expect(planned('launcher_update_working_wizard')).toBe('Wizard 0.1.3 0.1.4');
    expect(byTestId('common_modal_close')).toBeNull();

    respond = () => [task('downloading-wizard', 'running', 45)];
    await tick();
    expect(byTestId('launcher_update_step')?.textContent).toContain(
      'Download e verifica di Wizard',
    );
    respond = () => [task('verifying', 'running', 80)];
    await tick();
    expect(byTestId('launcher_update_step')?.textContent).toContain('Verifica');
    expect(byTestId('progress_bar')?.getAttribute('value')).toBe('80');
    wrapper.unmount();
  });

  it('waits for the end of the check after the restart, then closes the session', async () => {
    const wrapper = await started();

    respond = () => [task('installing', 'done', 100)];
    await tick();
    expect(byTestId('launcher_update_step')?.textContent).toContain('Installazione e riavvio');

    // The new launcher answers before the NAS restarts, and again while it is being checked.
    respond = () => installed('0.2.0', '0.1.4', true);
    await tick();
    respond = () => new Error('down');
    await tick();
    respond = () => installed('0.2.0', '0.1.4', true);
    await tick();
    expect(endSession).not.toHaveBeenCalled();
    expect(logout).not.toHaveBeenCalled();

    respond = () => installed('0.2.0', '0.1.4');
    await tick();
    expect(endSession).toHaveBeenCalledOnce();
    expect(logout).toHaveBeenCalledOnce();
    expect(endSession.mock.invocationCallOrder[0]).toBeLessThan(
      vi.mocked(logout).mock.invocationCallOrder[0]!,
    );
    wrapper.unmount();
  });

  it('opens the login page also when the session is already gone', async () => {
    const assign = vi.fn();
    vi.stubGlobal('location', { assign });
    vi.mocked(logout).mockRejectedValue(new Error('no session'));
    const wrapper = await started();

    respond = () => new Error('down');
    await tick();
    respond = () => installed('0.2.0', '0.1.4');
    await tick();

    expect(assign).toHaveBeenCalledWith('/login');
    vi.unstubAllGlobals();
    wrapper.unmount();
  });

  it('asks again only after the previous answer', async () => {
    const wrapper = await started();
    vi.mocked(request)
      .mockClear()
      .mockImplementation(() => new Promise(() => {}));
    await tick();
    await tick();
    expect(request).toHaveBeenCalledOnce();
    wrapper.unmount();
  });

  it('goes on with the download after an answer that did not arrive', async () => {
    const wrapper = await started();

    respond = () => new Error('timeout');
    await tick();
    respond = () => installed('0.1.6', '0.1.3');
    await tick();
    respond = () => [task('downloading-wizard', 'running', 45)];
    await tick();

    expect(byTestId('launcher_update_failed')).toBeNull();
    expect(byTestId('launcher_update_step')?.textContent).toContain(
      'Download e verifica di Wizard',
    );
    wrapper.unmount();
  });

  it('says the update was rolled back when a component came back on its old version', async () => {
    const wrapper = await started();

    respond = () => [task('installing', 'done', 100)];
    await tick();
    respond = () => installed('0.1.6', '0.1.3');
    await tick();
    expect(byTestId('launcher_update_failed')).toBeNull();

    respond = () => installed('0.1.6', '0.1.3', true);
    await tick();
    respond = () => installed('0.2.0', '0.1.3');
    await tick();

    expect(byTestId('launcher_update_failed')?.textContent).toContain(
      'versione precedente ripristinata',
    );
    expect(endSession).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('does not wait for ever for an update the NAS never began', async () => {
    const wrapper = await started();
    respond = () => [task('installing', 'done', 100)];
    await tick();
    respond = () => installed('0.1.6', '0.1.3');
    for (let answer = 0; answer < 14; answer++) {
      await tick();
    }
    expect(byTestId('launcher_update_failed')).toBeNull();

    await tick();
    expect(byTestId('launcher_update_failed')).not.toBeNull();
    expect(byTestId('common_modal_close')).not.toBeNull();
    wrapper.unmount();
  });

  it('shows why the download or the check failed, and can be closed', async () => {
    respond = (path) =>
      path === '/launcher/updates' ? { accepted: true, task: 'nas-update' } : [];
    const wrapper = mountModal();
    byTestId('launcher_update_start')?.click();
    await flushPromises();

    respond = () => [task('the release published no checksum', 'failed')];
    await tick();

    expect(byTestId('launcher_update_failed')?.textContent).toContain('no checksum');
    expect(byTestId('common_modal_close')).not.toBeNull();
    wrapper.unmount();
  });

  it('updates the encryption engine alone without closing the session', async () => {
    respond = (path) =>
      path === '/launcher/updates' ? { accepted: true, task: 'nas-update' } : [];
    const wrapper = mountModal(ENGINE);
    expect(text()).toContain('la sessione attiva');
    expect(planned('launcher_update_component_cipher')).toBe('Motore di cifratura 0.1.0 0.2.0');
    byTestId('launcher_update_start')?.click();
    await flushPromises();

    respond = () => [task('installingCipher', 'running', 50)];
    await tick();
    expect(byTestId('launcher_update_step')?.textContent).toContain(
      'Installazione del motore di cifratura',
    );

    respond = () => [task('installing', 'done', 100)];
    await tick();
    expect(byTestId('launcher_update_done')?.textContent).toContain('aggiornato');
    expect(byTestId('common_modal_close')).not.toBeNull();
    expect(endSession).not.toHaveBeenCalled();
    expect(logout).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('shows a refused start at once', async () => {
    respond = () => new Error('no launcher update available');
    const wrapper = mountModal();
    byTestId('launcher_update_start')?.click();
    await flushPromises();

    expect(byTestId('launcher_update_failed')?.textContent).toContain('no launcher update');
    wrapper.unmount();
  });
});
