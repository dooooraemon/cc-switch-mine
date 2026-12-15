import { readFileSync } from "node:fs";
import path from "node:path";
import type {
  RemotePresetManifest,
  RemotePresetsPayload,
} from "@/lib/api/preset-sync";
import {
  BUILTIN_PRESET_MANIFEST_VERSION,
  setRemotePresetsPayload,
} from "@/lib/presetRegistry";

export const REPO_PRESET_MANIFEST = JSON.parse(
  readFileSync(path.resolve(__dirname, "../../presets/manifest.json"), "utf8"),
) as RemotePresetManifest;

function buildRepoManifestPayload(): RemotePresetsPayload {
  return {
    manifest: REPO_PRESET_MANIFEST,
    effectiveVersion: REPO_PRESET_MANIFEST.manifestVersion,
    builtinVersion: BUILTIN_PRESET_MANIFEST_VERSION,
    source: "remote",
    sourceUrl:
      "https://raw.githubusercontent.com/dooooraemon/cc-switch-mine/main/presets/manifest.json",
    fetchedAt: 1_700_000_000_000,
    lastCheckedAt: 1_700_000_000_000,
    notes: REPO_PRESET_MANIFEST.notes ?? null,
  };
}

export function installRepoPresetManifest(): void {
  setRemotePresetsPayload(buildRepoManifestPayload());
}
