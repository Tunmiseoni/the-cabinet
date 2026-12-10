import { useState } from "react";
import { cartridgeInstall, shelfStage } from "../api";
import { useControls, type Control } from "../controls";
import { useScene, type Kit } from "../kit";
import { helperFirst, joinRoom } from "../join";
import { HOUSE } from "../look";
import { friendShelf, type Card } from "../model";
import { Seal, Spines, useTextIn } from "../parts";
import { sfx } from "../sound";
import type { Staged } from "../types";
import { FriendList, friendsOf } from "./FriendList";

export function FriendsScreen({ kit }: { kit: Kit }) {
  const { data } = kit;
  const friends = friendsOf(kit);
  const offers = data.shelf.data?.offers ?? [];
  const [dir, setDir] = useState(1);
  const [cartIndex, setCartIndex] = useState(0);
  const friendIndex = Math.min(kit.friendIndex, Math.max(0, friends.length - 1));
  const friend = friends[friendIndex];
  const shelf = friend ? friendShelf(offers, friend.peer.host) : [];
  const index = Math.min(cartIndex, Math.max(0, shelf.length - 1));
  const card: Card | undefined = shelf[index];
  const mine = new Set(data.cards.map((item) => item.key));
  const owned = card ? mine.has(card.key) : false;
  const room =
    card &&
    friend?.room &&
    friend.room.phase !== "closed" &&
    friend.room.publisher === card.publisher &&
    friend.room.id === card.id
      ? friend.room
      : null;
  const textRef = useTextIn(`${friend?.peer.host}/${card?.key}`, dir);

  const pickFriend = (next: number, wrap = false) => {
    if (friends.length === 0) return;
    if (wrap) next = (next + friends.length) % friends.length;
    if (next < 0 || next >= friends.length) {
      sfx.deny();
      return;
    }
    if (next === friendIndex) return;
    setDir(next > friendIndex ? 1 : -1);
    const theirs = friendShelf(offers, friends[next].peer.host);
    const firstNew = theirs.findIndex((item) => !mine.has(item.key));
    setCartIndex(firstNew >= 0 ? firstNew : 0);
    sfx.move();
    kit.setFriendIndex(next);
  };

  const pick = (next: number, step?: number) => {
    if (next < 0 || next >= shelf.length) {
      sfx.deny();
      return;
    }
    if (next === index) return;
    setDir(step ?? (next > index ? 1 : -1));
    sfx.move();
    setCartIndex(next);
  };

  useScene(kit, {
    marquee: "Friends",
    colours: card ? card.colours.marquee : HOUSE,
    ghost: card ?? null,
    dir,
  });

  const review = (staged: Staged) => {
    kit.setAdding({ ...staged, from: friend?.peer.name ?? null });
    sfx.select();
    kit.go("add");
  };

  let A: Control | null = null;
  if (card && owned) {
    A = {
      label: "Show on my shelf",
      run: () => {
        sfx.select();
        kit.showOnShelf(card.key);
      },
    };
  } else if (card && card.standing === "trusted") {
    A = {
      label: "Add to shelf",
      run: () =>
        void kit.run(async () => {
          const staged = await shelfStage(card.publisher, card.id, card.digest ?? "");
          const { inspection } = staged;
          if (
            inspection.installed ||
            !inspection.available ||
            inspection.outlook === "needs_approval" ||
            inspection.missing.length > 0
          ) {
            review(staged);
            return;
          }
          const installed = await cartridgeInstall(staged.path, null, {});
          await data.list.refresh();
          sfx.coin();
          if (installed.caProblem) kit.toast(installed.caProblem, true);
          else
            kit.toast(
              `${card.title} is on your shelf. Signed by ${card.publisherName ?? "a key you trust"}.`,
            );
        }),
    };
  } else if (card) {
    A = {
      label: "Look at it",
      run: () =>
        void kit.run(async () =>
          review(await shelfStage(card.publisher, card.id, card.digest ?? "")),
        ),
    };
  }

  const helperNeeded =
    room && friend && !data.live && owned ? helperFirst(kit, card.key) : null;
  const X: Control | null = helperNeeded
    ? helperNeeded
    : room && friend && !data.live
      ? {
          label: "Join their room",
          run: () =>
            void kit.run(() =>
              joinRoom(kit, friend.peer.host, friend.peer.port, friend.peer.name),
            ),
        }
      : null;

  useControls({
    A,
    B: {
      label: "Back to my shelf",
      run: () => {
        sfx.back();
        kit.go("shelf");
      },
    },
    X,
    Y:
      friends.length > 1
        ? { label: "Next friend", run: () => pickFriend(friendIndex + 1, true) }
        : null,
    move: (step) => pick(index + step, step),
    moveVertical: (step) => pickFriend(friendIndex + step),
  });

  return (
    <>
      <section className="v v-pick" aria-label="Friends' cartridges">
        <div className="pick" ref={textRef}>
          <span className="eyebrow">
            {friend ? `${friend.peer.name}'s shelf` : "Friends' shelves"}
          </span>
          {card ? (
            <>
              <h2 className="ttl">{card.title}</h2>
              <Seal
                standing={card.standing}
                name={card.publisherName}
                fingerprint={card.fingerprint}
              />
              <div className="status">
                {room && (
                  <>
                    <em>Room open</em> · {room.members} in the room.{" "}
                  </>
                )}
                {owned
                  ? card.held
                    ? "On your shelf too."
                    : "On your shelf, in another version."
                  : card.standing === "trusted"
                    ? "Not on your shelf yet. Signed by a key you trust, so it adds in one step."
                    : "Not on your shelf yet. You'll see what it can do before you add it."}
                {card.version && <span className="ver"> · v{card.version}</span>}
              </div>
            </>
          ) : (
            <>
              <h2 className="ttl">
                {friend ? "Nothing shared" : "No friends online"}
              </h2>
              <div className="status">
                {friend
                  ? friend.error ??
                    `${friend.peer.name} isn't sharing any cartridges.`
                  : "Friends appear here when their Cabinet is open on the tailnet."}
              </div>
            </>
          )}
        </div>
        <div className="side">
          <h3>Whose shelf</h3>
          <FriendList
            kit={kit}
            current={friendIndex}
            onPick={(at) => pickFriend(at)}
          />
        </div>
      </section>
      {friend && (
        <Spines
          caption={`${friend.peer.name}'s shelf`}
          spines={shelf.map((item) => ({
            key: item.key,
            title: item.title,
            colours: item.colours,
            dashed: !mine.has(item.key),
          }))}
          selected={index}
          onPick={(at) => pick(at)}
        />
      )}
    </>
  );
}
