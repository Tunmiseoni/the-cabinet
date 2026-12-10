import { useMemo } from "react";
import { getConfig, peersHealth } from "@/lib/api";
import { useTauriEvent } from "@/lib/hooks";
import { useInvoke } from "@/lib/query";
import {
  addonList,
  cartridgeList,
  cartridgeSession,
  helperStatus,
  shelfBrowse,
} from "./api";
import { fromListed, type Card } from "./model";
import { SESSION_EVENT, type SessionView } from "./types";

const LIST_POLL_MS = 10_000;
const SHELF_POLL_MS = 20_000;
const HEALTH_POLL_MS = 15_000;
const HELPER_POLL_MS = 30_000;

export function useCabinetData() {
  const config = useInvoke("config", getConfig);
  const list = useInvoke("cartridges", cartridgeList, {
    pollMs: LIST_POLL_MS,
  });
  const shelf = useInvoke("shelf", shelfBrowse, { pollMs: SHELF_POLL_MS });
  const addons = useInvoke("addons", addonList, { pollMs: LIST_POLL_MS });
  const session = useInvoke("session", cartridgeSession);
  const helper = useInvoke("helper", helperStatus, { pollMs: HELPER_POLL_MS });
  useTauriEvent<SessionView>(SESSION_EVENT, (next) => session.mutate(next));

  const hosts = useMemo(
    () => (shelf.data?.peers ?? []).map((looked) => looked.peer.host).sort(),
    [shelf.data],
  );
  const health = useInvoke(
    `health:${hosts.join(",")}`,
    () => peersHealth(hosts),
    { enabled: hosts.length > 0, pollMs: HEALTH_POLL_MS },
  );

  const cards = useMemo<Card[]>(
    () =>
      (list.data ?? [])
        .filter((listed) => listed.entry.active)
        .map(fromListed)
        .sort((a, b) => a.title.localeCompare(b.title)),
    [list.data],
  );

  const ping = useMemo(() => {
    const byHost = new Map<string, number | null>();
    for (const result of health.data ?? []) {
      byHost.set(result.ip, result.ok ? result.rttMs : null);
    }
    return (host: string) => byHost.get(host) ?? null;
  }, [health.data]);

  const live =
    session.data && !session.data.ended ? session.data : null;

  return { config, list, shelf, addons, session, helper, live, cards, ping };
}

export type CabinetData = ReturnType<typeof useCabinetData>;
