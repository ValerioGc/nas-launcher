import { defineAsyncComponent, h, type AsyncComponentLoader, type Component } from 'vue';
import { t } from '@/i18n';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';
import type { AppEntry } from '@/types/types';

import appManagerLogo from './nas-app-manager/logo.svg';
import globalSearchLogo from './nas-global-search/logo.svg';
import globalSettingsLogo from './nas-system-settings/logo.svg';
import notificationManagerLogo from './nas-notification-manager/logo.svg';
import defaultLogo from './default_logo.svg';

function lazy(loader: AsyncComponentLoader): Component {
  return defineAsyncComponent({
    loader,
    loadingComponent: () => h(CommonSpinner, { size: 'huge', centered: true }),
    delay: 0,
  });
}

export const SETTINGS_APP_ID = 'nas-system-settings';

export const internalApps: Record<string, AppEntry> = {
  'nas-app-manager': {
    label: 'appManager',
    presentation: 'fullscreen',
    icon: appManagerLogo,
    source: {
      kind: 'internal',
      component: lazy(() => import('./nas-app-manager/AppManager.vue')),
    },
  },
  'nas-global-search': {
    label: 'globalSearch',
    presentation: 'modal',
    icon: globalSearchLogo,
    source: {
      kind: 'internal',
      component: defineAsyncComponent(() => import('./nas-global-search/SearchApp.vue')),
    },
  },
  'nas-notification-manager': {
    label: 'notificationManager',
    presentation: 'fullscreen',
    icon: notificationManagerLogo,
    source: {
      kind: 'internal',
      component: lazy(() => import('./nas-notification-manager/NotificationManager.vue')),
    },
  },
  [SETTINGS_APP_ID]: {
    label: 'globalSettings',
    presentation: 'fullscreen',
    icon: globalSettingsLogo,
    source: {
      kind: 'internal',
      component: lazy(() => import('./nas-system-settings/GlobalSettings.vue')),
    },
  },
};

/** The gateway forwards `/apps/<id>/` to the unix socket of the application. */
export function externalUrl(id: string): string {
  return `/apps/${encodeURIComponent(id)}/`;
}

const externalLabels: Record<string, string> = {
  'nas-system-terminal': 'systemTerminal',
  'nas-log-manager': 'logViewer',
  'nas-system-monitor': 'systemMonitor',
};

/** An id unknown to the registry is an application installed at runtime, opened in an iframe. */
function externalApp(id: string): AppEntry {
  return {
    label: externalLabels[id] ?? id,
    presentation: 'fullscreen',
    icon: defaultLogo,
    source: { kind: 'external', url: externalUrl(id) },
  };
}

export function resolveApp(id: string): AppEntry {
  return (Object.hasOwn(internalApps, id) ? internalApps[id] : undefined) ?? externalApp(id);
}

export function appIcon(id: string, packaged?: string): string {
  return packaged || resolveApp(id).icon;
}

/** Falls back to the backend text for an application the launcher does not know. */
export function appInfo(id: string, fallback: string): string {
  const entry = Object.hasOwn(internalApps, id) ? internalApps[id] : undefined;
  if (!entry) {
    return fallback;
  }

  const key = `${entry.label}Info`;
  const translated = t(key);
  return translated === key ? fallback : translated;
}

export function appLabel(id: string, fallback: string): string {
  const { label = id } = resolveApp(id);
  const translated = t(label);
  return translated === label ? fallback : translated;
}
