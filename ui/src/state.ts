import { signal, computed, effect, batch } from "@preact/signals";
import { ask, on } from "./api";
import { apply } from "./theme";
import type * as T from "./types";

export type Page = "sounds" | "voice" | "replay" | "recordings" | "settings";
export type Tab = "audio" | "shortcuts" | "gaming" | "look" | "app";
export const page = signal<Page>("sounds");
export const tab = signal<Tab>("audio");
export const open = (p: Page, t?: Tab) => batch(() => { page.value = p; if (t) tab.value = t; });
export const ready = signal(false);
export const status = signal<T.Status>(null as any);
export const audio = signal<T.Audio>(null as any);
export const saved = signal<T.Saved[]>([]);
/** The natural voice: every setting at its start */
export const PLAIN: T.Params = {
  kid: 0, kidHz: 265, kidSize: 0.5, kidLively: 0.5, kidBoyish: 0.5,
  feminine: 0, feminineHz: 205, feminineSize: 0.5, feminineMelody: 0.5, feminineSoft: 0.5, feminineChest: 0.5,
  whisper: 0, tremorHz: 5.2, nasal: 0, crush: 0, crushRate: 0, wobble: 0, wobbleHz: 5, wah: 0, wahHz: 1.5, flanger: 0, underwater: 0, dropout: 0, stutter: 0, stutterMs: 110, echoRepeats: 0.5,
  pitch: 0, formant: 0, targetHz: 0, intonation: 1, pitchSnap: 0, breath: 0, roughness: 0, tremor: 0, layer1: 0, layer1Pitch: -12, layer1Formant: -3, layer2: 0, layer2Pitch: -5, layer2Formant: -2,
  robot: 0, robotHz: 0, ring: 0, ringHz: 60, bass: 0, warmth: 0, tone: 0, brightness: 0, treble: 0, resonance: 0, resonanceHz: 900, eq: [0, 0, 0, 0, 0, 0, 0, 0],
  compression: 0, deEss: 0, distortion: 0, radio: 0, radioNoise: 0, squelch: false, chorus: 0, echo: 0, echoMs: 180, reverb: 0, reverbSize: 0.5, intensity: 1, output: 0,
};
/** Values come back from the engine slightly rounded. */
export const same = (a: T.Params, b: T.Params) => (Object.keys(PLAIN) as (keyof T.Params)[]).every((k) => { const x = a[k], y = b[k]; return Array.isArray(x) ? x.every((v, i) => Math.abs(v - (y as number[])[i]) < 1e-3) : typeof x === "number" ? Math.abs(x - (y as number)) < 1e-3 : x === y; });
export const boards = signal<T.Boards>({ active: 1, boards: [] });
export const takes = signal<T.Take[]>([]);
export const hotkeys = signal<Record<string, T.Combo>>({});
/** Actions whose keys another program reacts to as well */
export const clash = signal<string[]>([]);
export const checkKeys = () => ask<string[]>("hotkey.taken").then((l) => (clash.value = l), () => {});
export const replay = signal<T.Replay>(null as any);
export const record = signal<T.RecordCfg>(null as any);
export const prefs = signal<T.AppPrefs>(null as any);
export const ui = signal<T.UiPrefs>({ theme: "vanta", mode: "dark", accent: "", custom: [], motion: "full", sidebar: "full", pads: "large", soundMode: "restart" });
export const info = signal({ version: "", autostart: false, folder: "", updates: false, driverPage: "" });
export const dragging = signal(false);
export const adding = signal(0);
export const setup = signal(false);
export const toasts = signal<{ id: number; kind: string; text: string; detail?: string }[]>([]);
/** Slow-changing parts of the meters, so pages do not redraw 30 times a second. */
export const live = signal({ recording: false, clip: false, paused: false, held: false, playing: [] as number[], gate: true, talking: true });

export const changed = computed(() => !same(audio.value.voice, PLAIN));
/** The saved voice that is loaded, if nothing was changed since */
export const loaded = computed(() => saved.value.find((v) => same(v.params, audio.value.voice)));
export const board = computed(() => boards.value.boards.find((b) => b.id === boards.value.active) ?? boards.value.boards[0]);

let toastId = 0;
export function toast(text: string, kind = "ok", detail = "") {
  if (!text) return;
  const id = ++toastId;
  toasts.value = [...toasts.value.filter((t) => t.text !== text).slice(-1), { id, kind, text, detail }];
  setTimeout(() => (toasts.value = toasts.value.filter((t) => t.id !== id)), kind === "error" ? 7000 : 3200);
}
/** Send a command; problems show up as a message. */
export const run = <R = any>(cmd: string, args: object = {}): Promise<R | undefined> => ask<R>(cmd, args).catch((e) => void toast(e.message, "error"));

const pending = new Map<string, { t: number; args: any }>();
/** For sliders: the newest value wins, at most 30 times a second. */
function soon(cmd: string, args: any, merge: boolean) {
  const p = pending.get(cmd);
  if (p) { p.args = merge ? { ...p.args, ...args } : args; return; }
  const e = { args, t: window.setTimeout(() => { pending.delete(cmd); run(cmd, e.args); }, 33) };
  pending.set(cmd, e);
}
export function setAudio(p: Partial<T.Audio>) { audio.value = { ...audio.value, ...p }; soon("audio.set", p, true); }
/** Moving a control means it should be heard. */
export const tweak = (p: Partial<T.Params>) => setAudio({ voice: { ...audio.value.voice, ...p }, ...(audio.value.voiceOn ? {} : { voiceOn: true }) });
export function setReplay(p: Partial<T.Replay>) { replay.value = { ...replay.value, ...p }; run("replay.set", p); }
export function setRecord(p: Partial<T.RecordCfg>) { record.value = { ...record.value, ...p }; run("record.set", p).then((f) => f && (info.value = { ...info.value, folder: f })); }
export function setPrefs(p: Partial<T.AppPrefs>) { prefs.value = { ...prefs.value, ...p }; soon("app.set", p, true); }
export function setUi(p: Partial<T.UiPrefs>) { ui.value = { ...ui.value, ...p }; soon("ui.set", ui.value, false); }
type Tap = (m: T.Meters) => void;
const taps = new Set<Tap>();
/** Live values go straight to the element that shows them. */
export function tap(f: Tap) { taps.add(f); return () => void taps.delete(f); }
export let last: T.Meters | null = null;

function pump() {
  const same = (a: number[], b: number[]) => a.length === b.length && a.every((v, i) => v === b[i]);
  // Behind a game five times a second is plenty. Waiting first and then asking for
  // one frame matters: asking for every frame woke the window up to 240 times a
  // second. A frame never comes while the window is minimised or covered.
  const again = () => {
    const away = !document.hasFocus();
    document.documentElement.classList.toggle("away", away);
    setTimeout(() => requestAnimationFrame(frame), away ? 200 : prefs.value.lowPower ? 120 : 30);
  };
  const frame = async () => {
    try {
      const m = await ask<T.Meters>("meters");
      last = m;
      const p = m.playing.map((x) => x[0]), l = live.value, held = m.playing.some((x) => x[0] === 3 && x[2]);
      if (l.recording !== m.recording || l.clip !== m.clip || l.paused !== m.paused || l.held !== held || l.gate !== m.gate || l.talking !== m.talking || !same(l.playing, p))
        live.value = { recording: m.recording, clip: m.clip, paused: m.paused, held, playing: p, gate: m.gate, talking: m.talking };
      taps.forEach((f) => f(m));
    } catch { /* the next frame asks again */ }
    again();
  };
  window.addEventListener("focus", () => document.documentElement.classList.remove("away"));
  again();
}

export async function start() {
  const d = await ask("init");
  const s = d.settings;
  batch(() => {
    status.value = d.status; audio.value = s.audio; saved.value = s.saved; boards.value = d.boards; takes.value = d.takes; hotkeys.value = s.hotkeys; checkKeys();
    replay.value = s.replay; record.value = s.recording; prefs.value = s.app; setup.value = !s.app.setupDone;
    if (s.ui) ui.value = { ...ui.value, ...s.ui };
    info.value = { version: d.version, autostart: d.autostart, folder: d.folder, updates: d.updates, driverPage: d.driverPage };
  });
  on("status", (v) => (status.value = v));
  on("audio", (v) => (audio.value = v));
  on("saved.voices", (v) => (saved.value = v));
  on("boards", (v) => (boards.value = v));
  on("takes", (v) => (takes.value = v));
  on("hotkeys", (v) => { hotkeys.value = v; checkKeys(); });
  on("replay", (v) => (replay.value = v));
  on("drag", (v) => (dragging.value = v));
  on("adding", (v) => (adding.value = v));
  on("toast", (v) => toast(v.text, v.kind, v.detail));
  (d.notes as string[]).forEach((n) => toast(n, "error"));
  let shown = "";
  effect(() => {
    const c = apply(ui.value, prefs.value.lowPower), k = c.background + c.text + c.accent;
    if (k !== shown) { shown = k; setPrefs(c); }
  });
  ready.value = true;
  pump();
}
