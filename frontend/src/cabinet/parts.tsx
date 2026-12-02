import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { longKey, shortKey, type Colours } from "./look";
import type { Card } from "./model";
import type { Standing } from "./types";

const reduced = () =>
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

type Labelled = Pick<
  Card,
  "title" | "standing" | "publisherName" | "fingerprint" | "colours"
>;

export function CartArt({ card }: { card: Labelled }) {
  const style = {
    "--s": card.colours.label[0],
    "--s2": card.colours.label[1],
  } as CSSProperties;
  return (
    <div className="ct" style={style}>
      <div className="lb">
        <span className="stripe" />
        <b>{card.title}</b>
        <i>
          {card.publisherName
            ? `by ${card.publisherName}`
            : card.standing === "unsigned"
              ? "Unsigned"
              : "Unknown publisher"}
        </i>
        {!card.colours.trusted && <span className="haz" />}
      </div>
    </div>
  );
}

export function Seal({
  standing,
  name,
  fingerprint,
  long = false,
}: {
  standing: Standing;
  name: string | null;
  fingerprint: string | null;
  long?: boolean;
}) {
  const key = long ? longKey(fingerprint) : shortKey(fingerprint);
  if (standing === "trusted") {
    return (
      <div className="seal ok">
        <span className="dot" />
        <b>{name ?? "Key you trusted"}</b>
        <span className="kfp">{key}</span>
        <span className="tag">
          <span>Trusted</span>
        </span>
      </div>
    );
  }
  return (
    <div className="seal warn">
      <span className="dot" />
      <b>{standing === "unsigned" ? "Unsigned" : "Unknown publisher"}</b>
      {key && <span className="kfp">{key}</span>}
      <span className="tag">
        <span>{standing === "unsigned" ? "No signature" : "New key"}</span>
      </span>
    </div>
  );
}

interface Ghost {
  serial: number;
  card: Labelled;
  dir: number;
  leaving: boolean;
  first: boolean;
}

function GhostLayer({
  ghost,
  onGone,
}: {
  ghost: Ghost;
  onGone: (serial: number) => void;
}) {
  const art = useRef<HTMLDivElement>(null);
  const tint = useRef<HTMLDivElement>(null);
  const { colours } = ghost.card;

  useLayoutEffect(() => {
    if (ghost.first || reduced() || !art.current || !tint.current) return;
    art.current.animate(
      [
        {
          transform: `translateX(${ghost.dir * 50}%) rotate(${-12 + ghost.dir * 9}deg) scale(1.06)`,
          opacity: 0,
          filter: "blur(8px)",
        },
        { transform: "rotate(-12deg)", opacity: 1, filter: "blur(0px)" },
      ],
      {
        duration: 820,
        delay: 110,
        easing: "cubic-bezier(.16,1,.3,1)",
        fill: "backwards",
      },
    );
    tint.current.animate([{ opacity: 0 }, { opacity: 1 }], {
      duration: 640,
      easing: "ease-in-out",
      fill: "backwards",
    });
  }, [ghost.first, ghost.dir]);

  useEffect(() => {
    if (!ghost.leaving) return;
    if (reduced() || !art.current || !tint.current) {
      onGone(ghost.serial);
      return;
    }
    const style = getComputedStyle(art.current);
    const from = {
      transform: style.transform,
      opacity: style.opacity,
      filter: style.filter,
    };
    art.current.getAnimations().forEach((animation) => animation.cancel());
    art.current.animate(
      [
        from,
        {
          transform: `translateX(${-ghost.dir * 40}%) rotate(${-12 - ghost.dir * 10}deg) scale(.9)`,
          opacity: 0,
          filter: "blur(6px)",
        },
      ],
      {
        duration: 420,
        easing: "cubic-bezier(.55,0,.8,.2)",
        fill: "forwards",
      },
    );
    tint.current.animate(
      [{ opacity: getComputedStyle(tint.current).opacity }, { opacity: 0 }],
      { duration: 520, easing: "ease-in-out", fill: "forwards" },
    );
    const timer = setTimeout(() => onGone(ghost.serial), 560);
    return () => clearTimeout(timer);
  }, [ghost.leaving, ghost.dir, ghost.serial, onGone]);

  const style = {
    "--tint": colours.tint,
    "--tint2": colours.tint2,
  } as CSSProperties;
  return (
    <div className={`ghost${colours.trusted ? "" : " unk"}`} style={style}>
      <div className="tint" ref={tint} />
      <div className="artpos" ref={art}>
        <div className="art">
          <CartArt card={ghost.card} />
        </div>
      </div>
    </div>
  );
}

export function Ghosts({
  card,
  dir,
}: {
  card: Labelled | null;
  dir: number;
}) {
  const [ghosts, setGhosts] = useState<Ghost[]>([]);
  const serial = useRef(0);
  const identity = card
    ? `${card.title}|${card.colours.label.join()}|${card.colours.trusted}`
    : "";

  useEffect(() => {
    setGhosts((current) => {
      const leaving = current.map((ghost) => ({
        ...ghost,
        leaving: true,
        dir,
      }));
      if (!card) return leaving;
      serial.current += 1;
      return [
        ...leaving,
        {
          serial: serial.current,
          card,
          dir,
          leaving: false,
          first: current.length === 0,
        },
      ];
    });
  }, [identity]);

  const gone = useRef((done: number) =>
    setGhosts((current) => current.filter((ghost) => ghost.serial !== done)),
  ).current;

  return (
    <div className="ghosts">
      {ghosts.map((ghost) => (
        <GhostLayer key={ghost.serial} ghost={ghost} onGone={gone} />
      ))}
    </div>
  );
}

export function Bars({ ms }: { ms: number | null }) {
  if (ms === null) {
    return (
      <span className="bars" aria-hidden="true">
        {[1, 2, 3, 4].map((i) => (
          <i key={i} />
        ))}
      </span>
    );
  }
  const lit = ms < 40 ? 4 : ms < 80 ? 3 : ms < 160 ? 2 : 1;
  return (
    <span className={`bars ${ms < 80 ? "good" : "slow"}`} aria-hidden="true">
      {[1, 2, 3, 4].map((i) => (
        <i key={i} className={i <= lit ? "on" : ""} />
      ))}
    </span>
  );
}

export function Ms({ ms }: { ms: number | null }) {
  if (ms === null) return <span className="ms none">—</span>;
  return (
    <span className={`ms ${ms >= 80 ? "slow" : ""}`}>{Math.round(ms)} ms</span>
  );
}

export interface Spine {
  key: string;
  title: string;
  colours: Colours;
  dashed: boolean;
}

export function Spines({
  caption,
  spines,
  selected,
  onPick,
  door,
}: {
  caption: string;
  spines: Spine[];
  selected: number;
  onPick: (index: number) => void;
  door?: { label: string; aria: string; onOpen: () => void } | null;
}) {
  const row = useRef<HTMLDivElement>(null);
  const [hidden, setHidden] = useState({ left: 0, right: 0 });

  const fit = () => {
    const el = row.current;
    if (!el) return;
    const start = el.scrollLeft;
    const end = start + el.clientWidth;
    let left = 0;
    let right = 0;
    el.querySelectorAll<HTMLElement>(".spine").forEach((spine) => {
      const mid = spine.offsetLeft + spine.offsetWidth / 2;
      if (mid < start) left++;
      else if (mid > end) right++;
    });
    setHidden((prev) =>
      prev.left === left && prev.right === right ? prev : { left, right },
    );
  };

  useEffect(() => {
    const el = row.current;
    const target = el?.querySelector<HTMLElement>(".spine.on");
    if (el && target) {
      const left = Math.max(
        0,
        target.offsetLeft - (el.clientWidth - target.offsetWidth) / 2,
      );
      el.scrollTo({ left, behavior: reduced() ? "auto" : "smooth" });
    }
    fit();
  });

  useEffect(() => {
    window.addEventListener("resize", fit);
    return () => window.removeEventListener("resize", fit);
  }, []);

  const scroll = (sign: number) =>
    row.current?.scrollBy({
      left: sign * (row.current.clientWidth * 0.8),
      behavior: reduced() ? "auto" : "smooth",
    });

  const fades = [
    hidden.left ? "fade-l" : "",
    hidden.right ? "fade-r" : "",
  ].join(" ");

  return (
    <div className="spines">
      <span className="spine-cap">
        {caption} · <b>{spines.length}</b>
      </span>
      <div className="shelfline">
        {hidden.left > 0 && (
          <button
            type="button"
            className="more"
            aria-label={`${hidden.left} more cartridges to the left`}
            onClick={() => scroll(-1)}
          >
            ‹ {hidden.left}
          </button>
        )}
        <div className={`row ${fades}`} ref={row} onScroll={fit}>
          {spines.map((spine, index) => {
            const style = {
              "--s": spine.colours.label[0],
              "--s2": spine.colours.label[1],
            } as CSSProperties;
            const classes = [
              "spine",
              index === selected ? "on" : "",
              spine.dashed ? "friend" : "",
              spine.colours.trusted ? "" : "unk",
            ].join(" ");
            return (
              <button
                key={spine.key}
                type="button"
                className={classes}
                style={style}
                aria-pressed={index === selected}
                aria-label={`${spine.title}${spine.dashed ? ", not on your shelf" : ""}`}
                onClick={() => onPick(index)}
              >
                <span>{spine.title}</span>
              </button>
            );
          })}
          {door && (
            <button
              type="button"
              className="spine door"
              aria-label={door.aria}
              onClick={door.onOpen}
            >
              <span>{door.label}</span>
            </button>
          )}
        </div>
        {hidden.right > 0 && (
          <button
            type="button"
            className="more"
            aria-label={`${hidden.right} more cartridges to the right`}
            onClick={() => scroll(1)}
          >
            {hidden.right} ›
          </button>
        )}
      </div>
    </div>
  );
}

export function useTextIn(key: string, dir: number) {
  const ref = useRef<HTMLDivElement>(null);
  const first = useRef(true);
  useLayoutEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    if (reduced() || !ref.current) return;
    [...ref.current.children].forEach((child, index) => {
      child.getAnimations().forEach((animation) => animation.cancel());
      child.animate(
        [
          {
            opacity: 0,
            transform: `translateX(${dir * 18}px)`,
            filter: "blur(3px)",
          },
          { opacity: 1, transform: "none", filter: "blur(0px)" },
        ],
        {
          duration: 440,
          delay: 60 + index * 50,
          easing: "cubic-bezier(.2,.8,.2,1)",
          fill: "backwards",
        },
      );
    });
  }, [key, dir]);
  return ref;
}
