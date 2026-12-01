import { useEffect, useRef } from "react";
import type { Face } from "./controls";
import { unlockAudio } from "./sound";

export interface InputHandlers {
  press: (face: Face) => void;
  move: (step: -1 | 1) => void;
  moveVertical: (step: -1 | 1) => void;
  screen: (step: -1 | 1) => void;
  screenAt: (index: number) => void;
  toggleSound: () => void;
  settings: () => void;
  gamepad: () => void;
}

const AXIS = 0.6;

function typing(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.isContentEditable ||
    ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)
  );
}

export function useCabinetInput(handlers: InputHandlers): void {
  const ref = useRef(handlers);
  ref.current = handlers;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === ",") {
        event.preventDefault();
        ref.current.settings();
        return;
      }
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      if (typing(event.target)) {
        if (event.key === "Escape") (event.target as HTMLElement).blur();
        return;
      }
      unlockAudio();
      const on = ref.current;
      const onButton =
        event.target instanceof HTMLElement && event.target.closest("button");
      switch (event.key) {
        case "ArrowLeft":
          event.preventDefault();
          on.move(-1);
          return;
        case "ArrowRight":
          event.preventDefault();
          on.move(1);
          return;
        case "ArrowUp":
          event.preventDefault();
          on.moveVertical(-1);
          return;
        case "ArrowDown":
          event.preventDefault();
          on.moveVertical(1);
          return;
        case "Enter":
        case " ":
          if (onButton) return;
          event.preventDefault();
          on.press("A");
          return;
        case "Escape":
          event.preventDefault();
          on.press("B");
          return;
        case "Backspace":
          if (onButton) return;
          event.preventDefault();
          on.press("B");
          return;
        case "x":
        case "X":
          on.press("X");
          return;
        case "y":
        case "Y":
          on.press("Y");
          return;
        case "m":
        case "M":
          on.toggleSound();
          return;
        case "[":
          on.screen(-1);
          return;
        case "]":
          on.screen(1);
          return;
      }
      if (event.key >= "1" && event.key <= "9") {
        on.screenAt(Number(event.key) - 1);
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerdown", unlockAudio, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerdown", unlockAudio, true);
    };
  }, []);

  useEffect(() => {
    let frame = 0;
    const previous = new Map<number, Record<string, boolean>>();
    const poll = () => {
      frame = 0;
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      let any = false;
      for (const pad of pads) {
        if (!pad) continue;
        any = true;
        const button = (index: number) => Boolean(pad.buttons[index]?.pressed);
        const now: Record<string, boolean> = {
          A: button(0),
          B: button(1),
          X: button(2),
          Y: button(3),
          LB: button(4),
          RB: button(5),
          START: button(9),
          L: button(14) || pad.axes[0] < -AXIS,
          R: button(15) || pad.axes[0] > AXIS,
          U: button(12) || pad.axes[1] < -AXIS,
          D: button(13) || pad.axes[1] > AXIS,
        };
        const before = previous.get(pad.index) ?? {};
        const edge = (key: string) => now[key] && !before[key];
        const on = ref.current;
        if (
          typing(document.activeElement) &&
          (edge("A") || edge("B"))
        ) {
          (document.activeElement as HTMLElement).blur();
        } else {
          for (const face of ["A", "B", "X", "Y"] as const) {
            if (edge(face)) {
              unlockAudio();
              on.press(face);
            }
          }
        }
        if (edge("L")) on.move(-1);
        if (edge("R")) on.move(1);
        if (edge("U")) on.moveVertical(-1);
        if (edge("D")) on.moveVertical(1);
        if (edge("LB")) on.screen(-1);
        if (edge("RB")) on.screen(1);
        if (edge("START")) on.settings();
        previous.set(pad.index, now);
      }
      if (any) frame = requestAnimationFrame(poll);
    };
    const connected = () => {
      ref.current.gamepad();
      if (!frame) frame = requestAnimationFrame(poll);
    };
    window.addEventListener("gamepadconnected", connected);
    if (navigator.getGamepads?.().some(Boolean)) {
      frame = requestAnimationFrame(poll);
    }
    return () => {
      window.removeEventListener("gamepadconnected", connected);
      if (frame) cancelAnimationFrame(frame);
    };
  }, []);
}
