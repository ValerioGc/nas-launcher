/**
 * The themes of each type, the first being the default of `src/styles/theme.scss`. The others have
 * their file in `src/styles/themes/<type>/_<id>.scss` and their name as `theme_<id>`.
 */
export const THEMES = {
  light: ['default', 'sand', 'lavender', 'glacier'],
  dark: ['default', 'graphite', 'midnight', 'forest'],
} as const;

export type ThemeKind = keyof typeof THEMES;

export function themeOf(kind: ThemeKind, chosen: string | undefined): string {
  return (THEMES[kind] as readonly string[]).includes(chosen ?? '')
    ? (chosen as string)
    : 'default';
}
