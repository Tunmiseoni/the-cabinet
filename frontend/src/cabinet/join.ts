import { cartridgeJoin, helperInstall, roomReview } from "./api";
import type { Control } from "./controls";
import type { Kit } from "./kit";
import { sfx } from "./sound";

/**
 * Joins a friend's room. A build from a publisher you don't trust (or an unsigned one) opens the
 * add screen first, so its code never runs before you have seen who made it.
 */
export async function joinRoom(
  kit: Kit,
  host: string,
  port: number,
  name: string,
  loopback = false,
): Promise<void> {
  const staged = await roomReview(host, port, loopback);
  if (staged) {
    kit.setAdding({ ...staged, from: name });
    sfx.select();
    kit.go("add");
    kit.toast(
      `Look at ${staged.inspection.title} before you join. Add it, then join the room again.`,
    );
    return;
  }
  kit.data.session.mutate(await cartridgeJoin(host, port, loopback));
  sfx.coin();
  kit.go("room");
  kit.toast(`Joined the room on ${name}.`);
}

/**
 * The button to show instead of hosting or joining while the helper would block this cartridge
 * (`publisher/id`): it is missing, out of date, or lacks an approval the cartridge needs.
 */
export function helperFirst(kit: Kit, key: string): Control | null {
  const helper = kit.data.helper.data;
  if (!helper?.blocked.includes(key)) return null;
  return {
    label: helper.installed ? "Reinstall helper" : "Install helper",
    run: () =>
      void kit.run(async () => {
        await helperInstall();
        await kit.data.helper.refresh();
        sfx.coin();
        kit.toast("Helper installed. You can play now.");
      }),
  };
}
