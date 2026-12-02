import {
  createContext,
  useContext,
  useEffect,
  useRef,
  type ReactNode,
} from "react";

export type Face = "A" | "B" | "X" | "Y";
export const FACES: Face[] = ["A", "B", "X", "Y"];

export interface Control {
  label: string;
  run: () => void;
}

export interface Controls {
  A?: Control | null;
  B?: Control | null;
  X?: Control | null;
  Y?: Control | null;
  move?: (step: -1 | 1) => void;
  moveVertical?: (step: -1 | 1) => void;
}

type Publish = (controls: Controls) => void;

const ControlsContext = createContext<Publish | null>(null);

export function ControlsProvider({
  publish,
  children,
}: {
  publish: Publish;
  children: ReactNode;
}) {
  return (
    <ControlsContext.Provider value={publish}>
      {children}
    </ControlsContext.Provider>
  );
}

export function useControls(controls: Controls): void {
  const publish = useContext(ControlsContext);
  const latest = useRef(controls);
  latest.current = controls;
  const signature = FACES.map((face) => controls[face]?.label ?? "").join("|");
  useEffect(() => {
    if (!publish) return;
    const forward = (face: Face): Control | null => {
      const control = latest.current[face];
      return control
        ? { label: control.label, run: () => latest.current[face]?.run() }
        : null;
    };
    publish({
      A: forward("A"),
      B: forward("B"),
      X: forward("X"),
      Y: forward("Y"),
      move: (step) => latest.current.move?.(step),
      moveVertical: (step) => latest.current.moveVertical?.(step),
    });
  }, [publish, signature]);
}
