import type { Look, Standing } from "./types";

export const AMBER: [string, string] = ["#ffb347", "#ff7a1a"];
export const HOUSE: [string, string] = ["#f2f2f2", "#9ad0ff"];

export interface Colours {
  label: [string, string];
  marquee: [string, string];
  tint: string;
  tint2: string;
  roomStyle: string | null;
  trusted: boolean;
}

function hue(text: string): number {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i++) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return Math.abs(hash) % 360;
}

function derived(id: string): [string, string] {
  const h = hue(id);
  return [`hsl(${h} 62% 52%)`, `hsl(${(h + 40) % 360} 90% 64%)`];
}

export const ROOM_STYLES = ["versus"];

export function colours(
  id: string,
  look: Look | null | undefined,
  standing: Standing,
): Colours {
  const label = look?.label ?? derived(id);
  const trusted = standing === "trusted";
  const roomStyle =
    look?.room_style && ROOM_STYLES.includes(look.room_style)
      ? look.room_style
      : null;
  return {
    label,
    marquee: trusted ? (look?.marquee ?? label) : AMBER,
    tint: trusted ? label[0] : AMBER[0],
    tint2: trusted ? label[1] : AMBER[0],
    roomStyle,
    trusted,
  };
}

export function shortKey(fingerprint: string | null): string {
  if (!fingerprint) return "";
  return `${fingerprint.slice(0, 4)} ${fingerprint.slice(4, 8)}`;
}

export function longKey(fingerprint: string | null): string {
  if (!fingerprint) return "";
  return fingerprint.match(/.{1,4}/g)?.join(" ") ?? fingerprint;
}
