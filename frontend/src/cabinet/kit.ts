import { useEffect } from "react";
import type { CabinetData } from "./data";
import type { Card } from "./model";
import type { Inspection } from "./types";

export type View = "shelf" | "friends" | "room" | "add" | "settings";
export const VIEWS: View[] = ["shelf", "friends", "room", "add"];

export interface Scene {
  marquee: string;
  colours: [string, string];
  ghost: Pick<
    Card,
    "title" | "standing" | "publisherName" | "fingerprint" | "colours"
  > | null;
  dir: number;
  fight?: boolean;
  board?: Board | null;
  ticker?: Ticker | null;
}

export interface Board {
  left: { name: string; label: string };
  right: { name: string; label: string };
  score: [number, number] | null;
}

export interface Ticker {
  queue: string[];
  prompt: string | null;
}

export interface Adding {
  path: string;
  inspection: Inspection;
  from: string | null;
}

export interface Kit {
  data: CabinetData;
  busy: boolean;
  go: (view: View) => void;
  back: View;
  toast: (text: string, error?: boolean) => void;
  run: (task: () => Promise<void>) => Promise<void>;
  setScene: (scene: Scene) => void;
  shelfIndex: number;
  setShelfIndex: (index: number) => void;
  showOnShelf: (key: string) => void;
  friendIndex: number;
  setFriendIndex: (index: number) => void;
  adding: Adding | null;
  setAdding: (adding: Adding | null) => void;
  pickFile: () => void;
  developer: boolean;
}

export function useScene(kit: Kit, scene: Scene): void {
  const identity = JSON.stringify([
    scene.marquee,
    scene.colours,
    scene.ghost?.title,
    scene.ghost?.colours,
    scene.dir,
    scene.fight,
    scene.board,
    scene.ticker,
  ]);
  useEffect(() => {
    kit.setScene(scene);
  }, [identity]);
}
