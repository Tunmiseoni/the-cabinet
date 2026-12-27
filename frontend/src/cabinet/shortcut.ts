import { useEffect, useState } from "react";
import { useTauriEvent } from "@/lib/hooks";
import { shortcutTake } from "./api";
import { helperFirst, joinRoom } from "./join";
import type { Kit } from "./kit";
import { cardKey, roomFor } from "./model";
import { SHORTCUT_EVENT } from "./types";

const settled = (query: { data: unknown; error: string | null }) =>
  query.data !== null || query.error !== null;

/**
 * Opens the cartridge a desktop shortcut names: shows it on the shelf, and joins a friend's room
 * for it when one is open, the same as pressing Join room.
 */
export function useShortcut(kit: Kit): void {
  const { data } = kit;
  const [pending, setPending] = useState<string | null>(null);

  const take = () =>
    void shortcutTake()
      .then(async (target) => {
        if (!target) return;
        await Promise.all([data.list.refresh(), data.shelf.refresh()]);
        setPending(cardKey(target.publisher, target.id));
      })
      .catch(() => undefined);

  useEffect(take, []);
  useTauriEvent(SHORTCUT_EVENT, take);

  useEffect(() => {
    if (!pending || kit.busy) return;
    if (!settled(data.list) || !settled(data.shelf) || !settled(data.helper))
      return;
    setPending(null);
    const card = data.cards.find((item) => item.key === pending);
    if (!card) {
      kit.go("shelf");
      kit.toast("That cartridge is no longer on your shelf.", true);
      return;
    }
    const live = data.live;
    if (live) {
      const here =
        live.room.cartridge.publisher === card.publisher &&
        live.room.cartridge.id === card.id;
      if (here) {
        kit.go("room");
      } else {
        kit.showOnShelf(card.key);
        kit.toast(`Leave your current room to play ${card.title}.`);
      }
      return;
    }
    kit.showOnShelf(card.key);
    if (helperFirst(kit, card.key)) return;
    const open = roomFor(data.shelf.data?.peers ?? [], card);
    if (open) {
      void kit.run(() =>
        joinRoom(kit, open.peer.host, open.peer.port, open.peer.name),
      );
    }
  }, [pending, kit.busy, data.list, data.shelf, data.helper, data.live]);
}
