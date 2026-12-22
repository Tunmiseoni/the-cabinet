import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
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
  addonClean,
  addonDropPart,
  addonParts,
  roomCancelAddon,
} from "../api";
import type { Kit } from "../kit";
import { Seal } from "../parts";
import { sfx } from "../sound";
import type {
  AddonEntry,
  AddonPart,
  FoundFolder,
  Listed,
  RoomAddon as RoomOffer,
  SessionView,
} from "../types";

const CLEAN_DAYS = 30;

function newer(a: string, b: string): number {
  const parts = (version: string) =>
    version.split(/[.+-]/).slice(0, 3).map((part) => Number(part) || 0);
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return 0;
}

function origin(entry: AddonEntry): string {
  switch (entry.origin?.kind) {
    case "folder":
      return `from your mods folder (${entry.origin.name})`;
    case "room":
      return `from ${entry.origin.from}'s room`;
    default:
      return "added from a file";
  }
}

function ago(ms: number): string {
  const days = Math.floor((Date.now() - ms) / (24 * 60 * 60 * 1000));
  if (days <= 0) return "today";
  if (days === 1) return "yesterday";
  return `${days} days ago`;
}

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
  const [parts, setParts] = useState<AddonPart[]>([]);
  useEffect(() => {
    void addonParts()
      .then(setParts)
      .catch(() => setParts([]));
  }, [kit.data.addons.data]);
  if (listed.addonSlots.length === 0) return null;
  const stale = (kit.data.addons.data ?? []).filter(
    ({ entry }) =>
      entry.origin?.kind === "room" &&
      !entry.enabled &&
      Date.now() - (entry.lastUsed ?? entry.addedAt) >=
        CLEAN_DAYS * 24 * 60 * 60 * 1000,
  );
  const waitingParts = parts.filter(
    (part) =>
      !part.downloading &&
      part.of?.target?.publisher === publisher &&
      part.of?.target?.id === id,
  );
  const scans = listed.addonSlots.some((slot) => slot.scan);
  const mine = (kit.data.addons.data ?? []).filter(
    (item) =>
      item.entry.target.publisher === publisher && item.entry.target.id === id,
  );
  const refresh = async () => {
    await kit.data.addons.refresh();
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
              {item.added && !item.changed ? (
                <span className="quiet">Added</span>
              ) : (
                <button
                  type="button"
                  className="pill"
                  disabled={kit.busy}
                  onClick={() => importFound(item.slot, item.name)}
                >
                  {item.changed ? "Update" : "Add"}
                </button>
              )}
            </div>
          ))}
        </div>
      ))}
      {mine.length === 0 && <span className="quiet">None yet.</span>}
      {waitingParts.map((part) => (
        <div key={part.digest} className="line">
          <span>
            <b>{part.of?.title ?? "A download"}</b>
            <span className="quiet">
              {" "}
              · partly downloaded,{" "}
              {part.of
                ? `${Math.min(99, Math.floor((part.done / part.of.size) * 100))}%`
                : size(part.done)}
              . It resumes when you use it in a room that offers it.
            </span>
          </span>
          <button
            type="button"
            className="pill danger"
            disabled={kit.busy}
            onClick={() =>
              void kit.run(async () => {
                await addonDropPart(part.digest);
                setParts(await addonParts());
              })
            }
          >
            Discard
          </button>
        </div>
      ))}
      {mine.map(({ entry, trust }) => (
        <div key={entry.addon.publisher + entry.addon.id} className="addon">
          <div className="line">
            <span>
              <b>{entry.title}</b> v{entry.version}
              <span className="quiet">
                {" "}
                · {size(entry.size)} · {origin(entry)}
                {entry.earlier && entry.earlier.length > 0 &&
                  ` · updated from v${entry.earlier[entry.earlier.length - 1].version}`}
                {entry.lastUsed
                  ? ` · last used ${ago(entry.lastUsed)}`
                  : " · not used yet"}
              </span>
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
              Offer to my room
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
      {stale.length > 0 && (
        <div className="line">
          <span className="quiet">
            {stale.length} add-on{stale.length === 1 ? "" : "s"} you got from
            rooms {stale.length === 1 ? "has" : "have"} been off and unused for{" "}
            {CLEAN_DAYS} days (in all your games).
          </span>
          <button
            type="button"
            className="pill"
            disabled={kit.busy}
            onClick={() =>
              void kit.run(async () => {
                const cleaned = await addonClean(CLEAN_DAYS);
                await refresh();
                setParts(await addonParts());
                kit.toast(
                  cleaned.addons.length > 0
                    ? `Removed ${cleaned.addons.join(", ")} (${size(cleaned.bytes)}).`
                    : "Nothing to clean up.",
                );
              })
            }
          >
            Clean up
          </button>
        </div>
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
  const [parts, setParts] = useState<AddonPart[]>([]);
  const [fetching, setFetching] = useState<Set<string>>(new Set());
  const loadParts = () =>
    void addonParts()
      .then(setParts)
      .catch(() => setParts([]));
  useEffect(loadParts, []);
  useEffect(() => {
    if (fetching.size === 0) return;
    const timer = window.setInterval(loadParts, 1000);
    return () => window.clearInterval(timer);
  }, [fetching]);

  const inUse = new Set(session.addons.map((addon) => addon.digest));
  const groups = new Map<
    string,
    { offer: RoomOffer; names: string[]; digests: string[] }
  >();
  for (const member of room.members) {
    if (member.id === me.id) continue;
    for (const offer of member.addons ?? []) {
      const key = offer.files ?? offer.digest;
      const group = groups.get(key) ?? { offer, names: [], digests: [] };
      if (!group.names.includes(member.name)) group.names.push(member.name);
      if (!group.digests.includes(offer.digest))
        group.digests.push(offer.digest);
      groups.set(key, group);
    }
  }
  const usedFiles = new Set(
    (kit.data.addons.data ?? [])
      .filter((item) => inUse.has(item.entry.digest))
      .map((item) => item.entry.files ?? item.entry.digest),
  );
  const waiting = [...groups.entries()]
    .filter(
      ([key, group]) =>
        !usedFiles.has(key) &&
        !group.digests.some((digest) => inUse.has(digest)),
    )
    .map(([, group]) => group);
  if (session.ended || (session.addons.length === 0 && waiting.length === 0))
    return null;
  const restart =
    room.phase === "running"
      ? " The game loads add-ons when it starts, so restart it to see a new one."
      : "";

  const use = async (offer: RoomOffer) => {
    setFetching((now) => new Set(now).add(offer.digest));
    try {
      kit.data.session.mutate(await roomUseAddon(offer.digest));
      void kit.data.addons.refresh();
      sfx.coin();
      kit.toast(`${offer.title} is in your game.${restart}`);
    } catch (err) {
      kit.toast(String(err), true);
    } finally {
      setFetching((now) => {
        const next = new Set(now);
        next.delete(offer.digest);
        return next;
      });
      loadParts();
    }
  };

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
      {waiting.map(({ offer, names, digests }) => {
        const downloading = fetching.has(offer.digest);
        const done = Math.max(
          0,
          ...parts
            .filter((part) => digests.includes(part.digest))
            .map((part) => part.done),
        );
        const total = offer.package ?? offer.size;
        const percent =
          done > 0 ? Math.min(99, Math.floor((done / total) * 100)) : null;
        const held = (kit.data.addons.data ?? []).find(
          ({ entry }) =>
            entry.addon.publisher === offer.publisher &&
            entry.addon.id === offer.id &&
            !digests.includes(entry.digest) &&
            (offer.files === undefined || entry.files !== offer.files),
        )?.entry;
        const order = held ? newer(offer.version, held.version) : 0;
        const note = !held
          ? ""
          : order > 0
            ? ` · you have v${held.version}`
            : order < 0
              ? ` · older than yours (v${held.version})`
              : " · differs from yours";
        const label = !held
          ? "Use"
          : order > 0
            ? "Update"
            : order < 0
              ? null
              : "Use theirs";
        return (
          <div key={offer.digest} className="line">
            <span>
              <b>{names.join(", ")}</b> {names.length === 1 ? "offers" : "offer"}{" "}
              <b>{offer.title}</b>
              <span className="quiet">
                {" "}
                v{offer.version} · {size(offer.size)}
                {note}
                {percent !== null && ` · ${percent}% downloaded`}
              </span>
            </span>
            {label === null ? null : downloading ? (
              <button
                type="button"
                className="pill"
                onClick={() => void roomCancelAddon(offer.digest)}
              >
                Cancel
              </button>
            ) : (
              <button
                type="button"
                className="pill"
                disabled={kit.busy}
                onClick={() => void use(offer)}
              >
                {percent !== null ? "Resume" : label}
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
