import { useEffect, useRef } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export function useTauriEvent<T>(
  event: string,
  handler: (payload: T) => void,
): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    let dispose: UnlistenFn | undefined;
    let cancelled = false;
    listen<T>(event, (message) => handlerRef.current(message.payload)).then(
      (unlisten) => {
        if (cancelled) unlisten();
        else dispose = unlisten;
      },
    );
    return () => {
      cancelled = true;
      dispose?.();
    };
  }, [event]);
}

export function usePolling(callback: () => void, intervalMs?: number): void {
  const callbackRef = useRef(callback);
  callbackRef.current = callback;

  useEffect(() => {
    if (intervalMs === undefined || intervalMs <= 0) return;
    const timer = setInterval(() => callbackRef.current(), intervalMs);
    return () => clearInterval(timer);
  }, [intervalMs]);
}
