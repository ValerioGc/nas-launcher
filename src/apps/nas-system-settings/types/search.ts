export type SettingsSection = 'general' | 'account' | 'network' | 'power' | 'updates' | 'recovery';

export interface SettingsEntry {
  section: SettingsSection;
  label: string;
}
