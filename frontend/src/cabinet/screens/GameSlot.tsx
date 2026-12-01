import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  cabinetPlace,
  cabinetRelease,
  cabinetRequestPermission,
  cabinetStatus,
} from "@/lib/api";
import { usePolling } from "@/lib/hooks";
import type { CabinetRect, CabinetStatus } from "@/lib/types";

const PERMISSION_MARKER = "accessibility-permission-required";
const FIND_MS = 1500;
const REASSERT_MS = 2000;

export function GameSlot() {
  const slot = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState<CabinetStatus | null>(null);
  const [windowId, setWindowId] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const windowRef = useRef<number | null>(null);
  windowRef.current = windowId;

  const measure = useCallback(async (): Promise<CabinetRect | null> => {
    const element = slot.current;
    if (!element) return null;
    const box = element.getBoundingClientRect();
    const win = getCurrentWindow();
    const [scale, inner] = await Promise.all([
      win.scaleFactor(),
      win.innerPosition(),
    ]);
    return {
      x: inner.x / scale + box.left,
      y: inner.y / scale + box.top,
      width: box.width,
      height: box.height,
    };
  }, []);

  const place = useCallback(async () => {
    const id = windowRef.current;
    if (id === null) return;
    const rect = await measure();
    if (!rect) return;
    try {
      await cabinetPlace(id, rect);
      setProblem(null);
    } catch (err) {
      const text = String(err);
      if (text.includes(PERMISSION_MARKER)) setProblem("permission");
      else if (text.includes("not part of the current match")) setWindowId(null);
      else setProblem(text);
    }
  }, [measure]);

  const find = useCallback(async () => {
    try {
      const next = await cabinetStatus();
      setStatus(next);
      setWindowId((current) =>
        current !== null && next.windows.some((w) => w.id === current)
          ? current
          : next.supported &&
              next.permission !== "denied" &&
              next.windows.length > 0
            ? next.windows[0].id
            : null,
      );
    } catch (err) {
      setProblem(String(err));
    }
  }, []);

  useEffect(() => {
    void find();
  }, [find]);
  usePolling(() => void find(), FIND_MS);

  useEffect(() => {
    if (windowId === null) return;
    void place();
    const element = slot.current;
    const observer = element ? new ResizeObserver(() => void place()) : null;
    if (element && observer) observer.observe(element);
    return () => {
      observer?.disconnect();
      void cabinetRelease(windowId).catch(() => undefined);
    };
  }, [windowId, place]);
  usePolling(() => void place(), windowId !== null ? REASSERT_MS : undefined);

  let message: string | null = null;
  let allow = false;
  if (status && !status.supported) {
    message =
      "This computer can't hold the game inside the cabinet, so it plays in its own window.";
  } else if (problem === "permission" || status?.permission === "denied") {
    message =
      "To show the game here, allow The Cabinet in System Settings → Privacy & Security → Accessibility.";
    allow = true;
  } else if (problem) {
    message = problem;
  } else if (windowId === null) {
    message = "Waiting for the game's window…";
  }

  return (
    <div className="game-slot" ref={slot}>
      {message && (
        <div className="game-note">
          <p>{message}</p>
          {allow && (
            <button
              type="button"
              className="pill"
              onClick={() =>
                void cabinetRequestPermission()
                  .then(() => find())
                  .catch(() => undefined)
              }
            >
              Allow
            </button>
          )}
        </div>
      )}
    </div>
  );
}
