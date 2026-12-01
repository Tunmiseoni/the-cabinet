import { colours, type Colours } from "./look";
import type { Listed, Looked, Offer, PublisherView, Standing } from "./types";

export const UNSIGNED = "unsigned";

export interface Card {
  key: string;
  publisher: string;
  id: string;
  title: string;
  version: string | null;
  digest: string | null;
  standing: Standing;
  publisherName: string | null;
  fingerprint: string | null;
  colours: Colours;
  held: boolean;
}

export const cardKey = (publisher: string, id: string) => `${publisher}/${id}`;

export function fromListed(listed: Listed): Card {
  const { entry, trust } = listed;
  const active = entry.versions.find((held) => held.digest === entry.active);
  return {
    key: cardKey(entry.cartridge.publisher, entry.cartridge.id),
    publisher: entry.cartridge.publisher,
    id: entry.cartridge.id,
    title: listed.title ?? entry.cartridge.id,
    version: active?.version ?? null,
    digest: entry.active,
    standing: trust.standing,
    publisherName: trust.name,
    fingerprint: trust.fingerprint,
    colours: colours(entry.cartridge.id, listed.look, trust.standing),
    held: true,
  };
}

export function fromOffer(offer: Offer): Card {
  return {
    key: cardKey(offer.publisher, offer.id),
    publisher: offer.publisher,
    id: offer.id,
    title: offer.title,
    version: offer.version,
    digest: offer.digest,
    standing: offer.standing,
    publisherName: offer.publisherName,
    fingerprint: offer.publisher === UNSIGNED ? null : offer.publisher,
    colours: colours(offer.id, offer.look, offer.standing),
    held: offer.held,
  };
}

export function fromView(
  id: string,
  title: string,
  trust: PublisherView,
  look: Listed["look"],
): Pick<Card, "title" | "standing" | "publisherName" | "fingerprint" | "colours"> {
  return {
    title,
    standing: trust.standing,
    publisherName: trust.name,
    fingerprint: trust.fingerprint,
    colours: colours(id, look, trust.standing),
  };
}

function compareVersions(a: string, b: string): number {
  const parts = (version: string) =>
    version
      .split(/[.+-]/)
      .slice(0, 3)
      .map((part) => Number.parseInt(part, 10) || 0);
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) {
    if (x[i] !== y[i]) return x[i] - y[i];
  }
  return 0;
}

export function friendShelf(offers: Offer[], host: string): Card[] {
  const newest = new Map<string, Offer>();
  for (const offer of offers) {
    if (!offer.holders.some((holder) => holder.host === host)) continue;
    const key = cardKey(offer.publisher, offer.id);
    const seen = newest.get(key);
    if (!seen || compareVersions(offer.version, seen.version) > 0) {
      newest.set(key, offer);
    }
  }
  return [...newest.values()]
    .sort((a, b) => a.title.localeCompare(b.title))
    .map(fromOffer);
}

export function missing(offers: Offer[], host: string, mine: Card[]): number {
  const held = new Set(mine.map((card) => card.key));
  return friendShelf(offers, host).filter((card) => !held.has(card.key))
    .length;
}

export function roomFor(
  peers: Looked[],
  card: Pick<Card, "publisher" | "id">,
): Looked | null {
  return (
    peers.find(
      (looked) =>
        looked.room &&
        looked.room.phase !== "closed" &&
        looked.room.publisher === card.publisher &&
        looked.room.id === card.id,
    ) ?? null
  );
}
