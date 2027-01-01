import { useEffect, useRef, useState } from "react";
import { cartridgeInstall } from "../api";
import { useControls, type Control } from "../controls";
import { useScene, type Kit } from "../kit";
import { AMBER, HOUSE, longKey } from "../look";
import { cardKey, fromView } from "../model";
import { Seal } from "../parts";
import { sfx } from "../sound";
import type { Approval, Inspection } from "../types";
import { cleaned, SettingsFields, type Values } from "./SettingsFields";

export function AddScreen({ kit }: { kit: Kit }) {
  const adding = kit.adding;
  if (!adding) return <Intro kit={kit} />;
  return (
    <Review
      key={adding.inspection.digest}
      kit={kit}
      path={adding.path}
      inspection={adding.inspection}
      from={adding.from}
    />
  );
}

function Intro({ kit }: { kit: Kit }) {
  useScene(kit, {
    marquee: "New Cartridge",
    colours: HOUSE,
    ghost: null,
    dir: 1,
  });
  useControls({
    A: { label: "Choose a file", run: kit.pickFile },
    B: {
      label: "Back",
      run: () => {
        sfx.back();
        kit.go(kit.back);
      },
    },
    Y: {
      label: "Friends' shelves",
      run: () => {
        sfx.select();
        kit.go("friends");
      },
    },
  });
  return (
    <section className="v v-add" aria-label="Add cartridge">
      <div className="empty">
        <span className="eyebrow">Add cartridge</span>
        <h2>Add a cartridge to your shelf</h2>
        <p>
          Cartridges your friends have are on their shelves, ready to pull. A
          cartridge file someone sent you (a <b>.cart</b>) can be added from
          here.
        </p>
        <p>
          Before anything is added you see who signed it and what it can
          change on this computer.
        </p>
      </div>
    </section>
  );
}

function Review({
  kit,
  path,
  inspection,
  from,
}: {
  kit: Kit;
  path: string;
  inspection: Inspection;
  from: string | null;
}) {
  const [values, setValues] = useState<Values>(() =>
    Object.fromEntries(
      Object.entries(
        kit.data.list.data?.find(
          (item) =>
            item.entry.cartridge.publisher === inspection.publisher &&
            item.entry.cartridge.id === inspection.id,
        )?.entry.settings ?? {},
      ).filter(([key]) =>
        inspection.settings.some((setting) => setting.key === key),
      ),
    ),
  );
  const claim = inspection.claim;
  const claimed = claim && !claim.takenBy ? claim.name : null;
  const [name, setName] = useState("");
  const nameRef = useRef<HTMLInputElement>(null);
  const card = fromView(
    inspection.id,
    inspection.title,
    inspection.trust,
    inspection.look,
  );
  const standing = inspection.trust.standing;
  const special = inspection.capabilityLines.length > 0;

  useEffect(() => {
    if (standing === "unknown" && !claimed) nameRef.current?.focus();
  }, [standing, claimed]);

  useScene(kit, {
    marquee: inspection.installed ? inspection.title : "New Cartridge",
    colours: standing === "trusted" ? card.colours.marquee : AMBER,
    ghost: card,
    dir: 1,
  });

  const leave = () => {
    sfx.back();
    kit.setAdding(null);
    kit.go(kit.back === "add" ? "shelf" : kit.back);
  };

  const install = (approval: Approval, note: string) =>
    void kit.run(async () => {
      const installed = await cartridgeInstall(path, cleaned(values), approval);
      await kit.data.list.refresh();
      void kit.data.shelf.refresh();
      kit.setAdding(null);
      sfx.coin();
      kit.showOnShelf(cardKey(installed.cartridge.publisher, installed.cartridge.id));
      if (installed.caProblem) kit.toast(installed.caProblem, true);
      else kit.toast(note);
    });

  let A: Control | null = null;
  let X: Control | null = null;
  if (inspection.installed) {
    A = {
      label: "Go to shelf",
      run: () => {
        kit.setAdding(null);
        kit.showOnShelf(cardKey(inspection.publisher, inspection.id));
      },
    };
  } else if (!inspection.available) {
    A = null;
  } else if (standing === "unknown") {
    A = {
      label: claimed ? `Trust ${claimed} and add` : "Trust and add",
      run: () => {
        const trimmed = claimed ?? name.trim();
        if (!trimmed) {
          sfx.deny();
          kit.toast("Give the publisher a name first.", true);
          nameRef.current?.focus();
          return;
        }
        install(
          { trustPublisher: trimmed, capabilities: true },
          `${inspection.title} is on your shelf. You now trust ${trimmed}.`,
        );
      },
    };
    X = {
      label: special ? "Add without its changes" : "Add without trusting",
      run: () =>
        install(
          {},
          `${inspection.title} is on your shelf${special ? ", with its special changes withheld" : ""}.`,
        ),
    };
  } else if (standing === "unsigned") {
    A = {
      label: special ? "Add without its changes" : "Add anyway",
      run: () =>
        install({}, `${inspection.title} is on your shelf, unsigned.`),
    };
  } else {
    A = {
      label: inspection.outlook === "needs_approval" ? "Approve and add" : "Add",
      run: () =>
        install(
          { capabilities: true },
          `${inspection.title} is on your shelf.`,
        ),
    };
  }

  useControls({
    A,
    B: { label: inspection.installed ? "Back" : "Not now", run: leave },
    X,
  });

  if (inspection.installed) {
    return (
      <section className="v v-add" aria-label="Add cartridge">
        <div className="done">
          <span className="eyebrow">Your shelf</span>
          <h2>{inspection.title} is already on your shelf</h2>
          <Seal
            standing={standing}
            name={inspection.trust.name}
            fingerprint={inspection.trust.fingerprint}
          />
        </div>
      </section>
    );
  }

  const needsOk =
    inspection.outlook === "needs_trust" ||
    inspection.outlook === "needs_approval" ||
    inspection.outlook === "unsigned";

  return (
    <section className="v v-add" aria-label="Add cartridge">
      <h2>Add {inspection.title} to your shelf?</h2>
      <div className="addgrid">
        <div
          className="who"
          style={
            standing === "trusted"
              ? { borderLeftColor: "var(--trusted)" }
              : undefined
          }
        >
          <span className="lbl">Signed by</span>
          {standing === "trusted" ? (
            <Seal
              standing={standing}
              name={inspection.trust.name}
              fingerprint={inspection.trust.fingerprint}
            />
          ) : (
            <>
              <b>
                {standing === "unsigned"
                  ? "Nobody (unsigned)"
                  : (claimed ?? "Unknown publisher")}
              </b>
              {inspection.trust.fingerprint && (
                <span className="kfp">
                  {longKey(inspection.trust.fingerprint)}
                </span>
              )}
              {standing === "unknown" && (
                <span className="newkey">New key</span>
              )}
            </>
          )}
          <span>
            {standing === "unknown"
              ? claimed
                ? `You haven't trusted ${claimed}'s key before.`
                : "You haven't trusted this key before."
              : standing === "unsigned"
                ? "No one vouches for this file."
                : "A key you already trust."}
            {from ? ` Found on ${from}'s shelf` : " From a file"}, version{" "}
            {inspection.version}.
          </span>
          {claim?.takenBy && (
            <span className="kwarn">
              It says it was made by {claim.name}, but the {claim.name} you
              trust
              {claim.takenBy.toLowerCase() !== claim.name.toLowerCase()
                ? ` (you call them ${claim.takenBy})`
                : ""}{" "}
              signs with a different key. It may not be them.
            </span>
          )}
          {standing === "unknown" && !claimed && (
            <label className="field">
              <span>Who made it?</span>
              <input
                ref={nameRef}
                type="text"
                placeholder="A name you'll recognise"
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
              <small>Shown wherever this key's cartridges appear.</small>
            </label>
          )}
        </div>
        <div className="wants">
          {!inspection.available ? (
            <>
              <h3>Not for this computer</h3>
              <p className="addnote">
                This cartridge is built for {inspection.platforms.join(", ")}.
              </p>
            </>
          ) : (
            <>
              <h3>If you add it, it can</h3>
              <ul>
                {inspection.capabilityLines.map((line) => (
                  <li key={line} className="priv">
                    <span>
                      {line}
                      {needsOk && <span className="need">Needs trust</span>}
                    </span>
                  </li>
                ))}
                <li>
                  <span>
                    Run its own programs while you're in a room
                    <small>Stopped, with everything they started, when you leave.</small>
                  </span>
                </li>
                {inspection.settings.length > 0 && (
                  <li>
                    <span>
                      Ask you for {inspection.settings.length} setting
                      {inspection.settings.length > 1 ? "s" : ""}
                      <small>It sees only what you give it.</small>
                    </span>
                  </li>
                )}
              </ul>
              {inspection.description && (
                <p className="addnote">{inspection.description}</p>
              )}
            </>
          )}
        </div>
      </div>
      {inspection.available && inspection.missing.length > 0 && (
        <p className="addnote">
          Fill in {inspection.missing.join(", ")} before adding it.
        </p>
      )}
      {inspection.available && inspection.settings.length > 0 && (
        <SettingsFields
          schema={inspection.settings}
          values={values}
          onChange={setValues}
        />
      )}
      {standing === "unknown" && (
        <p className="addnote">
          Trust and add also trusts this key for other cartridges it signs
          {claimed ? `; you can rename ${claimed} in Settings` : ""}.
          {special
            ? " Without trust it is added, but its special changes stay off."
            : ""}
        </p>
      )}
    </section>
  );
}
