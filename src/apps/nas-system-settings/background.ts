import type { CSSProperties } from 'vue';
import type { DesktopBackground } from './types/appearance';
import type { ClockPosition } from './types/general';
import { inkShadow, over, readableInk } from '@/utils/contrast';

/**
 * Local images allowed, the same ones accepted by the backend. The label is an i18n key: the
 * files are listed once, and the settings view reads the list instead of repeating it. The tone is
 * the average colour of the image, which decides the ink that is written over it.
 */
export const WALLPAPERS = [
  { file: '/wallpapers/landscape.svg', label: 'landscape', tone: '#26465c' },
  { file: '/wallpapers/waves.svg', label: 'waves', tone: '#12505f' },
  { file: '/wallpapers/aurora.svg', label: 'aurora', tone: '#16283f' },
  { file: '/wallpapers/shapes.svg', label: 'shapes', tone: '#d0dcdf' },
  { file: '/wallpapers/topography.svg', label: 'topography', tone: '#163d44' },
  { file: '/wallpapers/mesh.svg', label: 'mesh', tone: '#4f6f95' },
] as const;

function wallpaperOf(file: string) {
  return WALLPAPERS.find((wallpaper) => wallpaper.file === file) ?? WALLPAPERS[0];
}

/** The values of a background within the limits the interface draws. */
function bounded(value: DesktopBackground) {
  return {
    color: /^#[\da-f]{6}$/i.test(value.color) ? value.color : '#258ac0',
    opacity: Math.min(100, Math.max(0, value.intensity)) / 100,
    size: Math.min(100, Math.max(10, value.size)),
    angle: Math.min(360, Math.max(0, value.direction)),
  };
}

/** The centre of the ellipse of a direction, in percent. */
function ellipseCentre(angle: number) {
  return {
    x: 50 + Math.cos((angle * Math.PI) / 180) * 30,
    y: 50 + Math.sin((angle * Math.PI) / 180) * 30,
  };
}

/**
 * The pattern drawn in `tint`, with the size of its tile when it repeats. `size` is in pixels for
 * the tiles and in percent for the ellipses, `angle` in degrees.
 */
function patternLayer(
  pattern: DesktopBackground['pattern'],
  tint: string,
  size: number,
  angle: number,
): { image: string; size?: string } {
  switch (pattern) {
    case 'linear':
      return { image: `linear-gradient(${angle}deg, ${tint}, transparent)` };
    case 'dots':
      return {
        image: `radial-gradient(circle, ${tint} 18%, transparent 20%)`,
        size: `${size}px ${size}px`,
      };
    case 'rings':
      return {
        image: `repeating-radial-gradient(circle at 50% 50%, ${tint} 0 2px, transparent 2px ${size}px)`,
      };
    case 'grid':
      return {
        image:
          `repeating-linear-gradient(0deg, ${tint} 0 1px, transparent 1px ${size}px), ` +
          `repeating-linear-gradient(90deg, ${tint} 0 1px, transparent 1px ${size}px)`,
      };
    case 'stripes':
      return {
        image: `repeating-linear-gradient(${angle}deg, ${tint} 0 ${Math.round(size / 4)}px, transparent ${Math.round(size / 4)}px ${size}px)`,
      };
    default: {
      const { x, y } = ellipseCentre(angle);
      const ellipse = `radial-gradient(ellipse ${size}% ${size}% at ${x}% ${y}%, ${tint}, transparent)`;
      return pattern === 'multiple'
        ? {
            image: `${ellipse}, radial-gradient(ellipse ${size}% ${size}% at ${100 - x}% ${100 - y}%, ${tint}, transparent)`,
          }
        : { image: ellipse };
    }
  }
}

/**
 * Values come from bounded settings. Image paths are allowlisted on both sides.
 **/
export function backgroundStyle(value: DesktopBackground): CSSProperties {
  const { color, opacity, size, angle } = bounded(value);
  const alpha = Math.round(opacity * 255)
    .toString(16)
    .padStart(2, '0');

  const tint = `${color}${alpha}`;
  let backgroundImage: string;
  let backgroundSize = '100% 100%';

  //  Background mode.
  if (value.mode === 'image') {
    backgroundImage = `url("${wallpaperOf(value.image).file}")`;
    backgroundSize = 'cover';
  } else {
    const layer = patternLayer(value.pattern, tint, size, angle);
    backgroundImage = layer.image;
    backgroundSize = layer.size ?? backgroundSize;
  }

  return {
    backgroundImage,
    backgroundSize,
    backgroundPosition: 'center',
    filter: `blur(${Math.min(30, Math.max(0, value.blur))}px)`,
    opacity: value.mode === 'image' ? opacity : 1,
  };
}

/** A point of the desktop, from the top left corner, as a share of its width and height. */
interface Point {
  x: number;
  y: number;
}

/** Where the desktop is written on: the icons start at the top left, the clock has two places. */
const ICONS: Point = { x: 0.3, y: 0.2 };
const CLOCK: Record<ClockPosition, Point> = {
  top: { x: 0.5, y: 0.12 },
  bottomRight: { x: 0.85, y: 0.9 },
};

/** How much of the tint a pattern lays on a point, from 0 to 1. Repeated patterns are averaged. */
function tintAt(value: DesktopBackground, point: Point): number {
  const { angle, size } = bounded(value);
  const ellipse = (x: number, y: number) =>
    Math.max(0, 1 - Math.hypot(point.x * 100 - x, point.y * 100 - y) / size);
  const { x, y } = ellipseCentre(angle);

  switch (value.pattern) {
    case 'linear': {
      const across = Math.sin((angle * Math.PI) / 180);
      const down = -Math.cos((angle * Math.PI) / 180);
      const along = (point.x - 0.5) * across + (point.y - 0.5) * down;
      return 0.5 - along / (Math.abs(across) + Math.abs(down));
    }
    case 'stripes':
      return 0.25;
    case 'dots':
    case 'rings':
    case 'grid':
      return 0.06;
    case 'multiple':
      return 1 - (1 - ellipse(x, y)) * (1 - ellipse(100 - x, 100 - y));
    default:
      return ellipse(x, y);
  }
}

/** The ink that reads best over a point of the background, and the halo behind it. */
function inkAt(value: DesktopBackground, surface: string, point: Point) {
  const { color, opacity } = bounded(value);
  const effective =
    value.mode === 'image'
      ? over(wallpaperOf(value.image).tone, opacity, surface)
      : over(color, opacity * tintAt(value, point), surface);
  const ink = readableInk(effective);

  return { ink, shadow: inkShadow(ink) };
}

/**
 * The ink of the desktop labels and the one of the clock, each for the part of the background it
 * is written on.
 *
 * @param value - The background as it is drawn.
 * @param surface - The theme colour underneath it, as `#rrggbb`.
 * @param clock - Where the clock is.
 */
export function desktopInk(value: DesktopBackground, surface: string, clock: ClockPosition) {
  return { labels: inkAt(value, surface, ICONS), clock: inkAt(value, surface, CLOCK[clock]) };
}
