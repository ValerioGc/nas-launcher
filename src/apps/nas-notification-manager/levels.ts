import type { NotificationTone } from './types';

import infoIcon from '@/assets/icons/status/info.svg';
import successIcon from '@/assets/icons/status/success.svg';
import warningIcon from '@/assets/icons/status/warning.svg';
import errorIcon from '@/assets/icons/status/error.svg';

/** The levels of a notification, the same in the menu of the header and in the application. */
export const LEVELS: { value: NotificationTone; label: string; icon: string }[] = [
  { value: 'info', label: 'info', icon: infoIcon },
  { value: 'success', label: 'success', icon: successIcon },
  { value: 'warning', label: 'warning', icon: warningIcon },
  { value: 'error', label: 'error', icon: errorIcon },
];

export function isLevel(value: string): value is NotificationTone {
  return LEVELS.some((level) => level.value === value);
}
