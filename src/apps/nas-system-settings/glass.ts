import { contrast, over } from '@/utils/contrast';

/** The contrast WCAG asks of a text. */
const READABLE = 4.5;
/** The opacity of a window without the effect, the same of `--app-background`. */
const PLAIN = 92;
const LOWEST = 50;

interface WindowColours {
  /** What the windows are painted with, the launcher ones and those of the applications. */
  surfaces: string[];
  /** What is written on them. */
  inks: string[];
  /** What can be behind them. */
  behind: string[];
}

function readable({ surfaces, inks, behind }: WindowColours, opacity: number): boolean {
  return surfaces.every((surface) =>
    behind.every((colour) => {
      const shown = over(surface, opacity / 100, colour);
      return inks.every((ink) => contrast(ink, shown) >= READABLE);
    }),
  );
}

/** The opacity in percent for a level from 0 to 100, where 100 is the most that stays readable. */
export function windowOpacity(level: number, colours: WindowColours): number {
  let limit = 100;
  while (limit > LOWEST && readable(colours, limit - 1)) {
    limit -= 1;
  }

  const share = Math.min(100, Math.max(0, level)) / 100;
  return Math.max(limit, Math.round(PLAIN - share * (PLAIN - limit)));
}
