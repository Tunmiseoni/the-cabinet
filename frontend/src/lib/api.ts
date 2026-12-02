import { invoke } from "@tauri-apps/api/core";
import type {
  CabinetMode,
  CabinetRect,
  CabinetStatus,
  Config,
  DiagnosticsResult,
  PeerHealth,
} from "./types";

export const getConfig = () => invoke<Config>("get_config");

export const setConfig = (config: Config) =>
  invoke<Config>("set_config", { config });

export const peersHealth = (ips: string[]) =>
  invoke<PeerHealth[]>("peers_health", { ips });

export const cabinetStatus = () => invoke<CabinetStatus>("cabinet_status");

export const cabinetPlace = (windowId: number, rect: CabinetRect) =>
  invoke<CabinetMode>("cabinet_place", { windowId, rect });

export const cabinetRelease = (windowId: number) =>
  invoke<void>("cabinet_release", { windowId });

export const cabinetRequestPermission = () =>
  invoke<boolean>("cabinet_request_permission");

export const openLogsDir = () => invoke<string>("open_logs_dir");

export const collectDiagnostics = () =>
  invoke<DiagnosticsResult>("collect_diagnostics");

export const logFrontend = (
  level: "error" | "warn" | "info" | "debug",
  message: string,
  context?: string,
) => invoke<void>("log_frontend", { level, message, context });
