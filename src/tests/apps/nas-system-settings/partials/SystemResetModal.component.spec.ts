import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import SystemResetModal from '@/apps/nas-system-settings/components/SystemResetModal.vue';
import { request } from '@/api/client';
import { confirmPassword, LoginThrottled, PasswordRefused } from '@/api/gateway';
import { setLocale } from '@/i18n';
import type { ResetAction } from '@/apps/nas-system-settings/types/reset';

vi.mock('@/api/client', () => ({ request: vi.fn() }));
vi.mock('@/api/gateway', async (original) => ({
  ...(await original<typeof import('@/api/gateway')>()),
  confirmPassword: vi.fn(),
}));

const text = () => document.body.textContent ?? '';
const byTestId = (id: string) => document.querySelector<HTMLElement>(`[data-testid="${id}"]`);

function mountModal(action: ResetAction = 'factoryReset') {
  return mount(SystemResetModal, { attachTo: document.body, props: { modelValue: true, action } });
}

async function confirmWith(password: string, testid = 'factory_reset') {
  const input = byTestId(`${testid}_password`) as HTMLInputElement;
  input.value = password;
  input.dispatchEvent(new Event('input'));
  await flushPromises();
  byTestId(`${testid}_confirm`)?.click();
  await flushPromises();
}

beforeEach(() => {
  setActivePinia(createPinia());
  setLocale('it');
  vi.useFakeTimers();
  vi.mocked(request).mockReset();
  vi.mocked(confirmPassword).mockReset().mockResolvedValue('c0de');
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.innerHTML = '';
});

describe('SystemResetModal', () => {
  it('lists what goes and what stays, and needs the password', async () => {
    const wrapper = mountModal();
    await flushPromises();

    expect([...document.querySelectorAll('li')].map((item) => item.textContent?.trim())).toEqual([
      'Account, sessioni e regole di accesso',
      'Applicazioni installate, con i relativi dati e impostazioni',
      'Utente del terminale e relativa cartella home',
      'Impostazioni del launcher, catalogo delle applicazioni e token delle release',
    ]);
    expect(text()).toContain('Dati eliminati definitivamente');
    expect(text()).toContain('I dischi dati e i relativi file restano invariati');
    expect(byTestId('factory_reset_confirm')?.hasAttribute('disabled')).toBe(true);
    expect(request).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('sends the password, then waits for the wizard and goes to it', async () => {
    const assign = vi.fn();
    vi.stubGlobal('location', { assign });
    const fetch = vi.fn().mockRejectedValue(new Error('down'));
    vi.stubGlobal('fetch', fetch);
    vi.mocked(request).mockResolvedValue({ available: true, reason: null });
    const wrapper = mountModal();
    await flushPromises();

    await confirmWith('long enough');
    expect(confirmPassword).toHaveBeenCalledWith('long enough');
    expect(request).toHaveBeenCalledWith('/system/reset', {
      method: 'POST',
      body: '{}',
      headers: { 'X-NAS-Confirmation': 'c0de' },
    });
    expect(byTestId('factory_reset_running')?.textContent).toContain(
      'Ripristino di fabbrica in corso',
    );
    expect(byTestId('common_modal_close')).toBeNull();

    await vi.advanceTimersByTimeAsync(2000);
    expect(assign).not.toHaveBeenCalled();

    fetch.mockResolvedValue({ ok: true });
    await vi.advanceTimersByTimeAsync(2000);
    await flushPromises();
    expect(fetch).toHaveBeenCalledWith('/api/wizard', expect.anything());
    expect(assign).toHaveBeenCalledWith('/');
    wrapper.unmount();
  });

  it('says when the reset unit refused to start, and can then be closed', async () => {
    const assign = vi.fn();
    vi.stubGlobal('location', { assign });
    const state = { available: true, reason: null, running: false, failed: true };
    const fetch = vi.fn((url: string) =>
      url === '/api/system/reset'
        ? Promise.resolve({ ok: true, json: () => Promise.resolve(state) })
        : Promise.reject(new Error('down')),
    );
    vi.stubGlobal('fetch', fetch);
    vi.mocked(request).mockResolvedValue({ ...state, failed: false });
    const wrapper = mountModal();
    await flushPromises();

    await confirmWith('long enough');
    expect(byTestId('factory_reset_running')).not.toBeNull();
    await vi.advanceTimersByTimeAsync(2000);
    await flushPromises();

    expect(byTestId('factory_reset_refused')?.textContent).toContain('non avviato');
    expect(byTestId('factory_reset_running')).toBeNull();
    expect(byTestId('common_modal_close')).not.toBeNull();
    expect(assign).not.toHaveBeenCalled();
    byTestId('factory_reset_close')?.click();
    await flushPromises();
    expect(wrapper.emitted('update:modelValue')).toEqual([[false]]);
    wrapper.unmount();
  });

  it('keeps waiting while the launcher does not answer or the reset goes on', async () => {
    const state = { available: true, reason: null, running: true, failed: false };
    vi.stubGlobal(
      'fetch',
      vi.fn((url: string) =>
        url === '/api/system/reset'
          ? Promise.resolve({ ok: true, json: () => Promise.resolve(state) })
          : Promise.reject(new Error('down')),
      ),
    );
    vi.mocked(request).mockResolvedValue(state);
    const wrapper = mountModal();
    await flushPromises();

    await confirmWith('long enough');
    await vi.advanceTimersByTimeAsync(4000);
    await flushPromises();

    expect(byTestId('factory_reset_running')).not.toBeNull();
    expect(byTestId('factory_reset_refused')).toBeNull();
    expect(byTestId('common_modal_close')).toBeNull();
    wrapper.unmount();
  });

  it.each([
    [new PasswordRefused('wrong password'), 'La password non è corretta.'],
    [new LoginThrottled('too many'), 'Troppi tentativi non riusciti'],
  ])('stays open on a refused password and says why: %s', async (refusal, reason) => {
    vi.mocked(confirmPassword).mockRejectedValue(refusal);
    const wrapper = mountModal();
    await flushPromises();

    await confirmWith('not the one');

    expect(byTestId('factory_reset_failed')?.textContent).toContain(reason);
    expect(request).not.toHaveBeenCalled();
    expect((byTestId('factory_reset_password') as HTMLInputElement).value).toBe('');
    expect(byTestId('common_modal_close')).not.toBeNull();
    wrapper.unmount();
  });

  it('shows why the launcher refused the reset', async () => {
    vi.mocked(request).mockRejectedValue(new Error('the reset did not start'));
    const wrapper = mountModal();
    await flushPromises();

    await confirmWith('long enough');

    expect(byTestId('factory_reset_failed')?.textContent).toContain('the reset did not start');
    wrapper.unmount();
  });

  it('warns about the network before a removal, then waits without looking for the wizard', async () => {
    const state = { available: true, reason: null, running: true, failed: false };
    const answers = vi.fn(() =>
      Promise.resolve({ ok: true, json: () => Promise.resolve({ ...state }) }),
    );
    vi.stubGlobal('fetch', answers);
    vi.mocked(request).mockResolvedValue(state);
    const wrapper = mountModal('removal');
    await flushPromises();
    expect(text()).toContain('Launcher, gateway, motore di cifratura e configurazione guidata');
    expect(text()).toContain('la connessione può interrompersi fino al riavvio');
    expect(text()).toContain('Le chiavi di cifratura restano sul sistema');

    await confirmWith('long enough', 'removal');
    expect(request).toHaveBeenCalledWith(
      '/system/removal',
      expect.objectContaining({ method: 'POST', headers: { 'X-NAS-Confirmation': 'c0de' } }),
    );
    await vi.advanceTimersByTimeAsync(2000);
    await flushPromises();
    expect(answers.mock.calls).toEqual([['/api/system/removal', expect.anything()]]);
    expect(byTestId('removal_running')?.textContent).toContain('Disinstallazione in corso');

    state.failed = true;
    await vi.advanceTimersByTimeAsync(2000);
    await flushPromises();
    expect(byTestId('removal_refused')?.textContent).toContain('nessun dato rimosso');
    expect(byTestId('removal_close')).not.toBeNull();
    wrapper.unmount();
  });
});
