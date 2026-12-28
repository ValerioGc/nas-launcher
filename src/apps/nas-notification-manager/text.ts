import { formatDate, formatList, t } from '@/i18n';
import { appLabel } from '@/apps/registry';
import { useAppsStore } from '@/stores/appsStore';
import { localizedReason } from '@/utils/localizedReason';
import type { AppNotification } from './types';

/**
 * A time when the name ends in `At`, the name of an application, the areas with updates, a word of
 * the catalogue, or the value as it came.
 */
function localized(name: string, value: string) {
  if (name.endsWith('At') && Number.isFinite(Number(value))) {
    return formatDate(Number(value));
  }
  if (name === 'areas') {
    return formatList(value.split(',').map((area) => t(`noticeArea_${area}`)));
  }
  const app = name === 'unit' ? useAppsStore().installed.find((item) => item.id === value) : null;
  if (app) {
    return appLabel(app.id, app.name);
  }
  const key = `noticeValue_${value}`;
  const translated = t(key);
  return translated === key ? localizedReason(value) : translated;
}

const SSH_SECTION: NoticeTarget = { app: 'nas-security-center', location: '?section=ssh' };

/**
 * Where the `{link}` of a notice leads. Known by key only, so a text written by an application
 * never decides what opens.
 */
const NOTICE_LINKS: Record<string, NoticeTarget> = {
  discoveryOff: { app: 'nas-security-center', location: '?section=access' },
  sshOn: SSH_SECTION,
  sshOff: SSH_SECTION,
  sshKept: SSH_SECTION,
  sshNotClosed: SSH_SECTION,
  antivirusOutdated: { app: 'nas-antivirus' },
  updatesAvailable: { app: 'nas-system-settings', query: 'updates' },
};

export interface NoticeTarget {
  app: string;
  location?: string;
  query?: string;
}

export interface NoticeParts {
  before: string;
  link: string;
  after: string;
  target: NoticeTarget;
}

function linkLabel(item: AppNotification) {
  if (!item.key || !Object.hasOwn(NOTICE_LINKS, item.key)) {
    return undefined;
  }
  const key = `notice_${item.key}_link`;
  const label = t(key);
  return label === key ? undefined : label;
}

function translated(item: AppNotification, part: 'title' | 'message', link?: string) {
  if (!item.key) {
    return item[part];
  }

  const key = `notice_${item.key}_${part}`;
  const params = Object.fromEntries(
    Object.entries(item.params ?? {}).map(([name, value]) => [name, localized(name, value)]),
  );

  const values = link === undefined ? params : { ...params, link };
  // Some notices have a text of their own for a single item.
  const single = `${key}_one`;
  const one = item.params?.count === '1' ? t(single, values) : single;
  const text = one === single ? t(key, values) : one;
  return text === key ? item[part] : text.trim();
}

export function noticeTitle(item: AppNotification) {
  return translated(item, 'title');
}

export function noticeMessage(item: AppNotification) {
  return translated(item, 'message', linkLabel(item));
}

export function noticeParts(item: AppNotification): NoticeParts | null {
  const link = linkLabel(item);
  const target = item.key ? NOTICE_LINKS[item.key] : undefined;
  if (link === undefined || !target) {
    return null;
  }
  const [before = '', after] = translated(item, 'message', '\u0000').split('\u0000');
  return after === undefined ? null : { before, link, after, target };
}

const PROCESS = /^[\w-]{1,64}$/;

/** The process a notification offers to restart, only for one that stopped answering. */
export function recoverableProcess(item: AppNotification) {
  const process = item.key === 'processNotResponding' ? item.params?.process : undefined;
  return process && PROCESS.test(process) ? process : undefined;
}

export function hasLog(item: AppNotification) {
  return (item.tone === 'warning' || item.tone === 'error') && Boolean(item.log);
}

/** Shown at the first sign-in after they were written, since nobody saw them arrive. */
export const SIGN_IN_NOTICES: readonly string[] = ['discoveryOff'];

export function sourceLabel(source: string) {
  const key = `source_${source}`;
  const known = t(key);
  if (known !== key) {
    return known;
  }

  const installed = useAppsStore().installed.find((app) => app.id === source);
  return appLabel(source, installed?.name ?? source);
}
