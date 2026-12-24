import { useEffect, useRef, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { cartridgeAction, cartridgeStart, cartridgeStop } from "../api";
import { useControls, type Control } from "../controls";
import { useScene, type Kit } from "../kit";
import { colours } from "../look";
import { cardKey, fromListed } from "../model";
import { Ms } from "../parts";
import { RoomAddons, VersionNotice } from "./Addons";
import { GameSlot } from "./GameSlot";
import { sfx } from "../sound";
import type { SessionView, Widget } from "../types";

const STYLE_KEY = "cabinet.plainRoom";

function readPlain(): boolean {
  try {
    return localStorage.getItem(STYLE_KEY) === "1";
  } catch {
    return false;
  }
}

function writePlain(plain: boolean): void {
  try {
    localStorage.setItem(STYLE_KEY, plain ? "1" : "0");
  } catch {
    // per-viewer convenience only
  }
}

const PHASE: Record<string, string> = {
  gathering: "gathering",
  running: "playing",
  closed: "closed",
};

const STATUS: Record<string, string> = {
  joined: "in",
  starting: "starting",
  ready: "ready",
  error: "error",
  exited: "left",
};

export function RoomScreen({ kit }: { kit: Kit }) {
  const session = kit.data.session.data;
  if (!session) return null;
  return <Room kit={kit} session={session} />;
}

function Room({ kit, session }: { kit: Kit; session: SessionView }) {
  const { data } = kit;
  const [plain, setPlain] = useState(readPlain);
  const { room, me } = session;
  const listed = data.list.data?.find(
    (item) =>
      item.entry.cartridge.publisher === room.cartridge.publisher &&
      item.entry.cartridge.id === room.cartridge.id,
  );
  const card = listed
    ? { ...fromListed(listed), title: room.cartridge.title }
    : {
        key: cardKey(room.cartridge.publisher, room.cartridge.id),
        title: room.cartridge.title,
        standing: "unknown" as const,
        publisherName: null,
        fingerprint: null,
        colours: colours(room.cartridge.id, null, "unknown"),
      };
  const styled = card.colours.roomStyle === "versus";
  const fight = styled && !plain;
  const hostName =
    room.members.find((member) => member.id === room.host)?.name ?? "the host";
  const ended = session.ended;
  const successor = room.members.find(
    (member) => member.id !== room.host && member.hostPort !== undefined,
  );
  const lastHost = useRef(room.host);
  useEffect(() => {
    if (lastHost.current === room.host) return;
    lastHost.current = room.host;
    kit.toast(
      room.host === me.id
        ? "The host left. You're hosting the room now."
        : `The host left. ${hostName} is hosting the room now.`,
    );
  }, [room.host, me.id, hostName, kit]);
  const buttons = session.ui.filter(
    (widget): widget is Extract<Widget, { kind: "button" }> =>
      widget.kind === "button",
  );
  const [showRoom, setShowRoom] = useState(false);
  const gameHere =
    !ended &&
    room.phase === "running" &&
    Boolean(data.config.data?.cabinetMode);
  const playing = gameHere && !showRoom;
  const minimised =
    !ended &&
    room.phase === "running" &&
    !gameHere &&
    Boolean(data.config.data?.minimiseWhilePlaying);
  useEffect(() => {
    if (!minimised) return;
    const win = getCurrentWindow();
    void win.minimize();
    return () => void win.unminimize();
  }, [minimised]);
  const nameOf = (id: string) =>
    id === me.id || id === me.name
      ? "You"
      : (room.members.find((member) => member.id === id)?.name ?? id);
  const pingOf = (name: string | undefined) => {
    const member = room.members.find((item) => item.name === name);
    return member && member.id !== me.id ? data.ping(member.address) : null;
  };
  const seats = session.ui.find(
    (widget): widget is Extract<Widget, { kind: "seats" }> =>
      widget.kind === "seats" && widget.slots.length === 2,
  );
  const score = session.ui.find(
    (widget): widget is Extract<Widget, { kind: "score" }> =>
      widget.kind === "score",
  );
  const queue = session.ui.find(
    (widget): widget is Extract<Widget, { kind: "queue" }> =>
      widget.kind === "queue",
  );
  const prompt = session.ui.find(
    (widget): widget is Extract<Widget, { kind: "prompt" }> =>
      widget.kind === "prompt",
  );
  const side = (slot: { label: string; occupant?: string }) => {
    const ms = pingOf(slot.occupant);
    return {
      name: slot.occupant ?? "Open",
      label: ms !== null ? `${slot.label} · ${Math.round(ms)} ms` : slot.label,
    };
  };

  useScene(kit, {
    marquee: room.cartridge.title,
    colours: card.colours.marquee,
    ghost: card,
    dir: 1,
    fight: fight && !playing,
    board:
      playing && seats
        ? {
            left: side(seats.slots[0]),
            right: side(seats.slots[1]),
            score: score ? [score.left, score.right] : null,
          }
        : null,
    ticker: playing
      ? {
          queue: (queue?.names ?? []).map((name) =>
            name === me.name ? "You" : name,
          ),
          prompt: prompt
            ? `${prompt.target ? `${nameOf(prompt.target)} · ` : ""}${prompt.text}`
            : null,
        }
      : null,
  });

  const toShelf = () => {
    sfx.back();
    kit.data.session.mutate(null);
    kit.showOnShelf(card.key);
  };

  const leave = () =>
    void kit.run(async () => {
      await cartridgeStop();
      sfx.back();
      kit.data.session.mutate(null);
      void kit.data.shelf.refresh();
      kit.showOnShelf(card.key);
      kit.toast(
        session.role !== "host"
          ? "You left the room."
          : successor
            ? `You left. ${successor.name} is hosting the room now.`
            : "Your room is closed.",
      );
    });

  let A: Control | null = null;
  if (ended) {
    A = { label: "Back to shelf", run: toShelf };
  } else if (session.role === "host" && room.phase === "gathering") {
    A = {
      label: "Start",
      run: () =>
        void kit.run(async () => {
          await cartridgeStart();
          sfx.coin();
        }),
    };
  }

  const toggleStyle = () => {
    const next = !plain;
    setPlain(next);
    writePlain(next);
    sfx.select();
    kit.toast(
      next
        ? "Showing the plain cabinet style."
        : `Showing ${room.cartridge.title}'s own room style.`,
    );
  };

  useControls({
    A,
    B: ended
      ? { label: "Back to shelf", run: toShelf }
      : {
          label:
            session.role === "host" && !successor ? "Close room" : "Leave room",
          run: leave,
        },
    X:
      !ended && buttons[0]
        ? {
            label: buttons[0].label,
            run: () => void cartridgeAction(buttons[0].id),
          }
        : null,
    Y: gameHere
      ? {
          label: showRoom ? "Back to the game" : "Show the room",
          run: () => {
            sfx.select();
            setShowRoom(!showRoom);
          },
        }
      : styled
        ? {
            label: plain
              ? `${room.cartridge.title} style`
              : "Plain cabinet style",
            run: toggleStyle,
          }
        : null,
  });

  if (playing) return <GameSlot />;

  const problem = session.notice ? null : (session.error ?? room.message);
  const phase = ended
    ? "closed"
    : session.notice
      ? "changing hosts"
      : PHASE[room.phase];
  const waiting =
    session.notice ??
    (room.phase === "gathering"
      ? session.role === "host"
        ? "Waiting for friends. Press Start when everyone is in."
        : `Waiting for ${hostName} to start.`
      : "Starting…");

  if (fight) {
    const seatLine = (slot: { label: string; occupant?: string }) => {
      const host = room.members.find((member) => member.id === room.host);
      const ms = pingOf(slot.occupant);
      return [
        slot.label,
        slot.occupant === me.name ? "you" : null,
        slot.occupant && slot.occupant === host?.name ? "host" : null,
        ms !== null ? `${Math.round(ms)} ms` : null,
      ]
        .filter(Boolean)
        .join(" · ");
    };
    const prompts = session.ui.filter(
      (widget): widget is Extract<Widget, { kind: "prompt" }> =>
        widget.kind === "prompt",
    );
    const texts = session.ui.filter(
      (widget): widget is Extract<Widget, { kind: "text" }> =>
        widget.kind === "text",
    );
    const next = queue?.names ?? [];
    return (
      <section className="v v-room versus" aria-label="Room">
        {score?.label && <span className="vs-target">{score.label}</span>}
        {seats && (
          <div className="vs-seats">
            <div className="vs-side p1">
              <b>{seats.slots[0].occupant ?? "Open"}</b>
              <span>{seatLine(seats.slots[0])}</span>
            </div>
            <span className="vs-mark">vs</span>
            <div className="vs-side p2">
              <b>{seats.slots[1].occupant ?? "Open"}</b>
              <span>{seatLine(seats.slots[1])}</span>
            </div>
          </div>
        )}
        {score && (
          <div className="vs-score">
            <span>{score.left}</span>
            <i aria-hidden="true" />
            <span className="p2">{score.right}</span>
          </div>
        )}
        {prompts.map((widget, index) => (
          <p key={index} className="vs-coin blink">
            {widget.target ? `${nameOf(widget.target)} · ` : ""}
            {widget.text}
          </p>
        ))}
        {texts.map((widget, index) => (
          <p key={index} className="say">
            {widget.value}
          </p>
        ))}
        {session.ui.length === 0 && !ended && (
          <p className="say">{waiting}</p>
        )}
        {ended && <p className="say">The room has closed.</p>}
        {problem && <p className="say err">{problem}</p>}
        {buttons.length > 1 && !ended && (
          <div className="actions">
            {buttons.slice(1).map((button) => (
              <button
                key={button.id}
                type="button"
                className="pill"
                onClick={() => void cartridgeAction(button.id)}
              >
                {button.label}
              </button>
            ))}
          </div>
        )}
        <VersionNotice session={session} />
        <RoomAddons kit={kit} session={session} />
        <div className="vs-foot">
          <span>
            {session.role === "host" ? "Your room" : `Room on ${hostName}`} ·{" "}
            {room.members.length} in · {phase}
          </span>
          <div className="vs-next">
            {next.length > 0 && (
              <>
                <span>Next up</span>
                <ol>
                  {next.map((name, index) => {
                    const ms = pingOf(name);
                    return (
                      <li key={`${name}-${index}`}>
                        <span className="n">{index + 1}</span>
                        <span>{name === me.name ? "You" : name}</span>
                        <span className="ms">
                          {ms !== null ? `${Math.round(ms)} ms` : ""}
                        </span>
                      </li>
                    );
                  })}
                </ol>
              </>
            )}
          </div>
          <span className="vs-style">
            <button type="button" className="stylebtn" onClick={toggleStyle}>
              Plain cabinet style
            </button>
          </span>
        </div>
      </section>
    );
  }

  return (
    <section className="v v-room" aria-label="Room">
      <div className="roombar">
        <span>
          <b>{room.cartridge.title}</b> ·{" "}
          {session.role === "host" ? "your room" : `room on ${hostName}`} ·{" "}
          {phase}
        </span>
        {styled && (
          <button type="button" className="stylebtn" onClick={toggleStyle}>
            {plain
              ? `Use ${room.cartridge.title}'s room style`
              : "Switch to plain cabinet style"}
          </button>
        )}
      </div>
      {session.ui.map((widget, index) => (
        <WidgetView
          key={index}
          widget={widget}
          me={me.name}
          nameOf={nameOf}
          ping={(name) => {
            const member = room.members.find((item) => item.name === name);
            return member && member.id !== me.id
              ? data.ping(member.address)
              : undefined;
          }}
        />
      ))}
      {session.ui.length === 0 && !ended && (
        <p className="say">{waiting}</p>
      )}
      {ended && <p className="say">The room has closed.</p>}
      {problem && <p className="say err">{problem}</p>}
      {buttons.length > 1 && !ended && (
        <div className="actions">
          {buttons.slice(1).map((button) => (
            <button
              key={button.id}
              type="button"
              className="pill"
              onClick={() => void cartridgeAction(button.id)}
            >
              {button.label}
            </button>
          ))}
        </div>
      )}
      <VersionNotice session={session} />
      <RoomAddons kit={kit} session={session} />
      <div className="members" aria-label="In the room">
        {room.members.map((member) => (
          <span key={member.id} className="member">
            <b>{member.id === me.id ? `${member.name} (you)` : member.name}</b>
            <span className={`st ${member.status}`}>
              {member.id === room.host ? "host · " : ""}
              {STATUS[member.status] ?? member.status}
            </span>
            {member.id !== me.id && <Ms ms={data.ping(member.address)} />}
          </span>
        ))}
      </div>
    </section>
  );
}

function WidgetView({
  widget,
  me,
  nameOf,
  ping,
}: {
  widget: Widget;
  me: string;
  nameOf: (id: string) => string;
  ping: (name: string) => number | null | undefined;
}): ReactNode {
  switch (widget.kind) {
    case "seats": {
      if (widget.slots.length === 2) {
        const [left, right] = widget.slots;
        const side = (slot: typeof left, which: "p1" | "p2") => {
          const ms = slot.occupant ? ping(slot.occupant) : undefined;
          return (
            <div className={`seat ${which}`}>
              <small>
                {slot.label}
                {ms !== undefined && <Ms ms={ms} />}
              </small>
              <b>{slot.occupant ?? "Open"}</b>
            </div>
          );
        };
        return (
          <div className="seats">
            {side(left, "p1")}
            <div className="vs">VS</div>
            {side(right, "p2")}
          </div>
        );
      }
      return (
        <div className="slots">
          {widget.slots.map((slot) => (
            <div
              key={slot.label}
              className={`slot${slot.occupant ? "" : " free"}`}
            >
              <small>{slot.label}</small>
              <b>{slot.occupant ?? "Open"}</b>
            </div>
          ))}
        </div>
      );
    }
    case "score":
      return (
        <div className="scoreline">
          <span className="digits">{widget.left}</span>
          {widget.label && <span className="ft">{widget.label}</span>}
          <span className="digits">{widget.right}</span>
        </div>
      );
    case "queue":
      return widget.names.length ? (
        <div className="queue">
          Next up
          {widget.names.map((name, index) => (
            <span
              key={`${name}-${index}`}
              className={`chip${name === me ? " me" : ""}`}
            >
              {name === me ? "You" : name}
            </span>
          ))}
        </div>
      ) : null;
    case "prompt":
      return (
        <div className="coin blink">
          {widget.target ? `${nameOf(widget.target)} · ` : ""}
          {widget.text}
        </div>
      );
    case "text":
      return <p className="say">{widget.value}</p>;
    case "button":
      return null;
  }
}
