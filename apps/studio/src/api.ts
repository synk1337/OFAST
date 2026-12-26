// The Studio's commands (apps/studio/src-tauri/src/commands.rs), typed for the UI.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** What the Studio needs on this computer, each null when not found. */
export interface Environment {
  cs2: string | null;
  /** Null without a CS2 install. */
  cs2_version: VersionCheck | null;
  replays: string | null;
  unreal: string | null;
  project: string | null;
}

/** The CS2 install's version against those OFAST was checked on. */
export interface VersionCheck {
  /** Null when CS2's steam.inf could not be read. */
  installed: string | null;
  synced: boolean;
  /** The newest version OFAST was checked on. */
  checked: string;
}

/** One demo file, from its header. */
export interface DemoEntry {
  path: string;
  name: string;
  size: number;
  /** Seconds since 1970. */
  modified: number;
  map: string;
  server: string;
}

// A demo's summary (`ofast_core::demo::summary`, field for field). Player fields are indices into `players`.

export type Side = "t" | "ct";
export type RoundEnd = "bomb_exploded" | "bomb_defused" | "eliminated" | "time_ran_out" | "surrender" | "draw" | "other";
export type WeaponClass = "sniper" | "rifle" | "smg" | "heavy" | "pistol" | "knife" | "grenade" | "taser" | "other";
export type HighlightKind = "multi_kill" | "clutch" | "collateral" | "special_kill";
export type KillTag = "noscope" | "wallbang" | "through_smoke" | "airborne" | "blind" | "knife";

export interface Player {
  name: string;
  /** Text: a JavaScript number cannot hold a 64-bit Steam id. "0" for a bot. */
  steam_id: string;
}

export interface Team {
  /** The clan's name, empty in matchmaking. */
  name: string;
  /** The score once the round was over. */
  score: number;
}

export interface Kill {
  tick: number;
  victim: number | null;
  /** null: the world (a fall, the bomb). */
  attacker: number | null;
  assister: number | null;
  /** The kill feed's name: "ak47", "awp", "knife_karambit", "inferno"… */
  weapon: string;
  weapon_class: WeaponClass;
  headshot: boolean;
  wallbang: boolean;
  noscope: boolean;
  through_smoke: boolean;
  blind: boolean;
  airborne: boolean;
  flash_assist: boolean;
  team_kill: boolean;
}

export interface RoundSummary {
  round: number;
  start_tick: number;
  freeze_end_tick: number | null;
  /** The round's first tick once in Unreal: a few seconds before its freeze time ends. */
  clip_start_tick: number;
  /** When the winner was known; later kills are the seconds before the next round. */
  decided_tick: number | null;
  end_tick: number;
  /** null: the demo stops before the round is decided. */
  winner: Side | null;
  reason: RoundEnd | null;
  /** Played again (a restart, a backup restored): its result did not count. */
  restarted: boolean;
  t: Team;
  ct: Team;
  players: { player: number; side: Side }[];
  kills: Kill[];
}

export interface Highlight {
  kind: HighlightKind;
  /** Index into the summary's rounds (a restarted round's number comes again). */
  round_index: number;
  player: number;
  /** Kills (multi-kill, collateral), opponents (clutch: the X of 1vX), 1 (special kill). */
  count: number;
  tags: KillTag[];
  start_tick: number;
  end_tick: number;
  /** Indices into the round's kills. */
  kills: number[];
}

export interface DemoSummary {
  map: string;
  server: string;
  /** Seconds per tick. */
  tick_interval: number;
  players: Player[];
  rounds: RoundSummary[];
  highlights: Highlight[];
}

export const environment = () => invoke<Environment>("environment");
export const listDemos = (folder: string) => invoke<DemoEntry[]>("list_demos", { folder });
/** A fingerprint of the folder's demos (names, sizes, times): it changes when a demo is added, removed or written. */
export const demosStamp = (folder: string) => invoke<string>("demos_stamp", { folder });
export const summarizeDemo = (path: string) => invoke<DemoSummary>("summarize_demo", { path });

// A round for the 2D replay (`radar_round` in commands.rs).

export interface Overview {
  /** The world x of the radar image's left edge. */
  pos_x: number;
  /** The world y of its top edge. */
  pos_y: number;
  /** World units per image pixel (the image is 1024 pixels wide). */
  scale: number;
  /** The levels of a map on two floors ("default", "lower"), each with its own image. */
  sections: { name: string; altitude_min: number; altitude_max: number }[];
}

export interface RadarPlayer {
  /** Index into the round's players. */
  slot: number;
  /** 2 = T, 3 = CT. */
  team: number;
  x: number;
  y: number;
  z: number;
  /** Degrees, 0 = +x, counter-clockwise. */
  yaw: number;
  alive: boolean;
}

export interface RadarFrame {
  tick: number;
  players: RadarPlayer[];
  grenades: [number, number, number][];
  smokes: [number, number][];
  fires: [number, number][];
}

export interface RadarRound {
  map: string;
  overview: Overview | null;
  players: { name: string; steam_id: string }[];
  frames: RadarFrame[];
}

export const radarRound = (path: string, startTick: number) =>
  invoke<RadarRound>("radar_round", { path, startTick });
/** A radar image's PNG bytes. */
export const radarImage = (map: string, section: string) => invoke<ArrayBuffer>("radar_image", { map, section });

// "Send to Unreal" (`unreal.rs`).

export type SendStep = "round" | "map_export" | "map_import" | "round_import" | "cameras" | "render";

/** Which camera a kill is shown through (`camera::shots::ShotKind`). */
export type ShotKind = "pov" | "victim" | "behind" | "orbit" | "tripod" | "above";

/** A round's cameras as the user picked them (`export::cameras::CameraPlan`). */
export interface CameraPlan {
  /** By kill tick: the kills not shown through the killer's eyes. */
  shots: Record<number, ShotKind>;
  /** First-person smoothing, 0 (none) to 1 (strong). */
  smoothing: number;
  /** HLAE camera files (`mirv_campath` .xml, `mirv_camio` .cam). */
  hlae: string[];
  /** The player the round is about (their Steam id; a bot: their name), seen through their eyes from the round's
   * start to 2 s after their death; `null`: each kill through its killer's eyes; `undefined`: not picked yet (the
   * page picks one, `povOf`). */
  player?: string | null;
}

export const NO_PLAN: CameraPlan = { shots: {}, smoothing: 0, hlae: [] };

/** How the plan names a summary player (`CameraPlan.player`): their Steam id, or a bot's name. */
export const playerKey = (player: { name: string; steam_id: string }) =>
  player.steam_id && player.steam_id !== "0" ? player.steam_id : player.name;

/** One line of a sending's progress. */
export interface SendProgress {
  step: SendStep;
  message: string;
  /** A warning the bar keeps showing (later lines replace the others). */
  warning: boolean;
  /** How much of the job is done, 0 to 1 (each step takes a share as long as it usually takes). */
  done: number;
  /** Where the progress bar will be once what runs now is done: it creeps towards it meanwhile… */
  next: number;
  /** …over about this many seconds (as long as the steps usually take). */
  wait_s: number;
}

/** Where to look in Unreal once a round is sent. */
export interface Sent {
  /** /Game/OFAST/Maps/<map>, or <map>_realistic */
  level: string;
  /** /Game/OFAST/Replays/<demo>_r<round> */
  sequence: string;
}

/** The map's look a round is built in: CS2's own, or lit physically with an ambiance (haze, light shafts, depth of
 * field). */
export type Look = "standard" | "realistic";

export const sendToUnreal = (path: string, startTick: number, plan: CameraPlan, look: Look) =>
  invoke<Sent>("send_to_unreal", { path, startTick, plan, look });
export const updateCameras = (path: string, startTick: number, plan: CameraPlan) =>
  invoke<Sent>("update_cameras", { path, startTick, plan });
/** The round numbers of a demo already in OFAST's Unreal project. */
export const sentRounds = (path: string) => invoke<number[]>("sent_rounds", { path });
export const openInUnreal = (sent: Sent) => invoke<void>("open_in_unreal", { ...sent });

/** Movie Render Queue presets, the picture's size (`tools/unreal/render_round.py`). */
export type RenderPreset = "720p" | "1080p" | "2k" | "4k";
/** How much of the PC a render may take (`src-tauri/src/unreal.rs`, Power; `tools/unreal/render_round.py`, POWER):
 * all of it, or the graphics card three quarters or half of the time with Unreal below the user's other programs. */
export type RenderPower = "full" | "balanced" | "low";
/** What a render writes (`tools/unreal/render_round.py`, OUTPUTS): image sequences (PNG and EXR),
 * or one Apple ProRes 4444 video a pass. */
export type RenderOutput = "images" | "prores";
/** What a render makes, and how. */
export interface RenderOptions {
  preset: RenderPreset;
  /** Demo ticks, the end left out; null for the whole round. */
  ticks: [number, number] | null;
  /** Frames a second. */
  fps: number;
  /** Motion blur, or sharp frames (false, for velocity edits). */
  motionBlur: boolean;
  /** The players layer (final and 4K): the players alone and the world without them, each one more render a frame. */
  playersLayer: boolean;
  power: RenderPower;
  output: RenderOutput;
  /** How many frames that makes (the Studio checks the disk has room for them). */
  frames: number;
}
/** Renders a round already in Unreal as `options` say; gives the frames' folder. */
export const renderRound = (path: string, round: number, options: RenderOptions) =>
  invoke<string>("render_round", {
    path,
    round,
    preset: options.preset,
    ticks: options.ticks,
    fps: options.fps,
    motionBlur: options.motionBlur,
    playersLayer: options.playersLayer,
    power: options.power,
    output: options.output,
    frames: options.frames,
  });
/** The frame rates a render may ask for (`src-tauri/src/unreal.rs`, FPS_RANGE). */
export const FPS_RANGE: [number, number] = [10, 1000];
export const openRenderFolder = (folder: string) => invoke<void>("open_render_folder", { folder });

// The Storage page (`storage.rs`): what OFAST takes on the disk, and deleting it.

export type StorageKind = "map" | "round" | "render" | "demo" | "temporary" | "kept" | "elsewhere";

/** One thing that takes space. */
export interface StorageItem {
  id: string;
  kind: StorageKind;
  name: string;
  /** What it is for, when its name does not say. */
  note: string;
  path: string;
  /** What deleting it frees. */
  bytes: number;
  /** Seconds since 1970 (0: unknown). */
  modified: number;
  /** A round's map: deleting the map deletes its rounds. */
  parent: string | null;
  /** A round that no longer plays: another one took its place on the map. */
  replaced: boolean;
  /** Nothing is lost by deleting it. */
  unused: boolean;
  /** The user's own Unreal assets that use it. */
  used_by: string[];
}

export interface StorageReport {
  items: StorageItem[];
  /** The disks it is on: "C:", bytes. */
  disks: { name: string; free: number; total: number }[];
}

/** Everything that takes space, `demos` being the folder of the demo list. Takes a few seconds. */
export const storageReport = (demos: string | null) => invoke<StorageReport>("storage_report", { demos });
/** Unreal's own caches, for all of the user's projects (kind "elsewhere"); slower than the report. */
export const unrealCaches = () => invoke<StorageItem | null>("unreal_caches");
/** Deletes items for good, a map's rounds with it. */
export const deleteStorage = (ids: string[], demos: string | null) =>
  invoke<{ freed: number; errors: string[] }>("delete_storage", { ids, demos });
/** Shows an item of the last report in Windows' Explorer. */
export const openStorageItem = (id: string) => invoke<void>("open_storage_item", { id });

export const onSendProgress = (handler: (progress: SendProgress) => void) =>
  listen<SendProgress>("unreal-progress", (event) => handler(event.payload));
