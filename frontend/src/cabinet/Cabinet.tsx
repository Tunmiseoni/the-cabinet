import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useTauriEvent } from "@/lib/hooks";
import type { Updater } from "@/lib/updater";
import { cartridgeInspect } from "./api";
import { FACES, ControlsProvider, type Controls, type Face } from "./controls";
import { useCabinetData } from "./data";
import { useCabinetInput } from "./input";
import { VIEWS, type Adding, type Kit, type Scene, type View } from "./kit";
import { HOUSE } from "./look";
import { Ghosts } from "./parts";
import { setSound, sfx, soundOn } from "./sound";
import { AddScreen } from "./screens/AddScreen";
import { FriendsScreen } from "./screens/FriendsScreen";
import { RoomScreen } from "./screens/RoomScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import { ShelfScreen } from "./screens/ShelfScreen";
import "./cabinet.css";

const TAB_LABELS: Record<string, string> = {
  shelf: "Shelf",
  friends: "Friends' shelves",
  room: "Room",
  add: "Add cartridge",
};

const MAC = navigator.userAgent.includes("Mac");

function WindowButtons() {
  const win = getCurrentWindow();
  return (
    <div className="winbtns">
      <button
        type="button"
        aria-label="Minimise"
        onClick={() => void win.minimize()}
      >
        –
      </button>
      <button
        type="button"
        aria-label="Maximise"
        onClick={() => void win.toggleMaximize()}
      >
        □
      </button>
      <button
        type="button"
        className="close"
        aria-label="Close"
        onClick={() => void win.close()}
      >
        ×
      </button>
    </div>
  );
}

interface Progress {
  label: string;
  done: number;
  total: number | null;
  finished: boolean;
}

function Busy({ progress }: { progress: Progress | null }) {
  if (!progress || progress.finished) {
    return <span className="busy">Working…</span>;
  }
  const mb = (bytes: number) => (bytes / 1024 / 1024).toFixed(1);
  const percent = progress.total
    ? Math.min(100, Math.round((progress.done / progress.total) * 100))
    : null;
  return (
    <div className="busy progress" role="status">
      <span>
        {progress.label} ·{" "}
        {percent !== null ? `${percent}%` : `${mb(progress.done)} MB`}
      </span>
      {percent !== null && (
        <i>
          <b style={{ width: `${percent}%` }} />
        </i>
      )}
    </div>
  );
}

const TOAST_MS = 2800;
const ERROR_TOAST_MS = 6000;

interface Toast {
  text: string;
  error: boolean;
  serial: number;
}

export function Cabinet({
  updater,
  onLegacy,
}: {
  updater: Updater;
  onLegacy: () => void;
}) {
  const data = useCabinetData();
  const [view, setView] = useState<View>("shelf");
  const [back, setBack] = useState<View>("shelf");
  const [controls, setControls] = useState<Controls>({});
  const [scene, setScene] = useState<Scene>({
    marquee: "The Cabinet",
    colours: HOUSE,
    ghost: null,
    dir: 1,
  });
  const [busy, setBusy] = useState(false);
  const [toast, setToast] = useState<Toast | null>(null);
  const [sound, setSoundState] = useState(soundOn());
  const [down, setDown] = useState<Face | null>(null);
  const [shelfIndex, setShelfIndex] = useState(0);
  const [friendIndex, setFriendIndex] = useState(0);
  const [adding, setAdding] = useState<Adding | null>(null);
  const [flick, setFlick] = useState(0);
  const busyRef = useRef(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  useTauriEvent<Progress>("cabinet://progress", setProgress);

  const hasRoom = Boolean(data.session.data);

  const go = useCallback((next: View) => {
    setView((current) => {
      if (current !== next && (next === "add" || next === "settings") && current !== "add" && current !== "settings")
          setBack(current);
      return next;
    });
  }, []);

  const showToast = useCallback((text: string, error = false) => {
    setToast((prev) => ({ text, error, serial: (prev?.serial ?? 0) + 1 }));
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(
      () => setToast(null),
      toast.error ? ERROR_TOAST_MS : TOAST_MS,
    );
    return () => clearTimeout(timer);
  }, [toast]);

  const run = useCallback(
    async (task: () => Promise<void>) => {
      if (busyRef.current) return;
      busyRef.current = true;
      setBusy(true);
      try {
        await task();
      } catch (err) {
        sfx.deny();
        showToast(String(err), true);
      } finally {
        busyRef.current = false;
        setBusy(false);
        setProgress(null);
      }
    },
    [showToast],
  );

  const showOnShelf = useCallback(
    (key: string) => {
      const index = data.cards.findIndex((card) => card.key === key);
      if (index >= 0) setShelfIndex(index);
      go("shelf");
    },
    [data.cards, go],
  );

  const pickFile = useCallback(() => {
    void run(async () => {
      const path = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Cartridge", extensions: ["cart"] }],
      });
      if (typeof path !== "string") return;
      const inspection = await cartridgeInspect(path);
      setAdding({ path, inspection, from: null });
      go("add");
    });
  }, [run, go]);

  useEffect(() => {
    if (data.live && view !== "room") go("room");
  }, [Boolean(data.live)]);

  useEffect(() => {
    if (!hasRoom && view === "room") go("shelf");
  }, [hasRoom, view, go]);

  useEffect(() => {
    setFlick((value) => value + 1);
  }, [scene.marquee]);

  const press = (face: Face) => {
    const control = controls[face];
    if (!control || busyRef.current) {
      sfx.deny();
      return;
    }
    setDown(face);
    setTimeout(() => setDown(null), 120);
    control.run();
  };

  const enabled = (target: View) => target !== "room" || hasRoom;

  const switchScreen = (step: -1 | 1) => {
    const usable = VIEWS.filter(enabled);
    const at = usable.indexOf(view);
    sfx.select();
    go(usable[(at + step + usable.length) % usable.length]);
  };

  const toggleSound = () => {
    const next = !soundOn();
    setSound(next);
    setSoundState(next);
  };

  useCabinetInput({
    press,
    move: (step) => controls.move?.(step),
    moveVertical: (step) => controls.moveVertical?.(step),
    screen: switchScreen,
    screenAt: (index) => {
      const target = VIEWS[index];
      if (target && enabled(target)) {
        sfx.select();
        go(target);
      }
    },
    toggleSound,
    settings: () => {
      if (view === "settings") return;
      sfx.select();
      go("settings");
    },
    gamepad: () =>
      showToast("Gamepad connected. A, B, X, Y and the d-pad work."),
  });

  const kit: Kit = {
    data,
    busy,
    go,
    back,
    toast: showToast,
    run,
    setScene,
    shelfIndex,
    setShelfIndex,
    showOnShelf,
    friendIndex,
    setFriendIndex,
    adding,
    setAdding,
    pickFile,
    developer: Boolean(data.config.data?.developerMode),
  };

  const cabStyle = {
    "--mq-a": scene.colours[0],
    "--mq-b": scene.colours[1],
  } as CSSProperties;

  return (
    <div className="window" data-tauri-drag-region>
      <div className={`cabinet-app${MAC ? " mac" : ""}`} style={cabStyle}>
        <header className="marquee" data-tauri-drag-region>
          {!MAC && <WindowButtons />}
          <div className="title" data-tauri-drag-region>
            {scene.board ? (
              <div className="board" data-tauri-drag-region>
                <div className="player l">
                  <small>{scene.board.left.label}</small>
                  <b>{scene.board.left.name}</b>
                </div>
                <div className="tally">
                  {scene.board.score ? (
                    <>
                      <span>{scene.board.score[0]}</span>
                      <i>VS</i>
                      <span>{scene.board.score[1]}</span>
                    </>
                  ) : (
                    <i>VS</i>
                  )}
                </div>
                <div className="player r">
                  <small>{scene.board.right.label}</small>
                  <b>{scene.board.right.name}</b>
                </div>
              </div>
            ) : (
              <span
                id="mq"
                key={flick}
                className="flick"
                style={{ "--len": scene.marquee.length } as CSSProperties}
              >
                {scene.marquee}
              </span>
            )}
          </div>
          <div className="rail" data-tauri-drag-region>
            <nav className="tabs side-l" aria-label="Screens">
              {VIEWS.map((target) => (
                <button
                  key={target}
                  type="button"
                  disabled={!enabled(target)}
                  aria-current={target === view ? "page" : undefined}
                  onClick={() => {
                    sfx.select();
                    go(target);
                  }}
                >
                  {TAB_LABELS[target]}
                </button>
              ))}
            </nav>
            <div className="side-r">
              {updater.update && !updater.installing && (
                <button
                  type="button"
                  className="update"
                  onClick={() => void updater.install()}
                >
                  Update to {updater.update.version}
                </button>
              )}
              {updater.installing && <span className="help">Updating…</span>}
              <button
                type="button"
                className="sound"
                aria-pressed={sound}
                onClick={toggleSound}
              >
                {sound ? "Sound on" : "Sound off"}
              </button>
              <button
                type="button"
                className="sound plain"
                aria-current={view === "settings" ? "page" : undefined}
                onClick={() => {
                  sfx.select();
                  go(view === "settings" ? back : "settings");
                }}
              >
                Settings
              </button>
            </div>
          </div>
        </header>

        <div className="bezel">
          <div
            className={`screen${scene.fight ? " fn" : ""}`}
            data-view={view}
            style={{ "--tint": scene.ghost?.colours.tint } as CSSProperties}
          >
            <Ghosts card={scene.ghost} dir={scene.dir} />
            <div className="scrim" aria-hidden="true" />
            <div className="fn-bg" aria-hidden="true">
              <i className="red" />
              <i className="blue" />
              <i className="slash" />
            </div>
            <ControlsProvider publish={setControls}>
              {view === "shelf" && <ShelfScreen kit={kit} />}
              {view === "friends" && <FriendsScreen kit={kit} />}
              {view === "room" && <RoomScreen kit={kit} />}
              {view === "add" && <AddScreen kit={kit} />}
            {view === "settings" && (
              <SettingsScreen kit={kit} updater={updater} onLegacy={onLegacy} />
            )}
            </ControlsProvider>
            {busy && <Busy progress={progress} />}
            {toast && (
              <div
                key={toast.serial}
                className={`toast${toast.error ? " err" : ""}`}
                role="status"
              >
                {toast.text}
              </div>
            )}
          </div>
        </div>

        <footer className={`panel${scene.ticker ? " split" : ""}`}>
          {scene.ticker && (
            <div className="ticker">
              {scene.ticker.queue.length > 0 && (
                <>
                  Next up
                  {scene.ticker.queue.map((name, index) => (
                    <span key={`${name}-${index}`} className="chip">
                      {name}
                    </span>
                  ))}
                </>
              )}
              {scene.ticker.prompt && (
                <span className="coin blink">{scene.ticker.prompt}</span>
              )}
            </div>
          )}
          <div className="btns">
            {FACES.map((face) => {
              const control = controls[face];
              return (
                <button
                  key={face}
                  type="button"
                  className={`btn${down === face ? " down" : ""}`}
                  data-b={face}
                  disabled={!control || busy}
                  onClick={() => press(face)}
                >
                  <span className="cap">{face}</span>
                  <span className="t">{control?.label ?? "—"}</span>
                </button>
              );
            })}
          </div>
        </footer>
      </div>
    </div>
  );
}
