import { useEffect, useState } from "react";
import { setConfig } from "@/lib/api";
import { cartridgeHost, shelfAcceptUpdate } from "../api";
import { useControls, type Control } from "../controls";
import { useScene, type Kit } from "../kit";
import { helperFirst, joinRoom } from "../join";
import { HOUSE } from "../look";
import { missing, roomFor, type Card } from "../model";
import { Seal, Spines, useTextIn } from "../parts";
import { sfx } from "../sound";
import { FriendList } from "./FriendList";

export function ShelfScreen({ kit }: { kit: Kit }) {
  const { data } = kit;
  const cards = data.cards;
  const peers = data.shelf.data?.peers ?? [];
  const offers = data.shelf.data?.offers ?? [];
  const [dir, setDir] = useState(1);
  const index = Math.min(kit.shelfIndex, Math.max(0, cards.length - 1));
  const card: Card | undefined = cards[index];
  const listed = card
    ? data.list.data?.find(
        (item) =>
          item.entry.cartridge.publisher === card.publisher &&
          item.entry.cartridge.id === card.id,
      )
    : undefined;
  const live = data.live;
  const inThis =
    live &&
    card &&
    live.room.cartridge.publisher === card.publisher &&
    live.room.cartridge.id === card.id;
  const open = card ? roomFor(peers, card) : null;
  const helperNeeded = card && !live ? helperFirst(kit, card.key) : null;
  const textRef = useTextIn(card?.key ?? "", dir);
  const config = data.config.data;
  const hint = config?.legacyHint ?? null;
  const hasSf3 = cards.some((item) => item.id === SF3_ID);

  const dismissHint = () => {
    if (!config) return;
    void setConfig({ ...config, legacyHint: null }).then(data.config.mutate);
  };

  useEffect(() => {
    if (hint && hasSf3) dismissHint();
  }, [hint, hasSf3]);
  const showHint = Boolean(hint) && !hasSf3;

  const pick = (next: number, step?: number) => {
    if (next < 0 || next >= cards.length) {
      sfx.deny();
      return;
    }
    if (next === index) return;
    setDir(step ?? (next > index ? 1 : -1));
    sfx.move();
    kit.setShelfIndex(next);
  };

  useScene(kit, {
    marquee: "The Cabinet",
    colours: card ? card.colours.marquee : HOUSE,
    ghost: card ?? null,
    dir,
  });

  const host = (loopback: boolean) =>
    card &&
    kit.run(async () => {
      data.session.mutate(
        await cartridgeHost(card.publisher, card.id, loopback),
      );
      sfx.coin();
      kit.go("room");
      kit.toast(`Hosting ${card.title}. Friends can see your room now.`);
    });

  let A: Control | null = null;
  if (!card) {
    A = { label: "Add from file", run: kit.pickFile };
  } else if (inThis) {
    A = { label: "Open room", run: () => kit.go("room") };
  } else if (helperNeeded) {
    A = helperNeeded;
  } else if (!live && open) {
    A = {
      label: "Join room",
      run: () =>
        void kit.run(() =>
          joinRoom(kit, open.peer.host, open.peer.port, open.peer.name),
        ),
    };
  } else if (!live) {
    A = { label: "Host a room", run: () => void host(false) };
  }

  let X: Control | null = null;
  if (card && listed?.entry.waiting) {
    const waiting = listed.entry.waiting;
    X = {
      label: `Accept update ${waiting.version}`,
      run: () =>
        void kit.run(async () => {
          await shelfAcceptUpdate(card.publisher, card.id);
          await data.list.refresh();
          sfx.coin();
          kit.toast(`${card.title} ${waiting.version} is ready.`);
        }),
    };
  } else if (card && !live && kit.developer) {
    X = { label: "Host on this computer", run: () => void host(true) };
  }

  useControls({
    A,
    B: showHint
      ? {
          label: "Hide the 2.0 note",
          run: () => {
            sfx.back();
            dismissHint();
          },
        }
      : null,
    X,
    Y: {
      label: "Friends' shelves",
      run: () => {
        sfx.select();
        kit.go("friends");
      },
    },
    move: (step) => pick(index + step, step),
  });

  const newTotal = peers.reduce(
    (sum, looked) => sum + missing(offers, looked.peer.host, cards),
    0,
  );

  return (
    <>
      <section className="v v-pick" aria-label="Cartridges">
        <div className="pick" ref={textRef}>
          <span className="eyebrow">Your shelf</span>
          {card ? (
            <>
              <h2 className="ttl">{card.title}</h2>
              <Seal
                standing={card.standing}
                name={card.publisherName}
                fingerprint={card.fingerprint}
              />
              <div className="status">
                {status(card, kit, Boolean(inThis), open?.peer.name ?? null, open?.room?.members ?? 0)}
                {listed?.entry.waiting && (
                  <>
                    {" "}
                    <em>Update {listed.entry.waiting.version} waiting</em>: it
                    asks for new changes, so it needs your OK.
                  </>
                )}
                {helperNeeded && (
                  <>
                    {" "}It needs The Cabinet's helper{" "}
                    {data.helper.data?.installed ? "installed again" : "installed"}{" "}
                    before you play (one administrator prompt).
                  </>
                )}
                {listed?.grant === "withheld" && (
                  <> Its special changes are withheld until you trust its publisher.</>
                )}
                {card.version && <span className="ver"> · v{card.version}</span>}
              </div>
            </>
          ) : (
            <>
              <h2 className="ttl">Your shelf is empty</h2>
              <div className="status">
                Pull a cartridge from a friend's shelf, or add a file someone
                sent you.
              </div>
            </>
          )}
        </div>
        <div className="side">
          {showHint && hint && (
            <div className="block legacy">
              <h3>Street Fighter III moved</h3>
              <p className="quiet">
                The Cabinet 2.0 plays every game through a cartridge, so the
                old built-in launcher is gone. Get the SF3 cartridge from a
                friend's shelf, or add the file someone sent you.
                {hint.romDir && (
                  <>
                    {" "}Your ROMs were in <code>{hint.romDir}</code>: choose
                    that folder when SF3 asks.
                  </>
                )}
                {hint.retroarchPath && (
                  <>
                    {" "}RetroArch was at <code>{hint.retroarchPath}</code>;
                    SF3 usually finds it by itself.
                  </>
                )}
              </p>
              <button type="button" className="pill" onClick={dismissHint}>
                Got it
              </button>
            </div>
          )}
          <h3>Friends online</h3>
          <FriendList
            kit={kit}
            current={null}
            onPick={(at) => {
              sfx.select();
              kit.setFriendIndex(at);
              kit.go("friends");
            }}
          />
        </div>
      </section>
      <Spines
        caption="Your shelf"
        spines={cards.map((item) => ({
          key: item.key,
          title: item.title,
          colours: item.colours,
          dashed: false,
        }))}
        selected={index}
        onPick={(at) => pick(at)}
        door={{
          label: "Friends",
          aria: `Friends' shelves${newTotal ? `, ${newTotal} cartridges you don't have` : ""}`,
          onOpen: () => {
            sfx.select();
            kit.go("friends");
          },
        }}
      />
    </>
  );
}

const SF3_ID = "sf3";

function status(
  card: Card,
  kit: Kit,
  inThis: boolean,
  openOn: string | null,
  members: number,
) {
  const live = kit.data.live;
  if (inThis && live) {
    const count = live.room.members.length;
    return live.role === "host" ? (
      <>
        <em>You're hosting</em> · {count} in the room.
      </>
    ) : (
      <>
        <em>You're in the room</em> · {count} in the room.
      </>
    );
  }
  if (openOn) {
    return (
      <>
        <em>Room open on {openOn}</em> · {members} in the room.
        {live ? " Leave your current room to join." : ""}
      </>
    );
  }
  if (live) return <>On your shelf. You're in another room.</>;
  return <>On your shelf. No room open{card.standing === "trusted" ? "" : " · not from a trusted publisher"}.</>;
}
