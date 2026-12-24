import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import {
  addonFind,
  addonImport,
  addonInspect,
  addonInstall,
  addonRemove,
  addonSetEnabled,
  addonSetKept,
  addonSetPrivate,
  roomDropAddon,
  roomUseAddon,
  addonClean,
  addonDropPart,
  addonParts,
  roomAddonConflicts,
  roomCancelAddon,
  roomMoveAddon,
  roomRequireAddon,
  addonConflicts,
  addonMove,
} from "../api";
import type { Kit } from "../kit";
import { Seal } from "../parts";
import { sfx } from "../sound";
import type {
  AddonEntry,
  AddonPart,
  Conflict,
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
  const [clashes, setClashes] = useState<Conflict[]>([]);
  useEffect(() => {
    void addonParts()
      .then(setParts)
      .catch(() => setParts([]));
    if (listed.addonSlots.length === 0) return;
    void addonConflicts(publisher, id)
      .then(setClashes)
      .catch(() => setClashes([]));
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
  const keepable = (entry: AddonEntry) =>
    entry.origin?.kind !== "folder" &&
    listed.addonSlots.some(
      (slot) => slot.slot === entry.slot && Boolean(slot.install),
    );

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
      {mine.length > 1 && (
        <span className="quiet">
          Switched-on add-ons load in this order; when two carry the same file,
          the lower one wins.
        </span>
      )}
      {clashes.map((clash) => (
        <span key={clash.titles.join("|")} className="quiet">
          {clash.titles.join(" and ")} both carry {clash.paths.slice(0, 3).join(", ")}
          {clash.paths.length > 3 && ` and ${clash.paths.length - 3} more`}.
        </span>
      ))}
      {mine.map(({ entry, trust, inGame }, index) => (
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
                {inGame && " · in the game"}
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
            {keepable(entry) && (
              <label className="field check">
                <input
                  type="checkbox"
                  checked={Boolean(entry.keep)}
                  disabled={kit.busy}
                  onChange={(event) => {
                    const keep = event.target.checked;
                    void kit.run(async () => {
                      const notes = await addonSetKept(
                        entry.addon.publisher,
                        entry.addon.id,
                        keep,
                      );
                      await refresh();
                      kit.toast(
                        keep
                          ? `${entry.title} stays in ${title}, also when you start it yourself.`
                          : `${entry.title} is out of ${title}; it goes in only during your sessions.`,
                      );
                      for (const note of notes) kit.toast(note, true);
                    });
                  }}
                />
                Keep in the game
              </label>
            )}
            {mine.length > 1 && (
              <span>
                <button
                  type="button"
                  className="pill"
                  aria-label={`Load ${entry.title} earlier`}
                  disabled={kit.busy || index === 0}
                  onClick={() =>
                    void kit.run(async () => {
                      await addonMove(entry.addon.publisher, entry.addon.id, true);
                      await refresh();
                    })
                  }
                >
                  ↑
                </button>{" "}
                <button
                  type="button"
                  className="pill"
                  aria-label={`Load ${entry.title} later`}
                  disabled={kit.busy || index === mine.length - 1}
                  onClick={() =>
                    void kit.run(async () => {
                      await addonMove(entry.addon.publisher, entry.addon.id, false);
                      await refresh();
                    })
                  }
                >
                  ↓
                </button>
              </span>
            )}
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

/** Names the members on another Cabinet version than this one; Cabinets before 2.3 send none. */
export function VersionNotice({ session }: { session: SessionView }) {
  const { room, me } = session;
  const mine = room.members.find((member) => member.id === me.id)?.app;
  if (!mine) return null;
  const others = room.members.filter(
    (member) => member.id !== me.id && member.app !== mine,
  );
  if (others.length === 0) return null;
  const older = others.some(
    (member) => !member.app || newer(member.app, mine) < 0,
  );
  return (
    <div className="line" role="note">
      <span className="quiet">
        {others
          .map(
            (member) =>
              `${member.name} is on ${member.app ? `The Cabinet ${member.app}` : "an older Cabinet"}`,
          )
          .join("; ")}{" "}
        (you're on {mine}).{" "}
        {older
          ? "Older versions don't merge mods with the same files and can't count as having the room's needed add-ons, so ask them to update."
          : "Update to get their newest features."}
      </span>
    </div>
  );
}

function sameAddon(a: { digest: string; files?: string }, b: RoomOffer) {
  return a.digest === b.digest || (a.files !== undefined && a.files === b.files);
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
  const [clashes, setClashes] = useState<Conflict[]>([]);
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
  const inGame = session.addons.map((addon) => addon.digest).join(",");
  useEffect(() => {
    if (session.addons.length < 2) {
      setClashes([]);
      return;
    }
    void roomAddonConflicts()
      .then(setClashes)
      .catch(() => setClashes([]));
  }, [inGame]);

  const host = session.role === "host";
  const needed = room.required ?? [];
  const isNeeded = (offer: RoomOffer) =>
    needed.some((item) => sameAddon(offer, item));
  const myOffers =
    room.members.find((member) => member.id === me.id)?.addons ?? [];
  const missing = room.members
    .map((member) => ({
      name: member.name,
      titles: needed
        .filter(
          (item) => !(member.using ?? []).some((used) => sameAddon(used, item)),
        )
        .map((item) => item.title),
    }))
    .filter((member) => member.titles.length > 0);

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
  const rows = [...groups.entries()]
    .filter(
      ([key, group]) =>
        !usedFiles.has(key) &&
        !group.digests.some((digest) => inUse.has(digest)),
    )
    .map(([, group]) => {
      const { offer, digests } = group;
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
      return { ...group, note, label, needed: isNeeded(offer) };
    })
    .sort((a, b) => Number(b.needed) - Number(a.needed));
  const gettable = rows.filter((row) => row.label !== null);
  const neededHere = gettable.filter((row) => row.needed);
  if (
    session.ended ||
    (session.addons.length === 0 && rows.length === 0 && needed.length === 0)
  )
    return null;
  const restart =
    room.phase === "running"
      ? " The game loads add-ons when it starts, so restart it to see a new one."
      : "";

  const fetchOne = async (offer: RoomOffer) => {
    setFetching((now) => new Set(now).add(offer.digest));
    try {
      kit.data.session.mutate(await roomUseAddon(offer.digest));
      return true;
    } catch (err) {
      kit.toast(String(err), true);
      return false;
    } finally {
      setFetching((now) => {
        const next = new Set(now);
        next.delete(offer.digest);
        return next;
      });
      loadParts();
    }
  };

  const use = async (offer: RoomOffer) => {
    if (await fetchOne(offer)) {
      void kit.data.addons.refresh();
      sfx.coin();
      kit.toast(`${offer.title} is in your game.${restart}`);
    }
  };

  const getAll = async (list: typeof rows) => {
    let got = 0;
    for (const row of list) {
      if (await fetchOne(row.offer)) got += 1;
      else break;
    }
    void kit.data.addons.refresh();
    if (got > 0) {
      sfx.coin();
      kit.toast(
        `${got} add-on${got === 1 ? " is" : "s are"} in your game.${restart}`,
      );
    }
  };

  const needToggle = (offer: RoomOffer) =>
    host && (
      <label className="field check">
        <input
          type="checkbox"
          checked={isNeeded(offer)}
          disabled={kit.busy}
          onChange={(event) =>
            void kit.run(async () => {
              await roomRequireAddon(offer.digest, event.target.checked);
            })
          }
        />
        Needed
      </label>
    );

  return (
    <div className="room-addons" aria-label="Add-ons">
      {needed.length > 0 && (
        <div className="line">
          <span>
            <b>The room needs</b>
            <span className="quiet">
              {" "}
              · {needed.map((item) => item.title).join(", ")}
              {missing.length > 0
                ? ` · still missing: ${missing
                    .map((member) => `${member.name} (${member.titles.join(", ")})`)
                    .join("; ")}`
                : " · everyone has them"}
            </span>
          </span>
        </div>
      )}
      {session.addons.length > 0 && (
        <div className="line">
          <span>
            <b>Add-ons in your game</b>
            <span className="quiet">
              {" "}
              · loaded in this order; when two carry the same file, the lower one wins
            </span>
          </span>
        </div>
      )}
      {session.addons.map((addon, index) => {
        const offer = myOffers.find((mine) =>
          sameAddon({ digest: addon.digest }, mine),
        );
        return (
          <div key={addon.digest} className="line">
            <span>{addon.title}</span>
            <span>
              {offer && needToggle(offer)}{" "}
              {session.addons.length > 1 && (
                <>
                  <button
                    type="button"
                    className="pill"
                    aria-label={`Load ${addon.title} earlier`}
                    disabled={kit.busy || index === 0}
                    onClick={() =>
                      void kit.run(async () => {
                        kit.data.session.mutate(
                          await roomMoveAddon(addon.digest, true),
                        );
                      })
                    }
                  >
                    ↑
                  </button>{" "}
                  <button
                    type="button"
                    className="pill"
                    aria-label={`Load ${addon.title} later`}
                    disabled={kit.busy || index === session.addons.length - 1}
                    onClick={() =>
                      void kit.run(async () => {
                        kit.data.session.mutate(
                          await roomMoveAddon(addon.digest, false),
                        );
                      })
                    }
                  >
                    ↓
                  </button>{" "}
                </>
              )}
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
            </span>
          </div>
        );
      })}
      {clashes.map((clash) => (
        <span key={clash.titles.join("|")} className="quiet">
          {clash.titles.join(" and ")} both carry {clash.paths.slice(0, 3).join(", ")}
          {clash.paths.length > 3 && ` and ${clash.paths.length - 3} more`}; the
          lower one in the list wins.
        </span>
      ))}
      {gettable.length > 1 && (
        <div className="line">
          <span className="quiet">
            Get them before the match, so nobody waits once it starts.
          </span>
          <span>
            {neededHere.length > 0 && neededHere.length < gettable.length && (
              <>
                <button
                  type="button"
                  className="pill"
                  disabled={kit.busy || fetching.size > 0}
                  onClick={() => void getAll(neededHere)}
                >
                  Get the needed ones
                </button>{" "}
              </>
            )}
            <button
              type="button"
              className="pill"
              disabled={kit.busy || fetching.size > 0}
              onClick={() => void getAll(gettable)}
            >
              Get all {gettable.length}
            </button>
          </span>
        </div>
      )}
      {rows.map(({ offer, names, digests, note, label, needed: wanted }) => {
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
        return (
          <div key={offer.digest} className="line">
            <span>
              <b>{names.join(", ")}</b> {names.length === 1 ? "offers" : "offer"}{" "}
              <b>{offer.title}</b>
              <span className="quiet">
                {" "}
                v{offer.version} · {size(offer.size)}
                {wanted && " · needed by the room"}
                {note}
                {percent !== null && ` · ${percent}% downloaded`}
              </span>
            </span>
            <span>
              {needToggle(offer)}{" "}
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
                  disabled={kit.busy || fetching.size > 0}
                  onClick={() => void use(offer)}
                >
                  {percent !== null ? "Resume" : label}
                </button>
              )}
            </span>
          </div>
        );
      })}
    </div>
  );
}
