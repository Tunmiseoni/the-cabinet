export interface LegacyHint {
  romDir: string | null;
  retroarchPath: string | null;
}

export interface Config {
  handle: string | null;
  tailscalePath: string | null;
  rttWarnMs: number;
  pollIntervalSecs: number;
  cabinetMode: boolean;
  minimiseWhilePlaying: boolean;
  beaconPort: number;
  verboseLogging: boolean;
  developerMode: boolean;
  desktopShortcuts: boolean;
  legacyHint: LegacyHint | null;
}

export type PathKind = "direct" | "relay" | "local" | "unknown";

export interface PeerHealth {
  ip: string;
  ok: boolean;
  path: PathKind;
  rttMs: number | null;
  relayCode: string | null;
  raw: string;
}

export interface DiagnosticsResult {
  path: string;
  logDir: string;
}

export type CabinetPermission = "granted" | "denied" | "notRequired";

export type CabinetMode = "placement" | "frameFollow" | "unsupported";

export interface CabinetRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface CabinetWindow {
  id: number;
  ownerPid: number;
  ownerName: string;
  title: string;
  bounds: CabinetRect;
}

export interface CabinetStatus {
  platform: string;
  supported: boolean;
  permission: CabinetPermission;
  mode: CabinetMode;
  detail: string;
  ownerPids: number[];
  windows: CabinetWindow[];
}
