import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { collectDiagnostics, openLogsDir, setConfig } from "@/lib/api";
import { useInvoke } from "@/lib/query";
import type { Config } from "@/lib/types";
import type { Updater } from "@/lib/updater";
import {
  cartridgeApproveCapabilities,
  cartridgeForgetPublisher,
  cartridgePin,
  cartridgePublishers,
  cartridgeSetPrivate,
  cartridgeSetSettings,
  cartridgeTrustPublisher,
  cartridgeUninstall,
  helperInstall,
  helperUninstall,
  shelfAcceptUpdate,
} from "../api";
import { useControls } from "../controls";
import { useScene, type Kit } from "../kit";
import { joinRoom } from "../join";
import { HOUSE, longKey } from "../look";
import { fromListed } from "../model";
import { Seal } from "../parts";
import { sfx } from "../sound";
import type { Listed } from "../types";
import { CartridgeAddons } from "./Addons";
import { cleaned, SettingsFields, type Values } from "./SettingsFields";

type Section = "cartridges" | "publishers" | "helper" | "app" | "developer";

const SECTION_LABELS: Record<Section, string> = {
  cartridges: "Cartridges",
  publishers: "Publishers",
  helper: "Helper",
  app: "App",
  developer: "Developer",
};

export function SettingsScreen({
  kit,
  updater,
}: {
  kit: Kit;
  updater: Updater;
}) {
  const sections: Section[] = [
    "cartridges",
    "publishers",
    "helper",
    "app",
    ...(kit.developer ? (["developer"] as const) : []),
  ];
  const [section, setSection] = useState<Section>("cartridges");
  const at = Math.max(0, sections.indexOf(section));

  useScene(kit, {
    marquee: "Settings",
    colours: HOUSE,
    ghost: null,
    dir: 1,
  });

  useControls({
    B: {
      label: "Back",
      run: () => {
        sfx.back();
        kit.go(kit.back);
      },
    },
    moveVertical: (step) => {
      const next = at + step;
      if (next < 0 || next >= sections.length) {
        sfx.deny();
        return;
      }
      sfx.move();
      setSection(sections[next]);
    },
  });

  return (
    <section className="v v-settings" aria-label="Settings">
      <nav className="sections" aria-label="Settings sections">
        {sections.map((item) => (
          <button
            key={item}
            type="button"
            className="fr"
            aria-current={item === sections[at] ? "true" : undefined}
            onClick={() => {
              sfx.select();
              setSection(item);
            }}
          >
            <span className="nm">{SECTION_LABELS[item]}</span>
          </button>
        ))}
      </nav>
      <div className="pane">
        {sections[at] === "cartridges" && <Cartridges kit={kit} />}
        {sections[at] === "publishers" && <Publishers kit={kit} />}
        {sections[at] === "helper" && <Helper kit={kit} />}
        {sections[at] === "app" && <App kit={kit} updater={updater} />}
        {sections[at] === "developer" && (
          <Developer kit={kit} />
        )}
      </div>
    </section>
  );
}

function Cartridges({ kit }: { kit: Kit }) {
  const listed = (kit.data.list.data ?? []).filter(
    (item) => item.entry.active,
  );
  const [picked, setPicked] = useState<string | null>(null);
  const current =
    listed.find(
      (item) =>
        `${item.entry.cartridge.publisher}/${item.entry.cartridge.id}` ===
        picked,
    ) ?? listed[0];

  if (!current) {
    return (
      <div className="block">
        <h3>Cartridges</h3>
        <p className="quiet">Nothing on your shelf yet.</p>
      </div>
    );
  }

  return (
    <div className="block">
      <h3>Cartridges</h3>
      <div className="picker">
        {listed.map((item) => {
          const key = `${item.entry.cartridge.publisher}/${item.entry.cartridge.id}`;
          return (
            <button
              key={key}
              type="button"
              className="pill"
              aria-pressed={item === current}
              onClick={() => setPicked(key)}
            >
              {item.title ?? item.entry.cartridge.id}
            </button>
          );
        })}
      </div>
      <CartridgeDetail
        key={`${current.entry.cartridge.publisher}/${current.entry.cartridge.id}`}
        kit={kit}
        listed={current}
      />
    </div>
  );
}

function CartridgeDetail({ kit, listed }: { kit: Kit; listed: Listed }) {
  const card = fromListed(listed);
  const { entry } = listed;
  const [values, setValues] = useState<Values>(entry.settings);
  const [name, setName] = useState("");
  const [confirm, setConfirm] = useState(false);
  const inUse =
    kit.data.live?.room.cartridge.publisher === card.publisher &&
    kit.data.live?.room.cartridge.id === card.id;

  const refresh = async () => {
    await kit.data.list.refresh();
    void kit.data.shelf.refresh();
  };

  return (
    <div className="detail">
      <div className="head">
        <b className="name">{card.title}</b>
        <Seal
          standing={card.standing}
          name={card.publisherName}
          fingerprint={card.fingerprint}
        />
      </div>
      <div className="versions">
        <span className="quiet">
          {entry.pinned
            ? "Pinned: it stays on this version until you unpin it."
            : "Follows the newest version you have."}
        </span>
        {entry.versions.map((held) => {
          const pinned = held.digest === entry.pinned;
          return (
            <div key={held.digest} className="line">
              <span>
                v{held.version}
                {held.digest === entry.active && (
                  <span className="quiet"> · in use</span>
                )}
                {pinned && <span className="quiet"> · pinned</span>}
              </span>
              <button
                type="button"
                className="pill"
                aria-pressed={pinned}
                disabled={kit.busy || inUse}
                onClick={() =>
                  void kit.run(async () => {
                    await cartridgePin(
                      card.publisher,
                      card.id,
                      pinned ? null : held.digest,
                    );
                    await refresh();
                    kit.toast(
                      pinned
                        ? `${card.title} follows the newest version again.`
                        : `${card.title} stays on v${held.version}.`,
                    );
                  })
                }
              >
                {pinned ? "Unpin" : "Pin"}
              </button>
            </div>
          );
        })}
      </div>

      {card.standing === "unknown" && (
        <div className="form">
          <label className="field">
            <span>Trust this publisher as</span>
            <div className="row2">
              <input
                type="text"
                placeholder="A name you'll recognise"
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
              <button
                type="button"
                className="pill"
                disabled={!name.trim() || kit.busy}
                onClick={() =>
                  void kit.run(async () => {
                    await cartridgeTrustPublisher(card.publisher, name.trim());
                    await refresh();
                    kit.toast(`You now trust ${name.trim()}.`);
                  })
                }
              >
                Trust
              </button>
            </div>
            <small>
              Key {longKey(card.fingerprint)}. Trusting it lets its cartridges
              make the changes they ask for, once you approve them.
            </small>
          </label>
        </div>
      )}

      {listed.grant === "withheld" && card.standing === "trusted" && (
        <div className="line">
          <span>Its special changes are switched off.</span>
          <button
            type="button"
            className="pill"
            disabled={kit.busy}
            onClick={() =>
              void kit.run(async () => {
                await cartridgeApproveCapabilities(card.publisher, card.id);
                await refresh();
                kit.toast(`${card.title}'s changes are approved.`);
              })
            }
          >
            Approve them
          </button>
        </div>
      )}

      {entry.waiting && (
        <div className="line">
          <span>
            Update {entry.waiting.version} is waiting: it asks for new changes.
          </span>
          <button
            type="button"
            className="pill"
            disabled={kit.busy || inUse}
            onClick={() =>
              void kit.run(async () => {
                await shelfAcceptUpdate(card.publisher, card.id);
                await refresh();
                kit.toast(`${card.title} ${entry.waiting?.version} is ready.`);
              })
            }
          >
            Accept update
          </button>
        </div>
      )}

      {listed.settingsSchema.length > 0 && (
        <div className="form">
          <SettingsFields
            schema={listed.settingsSchema}
            values={values}
            onChange={setValues}
          />
          <div>
            <button
              type="button"
              className="pill"
              disabled={kit.busy}
              onClick={() =>
                void kit.run(async () => {
                  await cartridgeSetSettings(
                    card.publisher,
                    card.id,
                    cleaned(values),
                  );
                  await refresh();
                  sfx.select();
                  kit.toast("Settings saved.");
                })
              }
            >
              Save settings
            </button>
          </div>
        </div>
      )}

      <CartridgeAddons kit={kit} listed={listed} />

      <label className="field check">
        <input
          type="checkbox"
          checked={!entry.private}
          disabled={kit.busy}
          onChange={(event) =>
            void kit.run(async () => {
              await cartridgeSetPrivate(
                card.publisher,
                card.id,
                !event.target.checked,
              );
              await refresh();
            })
          }
        />
        Share it on my shelf so friends can pull it
      </label>

      <div className="line">
        <span className="quiet">
          {inUse
            ? "In use by your room."
            : "Removes it and undoes what it set up on this computer."}
        </span>
        <button
          type="button"
          className="pill danger"
          disabled={kit.busy || inUse}
          onClick={() => {
            if (!confirm) {
              setConfirm(true);
              return;
            }
            void kit.run(async () => {
              const warnings = await cartridgeUninstall(card.publisher, card.id);
              await refresh();
              sfx.back();
              kit.toast(
                warnings.length
                  ? `${card.title} removed. ${warnings.join(" ")}`
                  : `${card.title} removed.`,
                warnings.length > 0,
              );
            });
          }}
          onBlur={() => setConfirm(false)}
        >
          {confirm ? "Press again to uninstall" : "Uninstall"}
        </button>
      </div>
    </div>
  );
}

function Publishers({ kit }: { kit: Kit }) {
  const publishers = useInvoke("publishers", cartridgePublishers);
  const [confirm, setConfirm] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [newName, setNewName] = useState("");
  const list = publishers.data ?? [];
  const rename = (fingerprint: string) =>
    void kit.run(async () => {
      const name = newName.trim();
      await cartridgeTrustPublisher(fingerprint, name);
      await publishers.refresh();
      await kit.data.list.refresh();
      void kit.data.shelf.refresh();
      setRenaming(null);
      kit.toast(`Renamed to ${name}.`);
    });
  return (
    <div className="block">
      <h3>Publishers you trust</h3>
      <p className="quiet">
        Their cartridges may make the changes you approved, and their updates
        arrive by themselves. Forgetting one switches those changes off again.
      </p>
      {list.length === 0 && <p className="quiet">None yet.</p>}
      {list.map((publisher) => (
        <div key={publisher.fingerprint} className="line">
          {renaming === publisher.fingerprint ? (
            <div className="row2">
              <input
                type="text"
                autoFocus
                value={newName}
                onChange={(event) => setNewName(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" && newName.trim())
                    rename(publisher.fingerprint);
                  if (event.key === "Escape") setRenaming(null);
                }}
              />
              <button
                type="button"
                className="pill"
                disabled={!newName.trim() || kit.busy}
                onClick={() => rename(publisher.fingerprint)}
              >
                Save
              </button>
            </div>
          ) : (
            <span>
              <b>{publisher.name}</b>{" "}
              <span className="kfp">{longKey(publisher.fingerprint)}</span>
              <small className="quiet">
                {publisher.goesBy &&
                publisher.goesBy.toLowerCase() !== publisher.name.toLowerCase()
                  ? ` · goes by ${publisher.goesBy}`
                  : ""}
                {" "}
                · since {new Date(publisher.trustedAt).toLocaleDateString()}
              </small>
            </span>
          )}
          {renaming !== publisher.fingerprint && (
            <button
              type="button"
              className="pill"
              disabled={kit.busy}
              onClick={() => {
                setNewName(publisher.name);
                setRenaming(publisher.fingerprint);
              }}
            >
              Rename
            </button>
          )}
          <button
            type="button"
            className="pill danger"
            disabled={kit.busy}
            onBlur={() => setConfirm(null)}
            onClick={() => {
              if (confirm !== publisher.fingerprint) {
                setConfirm(publisher.fingerprint);
                return;
              }
              void kit.run(async () => {
                await cartridgeForgetPublisher(publisher.fingerprint);
                await publishers.refresh();
                await kit.data.list.refresh();
                kit.toast(`Forgot ${publisher.name}.`);
              });
            }}
          >
            {confirm === publisher.fingerprint ? "Press again to forget" : "Forget"}
          </button>
        </div>
      ))}
    </div>
  );
}

function Helper({ kit }: { kit: Kit }) {
  const status = kit.data.helper;
  const helper = status.data;
  const behind = (helper?.blocked ?? []).map(
    (key) => kit.data.cards.find((card) => card.key === key)?.title ?? key,
  );
  const needs = behind.length === 1 ? "needs" : "need";
  const state = !helper
    ? "Checking…"
    : !helper.supported
      ? "Not available on this computer."
      : helper.ready
        ? behind.length
          ? `Installed, but ${behind.join(", ")} ${needs} it installed again.`
          : "Installed and running."
        : helper.installed
          ? "Installed, but not answering."
          : behind.length
            ? `Not installed. ${behind.join(", ")} ${needs} it.`
            : "Not installed.";
  const install = () =>
    void kit.run(async () => {
      await helperInstall();
      await status.refresh();
      kit.toast("Helper installed.");
    });
  return (
    <div className="block">
      <h3>Helper</h3>
      <p className="quiet">
        A small background service that makes the temporary system changes
        some cartridges need, such as pointing a game's server name at the
        room's host. It undoes each change when you leave the room, and
        cartridges never get administrator rights themselves. Cartridges
        that need no changes work without it.
      </p>
      <p>
        <b>{state}</b>
        {helper?.error && <span className="quiet"> {helper.error}</span>}
      </p>
      {helper?.supported && !helper.installed && (
        <div className="line">
          <span className="quiet">
            Installing asks for your computer's administrator password once.
          </span>
          <button type="button" className="pill" disabled={kit.busy} onClick={install}>
            Install helper
          </button>
        </div>
      )}
      {helper?.supported && helper.installed && (
        <>
          <div className="line">
            <span className="quiet">
              Installing it again approves what your cartridges need now, and
              brings it up to date with this app.
            </span>
            <button type="button" className="pill" disabled={kit.busy} onClick={install}>
              Reinstall
            </button>
          </div>
          <div className="line">
            <span className="quiet">Removing it undoes anything it still holds.</span>
            <button
              type="button"
              className="pill danger"
              disabled={kit.busy}
              onClick={() =>
                void kit.run(async () => {
                  await helperUninstall();
                  await status.refresh();
                  kit.toast("Helper removed.");
                })
              }
            >
              Remove helper
            </button>
          </div>
        </>
      )}
    </div>
  );
}

function Toggle({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  hint: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="setting">
      <span className="what">
        <b>{label}</b>
        <small>{hint}</small>
      </span>
      <input
        type="checkbox"
        role="switch"
        className="switch"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
    </label>
  );
}

function TextSetting({
  label,
  hint,
  value,
  placeholder,
  numeric,
  onSave,
}: {
  label: string;
  hint: string;
  value: string;
  placeholder?: string;
  numeric?: boolean;
  onSave: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => {
    if (draft.trim() !== value) onSave(draft.trim());
  };
  return (
    <label className="setting">
      <span className="what">
        <b>{label}</b>
        <small>{hint}</small>
      </span>
      <input
        type="text"
        inputMode={numeric ? "numeric" : undefined}
        className={numeric ? "short" : undefined}
        placeholder={placeholder}
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
          if (event.key === "Escape") setDraft(value);
        }}
      />
    </label>
  );
}

function App({ kit, updater }: { kit: Kit; updater: Updater }) {
  const config = kit.data.config.data;
  const [version, setVersion] = useState("");
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    void getVersion().then(setVersion).catch(() => undefined);
  }, []);

  if (!config) return <p className="quiet">Loading…</p>;

  const save = (change: Partial<Config>, saved: string) =>
    void kit.run(async () => {
      kit.data.config.mutate(await setConfig({ ...config, ...change }));
      kit.toast(saved);
    });

  return (
    <div className="block">
      <section className="group" aria-label="You">
        <h3>You</h3>
        <TextSetting
          label="Name"
          hint="What friends see in rooms. Empty uses this computer's tailnet name."
          placeholder="Tailnet name"
          value={config.handle ?? ""}
          onSave={(value) => save({ handle: value || null }, "Name saved.")}
        />
      </section>

      <section className="group" aria-label="Playing">
        <h3>Playing</h3>
        <Toggle
          label="Show the game inside the cabinet"
          hint="During a match the game fills the screen and the score moves to the marquee."
          checked={config.cabinetMode}
          disabled={kit.busy}
          onChange={(checked) =>
            save(
              { cabinetMode: checked },
              checked
                ? "Games now show inside the cabinet."
                : "Games now open in their own window.",
            )
          }
        />
        <Toggle
          label="Minimise The Cabinet while I play"
          hint="The Cabinet gets out of the way when a match starts and comes back when it ends."
          checked={config.minimiseWhilePlaying}
          disabled={kit.busy || config.cabinetMode}
          onChange={(checked) =>
            save(
              { minimiseWhilePlaying: checked },
              checked
                ? "The Cabinet now minimises during a match."
                : "The Cabinet now stays open during a match.",
            )
          }
        />
      </section>

      <section className="group" aria-label="Desktop">
        <h3>Desktop</h3>
        <Toggle
          label="Put cartridges on the desktop"
          hint="Each cartridge gets a shortcut that opens it here, and joins a friend's room for it when one is open."
          checked={config.desktopShortcuts}
          disabled={kit.busy}
          onChange={(checked) =>
            save(
              { desktopShortcuts: checked },
              checked
                ? "Your cartridges are on the desktop."
                : "The cartridge shortcuts are gone from the desktop.",
            )
          }
        />
      </section>

      <section className="group" aria-label="Updates">
        <h3>Updates</h3>
        <div className="setting">
          <span className="what">
            <b>The Cabinet {version}</b>
            <small>
              {updater.update
                ? `Version ${updater.update.version} is ready to install.`
                : updater.error
                  ? updater.error
                  : updater.upToDate
                    ? "You have the latest version."
                    : "Updates install in place and restart the app."}
            </small>
          </span>
          {updater.update ? (
            <button
              type="button"
              className="pill"
              disabled={updater.installing}
              onClick={() => void updater.install()}
            >
              {updater.installing ? "Updating…" : "Install and restart"}
            </button>
          ) : (
            <button
              type="button"
              className="pill"
              disabled={updater.checking}
              onClick={() => void updater.check()}
            >
              {updater.checking ? "Checking…" : "Check for updates"}
            </button>
          )}
        </div>
      </section>

      <section className="group" aria-label="Troubleshooting">
        <h3>Troubleshooting</h3>
        <Toggle
          label="Detailed logs"
          hint="Records more about what the app does. Turn on when chasing a problem."
          checked={config.verboseLogging}
          disabled={kit.busy}
          onChange={(checked) =>
            save(
              { verboseLogging: checked },
              checked ? "Detailed logs on." : "Detailed logs off.",
            )
          }
        />
        <div className="setting">
          <span className="what">
            <b>Logs</b>
            <small>{note ?? "Send these to whoever is helping you."}</small>
          </span>
          <span className="buttons">
            <button
              type="button"
              className="pill"
              onClick={() =>
                void openLogsDir()
                  .then((dir) => setNote(`Opened ${dir}`))
                  .catch((err) => setNote(String(err)))
              }
            >
              Open folder
            </button>
            <button
              type="button"
              className="pill"
              disabled={kit.busy}
              onClick={() =>
                void kit.run(async () => {
                  const result = await collectDiagnostics();
                  setNote(`Saved ${result.path}`);
                })
              }
            >
              Collect diagnostics
            </button>
          </span>
        </div>
      </section>

      <section className="group" aria-label="Advanced">
        <h3>Advanced</h3>
        <TextSetting
          label="Port"
          hint="Where friends reach your shelf and rooms. Everyone in the group must use the same one."
          numeric
          value={String(config.beaconPort)}
          onSave={(value) => {
            const port = Number.parseInt(value, 10);
            if (!Number.isInteger(port) || port < 1024 || port > 65535) {
              kit.toast("The port must be a number from 1024 to 65535.", true);
              return;
            }
            save({ beaconPort: port }, "Port saved.");
          }}
        />
        <Toggle
          label="Developer mode"
          hint="Hosting on this computer only and joining by address. Turns itself off when the app restarts."
          checked={config.developerMode}
          disabled={kit.busy}
          onChange={(checked) =>
            save(
              { developerMode: checked },
              checked ? "Developer mode on." : "Developer mode off.",
            )
          }
        />
      </section>
    </div>
  );
}

function Developer({ kit }: { kit: Kit }) {
  const port = kit.data.config.data?.beaconPort ?? 0;
  const [address, setAddress] = useState("127.0.0.1");
  const [loopback, setLoopback] = useState(true);
  return (
    <div className="block">
      <h3>Join a room by address</h3>
      <div className="form">
        <label className="field">
          <span>Host</span>
          <div className="row2">
            <input
              type="text"
              value={address}
              onChange={(event) => setAddress(event.target.value)}
            />
            <button
              type="button"
              className="pill"
              disabled={kit.busy || Boolean(kit.data.live) || !address.trim()}
              onClick={() =>
                void kit.run(() => {
                  const [host, given] = address.trim().split(":");
                  return joinRoom(
                    kit,
                    host,
                    given ? Number.parseInt(given, 10) : port,
                    host,
                    loopback,
                  );
                })
              }
            >
              Join
            </button>
          </div>
          <small>Port {port} unless you add one, as in 127.0.0.1:{port}.</small>
        </label>
        <label className="field check">
          <input
            type="checkbox"
            checked={loopback}
            onChange={(event) => setLoopback(event.target.checked)}
          />
          Join without the tailnet (this computer only)
        </label>
      </div>
    </div>
  );
}
