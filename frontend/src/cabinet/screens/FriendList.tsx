import type { Kit } from "../kit";
import { missing } from "../model";
import { Bars, Ms } from "../parts";

export function friendsOf(kit: Kit) {
  return [...(kit.data.shelf.data?.peers ?? [])].sort((a, b) =>
    a.peer.name.localeCompare(b.peer.name),
  );
}

export function FriendList({
  kit,
  current,
  onPick,
}: {
  kit: Kit;
  current: number | null;
  onPick: (index: number) => void;
}) {
  const friends = friendsOf(kit);
  const offers = kit.data.shelf.data?.offers ?? [];
  if (friends.length === 0) {
    return (
      <p className="quiet">
        {kit.data.shelf.loading
          ? "Looking for friends…"
          : "No friends online. They show up here when their Cabinet is open on the tailnet."}
      </p>
    );
  }
  return (
    <ul>
      {friends.map((looked, index) => {
        const ms = kit.data.ping(looked.peer.host);
        const fresh = looked.error
          ? 0
          : missing(offers, looked.peer.host, kit.data.cards);
        return (
          <li key={looked.peer.host}>
            <button
              type="button"
              className="fr"
              aria-current={index === current ? "true" : undefined}
              title={looked.error ?? undefined}
              onClick={() => onPick(index)}
            >
              <span className="nm">{looked.peer.name}</span>
              {looked.room ? (
                <span className="room">Room</span>
              ) : (
                <span className={`new ${fresh ? "" : "none"}`}>
                  {looked.error ? "Offline" : `${fresh} new`}
                </span>
              )}
              <Bars ms={ms} />
              <Ms ms={ms} />
            </button>
          </li>
        );
      })}
    </ul>
  );
}
