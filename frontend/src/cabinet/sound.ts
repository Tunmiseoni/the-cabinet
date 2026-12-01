const STORAGE_KEY = "cabinet.sound";

let context: AudioContext | null = null;
let enabled = readEnabled();

function readEnabled(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) !== "off";
  } catch {
    return true;
  }
}

export function soundOn(): boolean {
  return enabled;
}

export function setSound(on: boolean): void {
  enabled = on;
  try {
    localStorage.setItem(STORAGE_KEY, on ? "on" : "off");
  } catch {
    // per-viewer convenience only
  }
  if (on) sfx.select();
}

export function unlockAudio(): void {
  if (context) {
    if (context.state === "suspended") void context.resume();
    return;
  }
  try {
    context = new AudioContext();
  } catch {
    context = null;
  }
}

function tone(
  freq: number,
  start: number,
  duration: number,
  type: OscillatorType = "square",
  volume = 0.05,
): void {
  if (!enabled || !context) return;
  try {
    const at = context.currentTime + start;
    const oscillator = context.createOscillator();
    const gain = context.createGain();
    oscillator.type = type;
    oscillator.frequency.setValueAtTime(freq, at);
    gain.gain.setValueAtTime(volume, at);
    gain.gain.exponentialRampToValueAtTime(0.0001, at + duration);
    oscillator.connect(gain).connect(context.destination);
    oscillator.start(at);
    oscillator.stop(at + duration + 0.02);
  } catch {
    // sound is decoration
  }
}

export const sfx = {
  move: () => tone(720, 0, 0.045),
  select: () => {
    tone(660, 0, 0.05);
    tone(990, 0.05, 0.08);
  },
  back: () => {
    tone(520, 0, 0.05);
    tone(340, 0.05, 0.09);
  },
  coin: () => {
    tone(988, 0, 0.07, "square", 0.06);
    tone(1319, 0.07, 0.45, "square", 0.06);
  },
  deny: () => tone(150, 0, 0.16, "sawtooth", 0.04),
};
