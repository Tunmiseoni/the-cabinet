export const SESSION_EVENT = "cartridge://session";
export const SHORTCUT_EVENT = "cabinet://shortcut";

export interface Look {
  label: [string, string];
  marquee?: [string, string] | null;
  room_style?: string | null;
}

export type Standing = "unsigned" | "unknown" | "trusted";
export type Grant = "none" | "granted" | "withheld";
export type Outlook =
  | "none"
  | "approved"
  | "needs_approval"
  | "needs_trust"
  | "unsigned";

export interface PublisherView {
  standing: Standing;
  fingerprint: string | null;
  name: string | null;
}

export interface CartridgeRef {
  publisher: string;
  id: string;
}

export interface Held {
  version: string;
  digest: string;
  fetchedAt: number;
  lastUsedByRoomAt: number | null;
}

export interface Waiting {
  version: string;
  digest: string;
  seenAt: number;
}

export interface Entry {
  cartridge: CartridgeRef;
  versions: Held[];
  active: string | null;
  pinned: string | null;
  private: boolean;
  settings: Record<string, unknown>;
  waiting: Waiting | null;
}

export type SettingType = "dir" | "file" | "string" | "bool" | "choice";

export interface Setting {
  key: string;
  label: string;
  type: SettingType;
  required: boolean;
  options: string[];
  detect: string | null;
}

export interface AddonSlot {
  slot: string;
  label: string;
  extensions: string[];
  scan?: string;
  install?: string;
  process?: string[];
}

export interface FoundAddon {
  slot: string;
  name: string;
  files: string[];
  size: number;
  added: boolean;
  changed: boolean;
}

export interface FoundFolder {
  slot: string;
  label: string;
  folder: string | null;
  problem: string | null;
  found: FoundAddon[];
}

export interface Listed {
  entry: Entry;
  trust: PublisherView;
  grant: Grant;
  title: string | null;
  look: Look | null;
  settingsSchema: Setting[];
  addonSlots: AddonSlot[];
}

export interface AddonEntry {
  addon: CartridgeRef;
  target: CartridgeRef;
  title: string;
  description: string | null;
  slot: string;
  version: string;
  digest: string;
  files?: string;
  size: number;
  enabled: boolean;
  private: boolean;
  addedAt: number;
  origin: AddonOrigin;
  earlier?: { version: string; digest: string; addedAt: number }[];
  lastUsed?: number;
  keep?: boolean;
}

export type AddonOrigin =
  | { kind: "file" }
  | { kind: "folder"; name: string }
  | { kind: "room"; from: string };

export interface Cleaned {
  addons: string[];
  bytes: number;
}

export interface AddonListed {
  entry: AddonEntry;
  trust: PublisherView;
  targetTitle: string | null;
  inGame: boolean;
}

export interface AddonInspection {
  id: string;
  version: string;
  title: string;
  description: string | null;
  digest: string;
  publisher: string;
  trust: PublisherView;
  target: CartridgeRef;
  targetTitle: string | null;
  slot: string;
  size: number;
  problem: string | null;
  installed: boolean;
}

export interface RoomAddon {
  publisher: string;
  id: string;
  title: string;
  version: string;
  digest: string;
  files?: string;
  size: number;
  package?: number;
  port: number;
}

export interface AddonPart {
  digest: string;
  done: number;
  downloading: boolean;
  of: {
    title: string;
    version: string;
    size: number;
    target: CartridgeRef | null;
  } | null;
}

export interface ActiveAddon {
  publisher: string;
  id: string;
  title: string;
  version: string;
  digest: string;
  slot: string;
  path: string;
}

export interface Inspection {
  id: string;
  version: string;
  title: string;
  description: string | null;
  digest: string;
  publisher: string;
  trust: PublisherView;
  claim: { name: string; takenBy: string | null } | null;
  platforms: string[];
  available: boolean;
  capabilityLines: string[];
  outlook: Outlook;
  settings: Setting[];
  missing: string[];
  look: Look | null;
  installed: boolean;
}

export interface Approval {
  trustPublisher?: string | null;
  capabilities?: boolean;
}

export interface Installed {
  cartridge: CartridgeRef;
  version: string;
  digest: string;
  new: boolean;
  capabilities: Grant;
  caProblem: string | null;
}

export interface Peer {
  name: string;
  host: string;
  port: number;
}

export type Phase = "gathering" | "running" | "closed";

export interface OpenRoom {
  publisher: string;
  id: string;
  title: string;
  version: string;
  digest: string;
  phase: Phase;
  members: number;
  maxMembers: number;
}

export interface Looked {
  peer: Peer;
  error: string | null;
  room: OpenRoom | null;
}

export interface Offer {
  publisher: string;
  id: string;
  title: string;
  version: string;
  digest: string;
  size: number;
  look: Look | null;
  holders: Peer[];
  standing: Standing;
  publisherName: string | null;
  held: boolean;
}

export interface ShelfView {
  offers: Offer[];
  peers: Looked[];
}

export interface Staged {
  path: string;
  inspection: Inspection;
}

export type MemberStatus = "joined" | "starting" | "ready" | "error" | "exited";

export interface RoomMember {
  id: string;
  name: string;
  address: string;
  status: MemberStatus;
  message: string | null;
  addons?: RoomAddon[];
  using?: UsedAddon[];
  app?: string;
  hostPort?: number;
}

export interface Room {
  roomId: string;
  host: string;
  cartridge: CartridgeRef & { version: string; digest: string; title: string };
  maxMembers: number;
  phase: Phase;
  members: RoomMember[];
  message: string | null;
  required?: RoomAddon[];
}

export interface UsedAddon {
  digest: string;
  files?: string;
}

export interface Conflict {
  slot: string;
  titles: string[];
  paths: string[];
}

export type Widget =
  | { kind: "seats"; slots: { label: string; occupant?: string }[] }
  | { kind: "score"; left: number; right: number; label?: string }
  | { kind: "queue"; names: string[] }
  | { kind: "prompt"; text: string; target?: string }
  | { kind: "text"; value: string }
  | { kind: "button"; id: string; label: string };

export interface SessionView {
  role: "host" | "member";
  me: { id: string; name: string };
  room: Room;
  ui: Widget[];
  error: string | null;
  running: string[];
  ended: boolean;
  addons: ActiveAddon[];
  notice: string | null;
}

export interface HelperStatus {
  supported: boolean;
  installed: boolean;
  ready: boolean;
  expectedVersion: number;
  error: string | null;
  blocked: string[];
}

export interface TrustedPublisher {
  fingerprint: string;
  name: string;
  trustedAt: number;
  goesBy: string | null;
}
