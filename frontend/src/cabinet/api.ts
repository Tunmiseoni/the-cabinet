import { invoke } from "@tauri-apps/api/core";
import type {
  AddonEntry,
  AddonPart,
  Cleaned,
  Conflict,
  AddonInspection,
  AddonListed,
  Approval,
  CartridgeRef,
  FoundFolder,
  HelperStatus,
  Inspection,
  Installed,
  Listed,
  SessionView,
  ShelfView,
  Staged,
  TrustedPublisher,
} from "./types";

type Settings = Record<string, unknown>;

export const cartridgeList = () => invoke<Listed[]>("cartridge_list");

export const cartridgeInspect = (path: string) =>
  invoke<Inspection>("cartridge_inspect", { path });

export const cartridgeInstall = (
  path: string,
  settings: Settings | null,
  approval: Approval,
) => invoke<Installed>("cartridge_install", { path, settings, approval });

export const cartridgeSetSettings = (
  publisher: string,
  id: string,
  settings: Settings,
) => invoke<void>("cartridge_set_settings", { publisher, id, settings });

export const cartridgeUninstall = (publisher: string, id: string) =>
  invoke<string[]>("cartridge_uninstall", { publisher, id });

export const cartridgeSetPrivate = (
  publisher: string,
  id: string,
  isPrivate: boolean,
) =>
  invoke<void>("cartridge_set_private", {
    publisher,
    id,
    private: isPrivate,
  });

export const cartridgePin = (
  publisher: string,
  id: string,
  digest: string | null,
) => invoke<void>("cartridge_pin", { publisher, id, digest });

export const cartridgePublishers = () =>
  invoke<TrustedPublisher[]>("cartridge_publishers");

export const cartridgeTrustPublisher = (publisher: string, name: string) =>
  invoke<void>("cartridge_trust_publisher", { publisher, name });

export const cartridgeForgetPublisher = (publisher: string) =>
  invoke<void>("cartridge_forget_publisher", { publisher });

export const cartridgeApproveCapabilities = (publisher: string, id: string) =>
  invoke<void>("cartridge_approve_capabilities", { publisher, id });

export const shelfBrowse = () => invoke<ShelfView>("shelf_browse");

export const shelfFetch = (publisher: string, id: string, digest: string) =>
  invoke<Installed>("shelf_fetch", { publisher, id, digest });

export const shelfStage = (publisher: string, id: string, digest: string) =>
  invoke<Staged>("shelf_stage", { publisher, id, digest });

export const shelfAcceptUpdate = (publisher: string, id: string) =>
  invoke<Installed>("shelf_accept_update", { publisher, id });

export const shortcutTake = () => invoke<CartridgeRef | null>("shortcut_take");

export const cartridgeHost = (publisher: string, id: string, loopback = false) =>
  invoke<SessionView>("cartridge_host", { publisher, id, loopback });

export const cartridgeJoin = (host: string, port: number, loopback = false) =>
  invoke<SessionView>("cartridge_join", { host, port, loopback });

export const roomReview = (host: string, port: number, loopback = false) =>
  invoke<Staged | null>("room_review", { host, port, loopback });

export const cartridgeStart = () => invoke<void>("cartridge_start");

export const cartridgeAction = (id: string) =>
  invoke<void>("cartridge_action", { id });

export const cartridgeStop = () =>
  invoke<SessionView | null>("cartridge_stop");

export const cartridgeSession = () =>
  invoke<SessionView | null>("cartridge_session");

export const helperStatus = () => invoke<HelperStatus>("helper_status");

export const helperInstall = () => invoke<HelperStatus>("helper_install");

export const helperUninstall = () => invoke<HelperStatus>("helper_uninstall");

export const addonList = () => invoke<AddonListed[]>("addon_list");

export const addonInspect = (path: string) =>
  invoke<AddonInspection>("addon_inspect", { path });

export const addonInstall = (path: string) =>
  invoke<AddonEntry>("addon_install", { path });

export const addonFind = (publisher: string, id: string) =>
  invoke<FoundFolder[]>("addon_find", { publisher, id });

export const addonImport = (
  publisher: string,
  id: string,
  slot: string,
  name: string,
) => invoke<AddonEntry>("addon_import", { publisher, id, slot, name });

export const addonSetEnabled = (
  publisher: string,
  id: string,
  enabled: boolean,
) => invoke<void>("addon_set_enabled", { publisher, id, enabled });

export const addonSetKept = (publisher: string, id: string, keep: boolean) =>
  invoke<string[]>("addon_set_kept", { publisher, id, keep });

export const addonSetPrivate = (
  publisher: string,
  id: string,
  isPrivate: boolean,
) =>
  invoke<void>("addon_set_private", { publisher, id, private: isPrivate });

export const addonRemove = (publisher: string, id: string) =>
  invoke<void>("addon_remove", { publisher, id });

export const roomCancelAddon = (digest: string) =>
  invoke<void>("room_cancel_addon", { digest });

export const addonParts = () => invoke<AddonPart[]>("addon_parts");

export const roomMoveAddon = (digest: string, up: boolean) =>
  invoke<SessionView>("room_move_addon", { digest, up });

export const roomRequireAddon = (digest: string, needed: boolean) =>
  invoke<void>("room_require_addon", { digest, needed });

export const roomAddonConflicts = () =>
  invoke<Conflict[]>("room_addon_conflicts");

export const addonConflicts = (publisher: string, id: string) =>
  invoke<Conflict[]>("addon_conflicts", { publisher, id });

export const addonMove = (publisher: string, id: string, up: boolean) =>
  invoke<void>("addon_move", { publisher, id, up });

export const addonDropPart = (digest: string) =>
  invoke<void>("addon_drop_part", { digest });

export const addonClean = (days: number) => invoke<Cleaned>("addon_clean", { days });

export const roomUseAddon = (digest: string) =>
  invoke<SessionView>("room_use_addon", { digest });

export const roomDropAddon = (digest: string) =>
  invoke<SessionView>("room_drop_addon", { digest });
