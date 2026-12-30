import type { SignInPolicy, WidgetSettings } from '@/types/types';
import type { AccessRuleKind, AccessSettings } from './access';
import type { GeneralSettings } from './general';
import type { PowerSettings } from './power';
import type { AutomaticCheck } from './update';

export interface ConfigRule {
  kind: AccessRuleKind;
  value: string;
  label: string;
}

export interface ConfigShortcut {
  kind: 'app' | 'folder';
  target: string;
  name?: string | null;
}

/**
 * `apps` and `appSettings` hold the settings of the chosen applications under their identifiers, the
 * first those the launcher keeps, the second those the applications gave.
 */
export interface LauncherConfig {
  format: string;
  version: number;
  launcher: string;
  exportedAt: number;
  general: Omit<GeneralSettings, 'nasName'>;
  access: AccessSettings;
  accessRules: ConfigRule[];
  power: PowerSettings;
  automaticCheck?: AutomaticCheck | null;
  widgets: WidgetSettings;
  desktop?: ConfigShortcut[] | null;
  apps?: Record<string, unknown>;
  appSettings?: Record<string, unknown>;
}

export interface ConfigContent {
  config: LauncherConfig;
  signIn: SignInPolicy | null;
}
