import deleteIcon from '@/assets/icons/navigation/delete.svg';
import resetIcon from '@/assets/icons/system/reset.svg';
import type { ResetAction } from './types/reset';

interface ResetActionInfo {
  path: string;
  testid: string;
  icon: string;
  /** What is deleted, as translation keys. */
  removed: string[];
  /** The setup wizard answers at the end, at the same address. */
  wizard: boolean;
}

const REMOVED = [
  'factoryResetAccount',
  'factoryResetApps',
  'factoryResetTerminal',
  'factoryResetSettings',
];

/** The texts of each action start with its name, as in `removalNote`. */
export const RESET_ACTIONS: Record<ResetAction, ResetActionInfo> = {
  factoryReset: {
    path: '/system/reset',
    testid: 'factory_reset',
    icon: resetIcon,
    removed: REMOVED,
    wizard: true,
  },
  removal: {
    path: '/system/removal',
    testid: 'removal',
    icon: deleteIcon,
    removed: ['removalComponents', ...REMOVED],
    wizard: false,
  },
};
