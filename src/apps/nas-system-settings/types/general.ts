import type { DesktopBackground } from './appearance';

export type DesktopIconSize = 'small' | 'medium' | 'large' | 'xlarge';
export type ClockPlace = 'off' | 'desktop' | 'header';

/**
 * Types for general settings.
 */
export interface GeneralSettings {
  nasName: string;
  theme: 'system' | 'light' | 'dark';
  themes: { light: string; dark: string };
  language: 'it' | 'en';
  createShortcut: boolean;
  desktopIconSize: DesktopIconSize;
  clock: ClockPlace;
  clockDate: boolean;
  accent: string;
  background: DesktopBackground;
}
