import type { UpdateFrequency } from '@/apps/nas-app-manager/types';

/** When the NAS looks for updates on its own. */
export interface AutomaticCheck {
  onStart: boolean;
  periodic: boolean;
  frequency: UpdateFrequency;
}

/**
 * A Debian package with a newer version available.
 */
export interface SystemPackage {
  id: string;
  current: string;
  version: string;
  level: 'security' | 'stable' | 'other';
}

/**
 * The upgrades apt offers, the job running on them if any, and whether this installation may run
 * one at all.
 */
export interface SystemUpdates {
  packages: SystemPackage[];
  running: 'refresh' | 'upgrade' | null;
  manageable: boolean;
  /** When the NAS last refreshed the package index, in milliseconds. */
  checkedAt: number | null;
}

/** A part of the NAS released on its own. */
export type NasComponent = 'launcher' | 'gateway' | 'wizard' | 'cipher';

export interface ComponentUpdate {
  component: NasComponent;
  currentVersion: string | null;
  availableVersion: string | null;
  repository: string;
}

/** The components installed on the NAS, updated together. */
export interface NasUpdates {
  components: ComponentUpdate[];
  tokenConfigured: boolean;
  /** An update is being installed, or checked after its restart. */
  updating: boolean;
  /** When the repositories were last asked for new releases, in milliseconds. */
  checkedAt: number | null;
}
