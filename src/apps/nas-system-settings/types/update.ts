import type { UpdateFrequency } from '@/apps/nas-app-manager/types';

export interface AutomaticCheck {
  onStart: boolean;
  periodic: boolean;
  frequency: UpdateFrequency;
}

export interface SystemPackage {
  id: string;
  current: string;
  version: string;
  level: 'security' | 'stable' | 'other';
}

export interface SystemUpdates {
  packages: SystemPackage[];
  running: 'refresh' | 'upgrade' | null;
  manageable: boolean;
  /** When the NAS last refreshed the package index, in milliseconds. */
  checkedAt: number | null;
}

export type NasComponent = 'launcher' | 'gateway' | 'wizard' | 'cipher';

export interface ComponentUpdate {
  component: NasComponent;
  currentVersion: string | null;
  availableVersion: string | null;
  repository: string;
}

export interface NasUpdates {
  components: ComponentUpdate[];
  tokenConfigured: boolean;
  /** An update is being installed, or checked after its restart. */
  updating: boolean;
  /** When the repositories were last asked for new releases, in milliseconds. */
  checkedAt: number | null;
}
