import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import {
  addonFind,
  addonImport,
  addonInspect,
  addonInstall,
  addonRemove,
  addonSetEnabled,
  addonSetPrivate,
  roomDropAddon,
  roomUseAddon,
  shelfFetchAddon,
} from "../api";
import type { Kit } from "../kit";
import { Seal } from "../parts";
import { sfx } from "../sound";
import type { FoundFolder, Listed, SessionView } from "../types";

function size(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024)
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

export function CartridgeAddons({ kit, listed }: { kit: Kit; listed: Listed }) {
  const { publisher, id } = listed.entry.cartridge;
  const title = listed.title ?? id;
  const [found, setFound] = useState<FoundFolder[] | null>(null);
  if (listed.addonSlots.length === 0) return null;
  const scans = listed.addonSlots.some((slot) => slot.scan);
  const mine = (kit.data.addons.data ?? []).filter(
    (item) =>
      item.entry.target.publisher === publisher && item.entry.target.id === id,
  );
  const fromFriends = (kit.data.shelf.data?.addons ?? []).filter(
    (offer) =>
      offer.target.publisher === publisher &&
      offer.target.id === id &&
      !offer.held,
  );
  const refresh = async () => {
    await kit.data.addons.refresh();
    void kit.data.shelf.refresh();
  };

  const addFromFile = () =>
    void kit.run(async () => {
      const path = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Add-on", extensions: ["addon"] }],
      });
      if (typeof path !== "string") return;
      const inspection = await addonInspect(path);
      if (inspection.problem) {
        kit.toast(inspection.problem, true);
        return;
      }
      await addonInstall(path);
      await refresh();
      sfx.coin();
      kit.toast(`${inspection.title} is on. It goes into ${title} in your sessions.`);
    });

  const look = () =>
    void kit.run(async () => {
      setFound(await addonFind(publisher, id));
    });

  const importFound = (slot: string, name: string) =>
    void kit.run(async () => {
      const entry = await addonImport(publisher, id, slot, name);
      await refresh();
      setFound(await addonFind(publisher, id));
      sfx.coin();
      kit.toast(`${entry.title} is on. It goes into ${title} in your sessions.`);
    });

  return (
    <div className="form addons">
      <div className="line">
        <span>
          <b>Add-ons</b>
          <span className="quiet">
            {" "}
            · {listed.addonSlots.map((slot) => slot.label).join(", ")}. The
            ones switched on go into your sessions and are offered to your
            room.
          </span>
        </span>
        <span>
          {scans && (
            <button
              type="button"
              className="pill"
              disabled={kit.busy}
              onClick={look}
            >
              Find in game folder
            </button>
          )}{" "}
          <button
            type="button"
            className="pill"
            disabled={kit.busy}
            onClick={addFromFile}
          >
            Add from file
          </button>
        </span>
      </div>
      {found?.map((folder) => (
        <div key={folder.slot} className="found">
          <span className="quiet">
            {folder.problem ??
              (folder.found.length === 0
                ? `No ${folder.label.toLowerCase()} in ${folder.folder}.`
                : `In ${folder.folder}`)}
          </span>
          {folder.found.map((item) => (
            <div key={item.name} className="line">
              <span>
                <b>{item.name}</b>
                <span className="quiet">
                  {" "}
                  · {item.files.length} file{item.files.length === 1 ? "" : "s"}{" "}
                  · {size(item.size)}
                </span>
              </span>
              {item.added ? (
                <span className="quiet">Added</span>
              ) : (
                <button
                  type="button"
                  className="pill"
                  disabled={kit.busy}
                  onClick={() => importFound(item.slot, item.name)}
                >
                  Add
                </button>
              )}
            </div>
          ))}
        </div>
      ))}
      {mine.length === 0 && <span className="quiet">None yet.</span>}
      {mine.map(({ entry, trust }) => (
        <div key={entry.addon.publisher + entry.addon.id} className="addon">
          <div className="line">
            <span>
              <b>{entry.title}</b> v{entry.version}
              <span className="quiet"> · {size(entry.size)}</span>
            </span>
            <Seal
              standing={trust.standing}
              name={trust.name}
              fingerprint={trust.fingerprint}
            />
          </div>
          <div className="line">
            <label className="field check">
              <input
                type="checkbox"
                checked={entry.enabled}
                disabled={kit.busy}
                onChange={(event) =>
                  void kit.run(async () => {
                    await addonSetEnabled(
                      entry.addon.publisher,
                      entry.addon.id,
                      event.target.checked,
                    );
                    await refresh();
                  })
                }
              />
              On in my sessions
            </label>
            <label className="field check">
              <input
                type="checkbox"
                checked={!entry.private}
                disabled={kit.busy}
                onChange={(event) =>
                  void kit.run(async () => {
                    await addonSetPrivate(
                      entry.addon.publisher,
                      entry.addon.id,
                      !event.target.checked,
                    );
                    await refresh();
                  })
                }
              />
              Share it
            </label>
            <button
              type="button"
              className="pill danger"
              disabled={kit.busy}
              onClick={() =>
                void kit.run(async () => {
                  await addonRemove(entry.addon.publisher, entry.addon.id);
                  await refresh();
                  sfx.back();
                  kit.toast(`${entry.title} removed.`);
                })
              }
            >
              Remove
            </button>
          </div>
        </div>
      ))}
      {fromFriends.length > 0 && (
        <>
          <span className="quiet">On friends' shelves</span>
          {fromFriends.map((offer) => (
            <div key={offer.digest} className="line">
              <span>
                <b>{offer.title}</b> v{offer.version}
                <span className="quiet">
                  {" "}
                  · {size(offer.size)} · from{" "}
                  {offer.holders.map((peer) => peer.name).join(", ")}
                </span>
              </span>
              <button
                type="button"
                className="pill"
                disabled={kit.busy}
                onClick={() =>
                  void kit.run(async () => {
                    const entry = await shelfFetchAddon(offer.digest);
                    await refresh();
                    sfx.coin();
                    kit.toast(`${entry.title} is on.`);
                  })
                }
              >
                Get
              </button>
            </div>
          ))}
        </>
      )}
    </div>
  );
}

export function RoomAddons({
  kit,
  session,
}: {
  kit: Kit;
  session: SessionView;
}) {
  const { room, me } = session;
  const inUse = new Set(session.addons.map((addon) => addon.digest));
  const offers = room.members
    .filter((member) => member.id !== me.id)
    .flatMap((member) =>
      (member.addons ?? []).map((offer) => ({ member, offer })),
    )
    .filter(
      ({ offer }, index, all) =>
        all.findIndex((other) => other.offer.digest === offer.digest) ===
        index,
    );
  const waiting = offers.filter(({ offer }) => !inUse.has(offer.digest));
  if (session.ended || (session.addons.length === 0 && waiting.length === 0))
    return null;
  const restart =
    room.phase === "running"
      ? " The game loads add-ons when it starts, so restart it to see a new one."
      : "";

  return (
    <div className="room-addons" aria-label="Add-ons">
      {session.addons.length > 0 && (
        <div className="line">
          <span>
            <b>Add-ons in your game</b>
            <span className="quiet">
              {" "}
              · {session.addons.map((addon) => addon.title).join(", ")}
            </span>
          </span>
        </div>
      )}
      {session.addons.map((addon) => (
        <div key={addon.digest} className="line">
          <span>{addon.title}</span>
          <button
            type="button"
            className="pill"
            disabled={kit.busy}
            onClick={() =>
              void kit.run(async () => {
                kit.data.session.mutate(await roomDropAddon(addon.digest));
                sfx.back();
              })
            }
          >
            Stop using
          </button>
        </div>
      ))}
      {waiting.map(({ member, offer }) => (
        <div key={offer.digest} className="line">
          <span>
            <b>{member.name}</b> offers <b>{offer.title}</b>
            <span className="quiet">
              {" "}
              v{offer.version} · {size(offer.size)}
            </span>
          </span>
          <button
            type="button"
            className="pill"
            disabled={kit.busy}
            onClick={() =>
              void kit.run(async () => {
                kit.data.session.mutate(await roomUseAddon(offer.digest));
                void kit.data.addons.refresh();
                sfx.coin();
                kit.toast(`${offer.title} is in your game.${restart}`);
              })
            }
          >
            Use
          </button>
        </div>
      ))}
    </div>
  );
}
