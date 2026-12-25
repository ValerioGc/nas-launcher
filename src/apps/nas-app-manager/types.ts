export interface ManagedApp {
  id: string;
  name: string;
  info: string;
  system: boolean;
  version: string;
  running: boolean;
  icon?: string;
}

export interface AppOffer {
  id: string;
  name: string;
  system?: boolean;
  info: string;
  repository: string;
  logo: string;
  installedVersion: string | null;
  latestVersion: string | null;
  updateAvailable: boolean;
}

export interface ForgeCredentials {
  configured: boolean;
  packagesEnabled: boolean;
  appsManaged: boolean;
  customTokens?: string[];
}

/** The changes of the tokens of single applications, a new token or null to remove it. */
export type TokenChanges = Record<string, string | null>;

export type AppAction = 'install' | 'uninstall' | 'details';

// Only the actions that change the system state, and therefore require confirmation.
export type ManageAction = Exclude<AppAction, 'details'>;

export interface AppDetail {
  name: string;
  version: string;
  description: string;
  logo: string;
  url_repo: string;
  website: string;
}

export interface ManagerRow {
  id: string;
  name: string;
  info: string;
  system: boolean;
  version: string;
  icon: string;
  repository: string;
  latestVersion: string | null;
  updateAvailable: boolean;
}

export type ManagerEndpoint = 'installed' | 'available';
export type ManagerView = 'list' | 'preview';

export type Provider = 'github' | 'gitlab';

export const APP_CATEGORIES = ['media', 'storage', 'network', 'system', 'development'] as const;
export type AppCategory = (typeof APP_CATEGORIES)[number];

export interface CatalogueEntry {
  id: string;
  name: string;
  system?: boolean;
  info: string;
  provider: Provider;
  repository: string;
  asset: string;
  preinstall: boolean;
  logo: string;
  category: AppCategory | null;
}

export const LOGO_TYPES = ['image/svg+xml', 'image/png', 'image/jpeg', 'image/webp'];
export const LOGO_MAX_BYTES = 256 * 1024;

export type UpdateFrequency = 'hourly' | 'daily' | 'weekly';

export interface ManagerSettings {
  autoCheck: boolean;
  frequency: UpdateFrequency;
  checkOnOpen: boolean;
  updateOnOpen: boolean;
}
