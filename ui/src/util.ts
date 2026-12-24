import type { Combo } from "./types";
export const clock = (s: number) => { s = Math.max(0, Math.floor(s)); const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60; return (h ? `${h}:${String(m).padStart(2, "0")}` : m) + ":" + String(s % 60).padStart(2, "0"); };
/** "30 seconds", "2 minutes", for sentences */
export const words = (s: number) => (s < 60 ? `${s} seconds` : s === 60 ? "minute" : `${s / 60} minutes`);
/** 0:03.2 for places where a tenth matters */
export const tenths = (s: number) => { const t = Math.round(Math.max(0, s) * 10); return `${clock(Math.floor(t / 10))}.${t % 10}`; };
export const short = (s: number) => (s < 10 ? `${s.toFixed(1)} s` : s < 60 ? `${Math.round(s)} s` : clock(s));
export const size = (b: number) => (b < 1e6 ? `${Math.max(1, Math.round(b / 1e3))} KB` : `${(b / 1e6).toFixed(1)} MB`);
/** Meter position 0..1 on a scale of 54 dB */
export const level = (v: number) => (v <= 0.002 ? 0 : Math.max(0, Math.min(1, 1 + (20 * Math.log10(v)) / 54)));
/** Windows adds the driver name in brackets; the first part is what people know. */
export const device = (n: string) => n.replace(/\s*\((?:\d+- ?)?[^()]*\)$/, "") || n;
export const when = (t: number) => { const d = new Date(t * 1000), n = new Date(), day = (x: Date) => new Date(x).setHours(0, 0, 0, 0), k = Math.round((day(n) - day(d)) / 864e5), time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }); return k === 0 ? `Today ${time}` : k === 1 ? `Yesterday ${time}` : d.toLocaleDateString([], { day: "numeric", month: "short", year: d.getFullYear() === n.getFullYear() ? undefined : "numeric" }) + ` ${time}`; };

const NAMES: Record<number, string> = {
  4: "Middle mouse", 5: "Mouse 4", 6: "Mouse 5", 8: "Backspace", 9: "Tab", 13: "Enter", 16: "Shift", 17: "Ctrl", 18: "Alt", 19: "Pause", 20: "Caps Lock", 27: "Esc", 32: "Space", 33: "Page Up", 34: "Page Down", 35: "End", 36: "Home",
  37: "Left", 38: "Up", 39: "Right", 40: "Down", 44: "Print Screen", 45: "Insert", 46: "Delete", 91: "Win", 93: "Menu", 106: "Num *", 107: "Num +", 109: "Num -", 110: "Num .", 111: "Num /", 144: "Num Lock", 145: "Scroll Lock",
  173: "Volume mute", 174: "Volume down", 175: "Volume up", 176: "Next track", 177: "Previous track", 178: "Stop media", 179: "Play/pause", 186: ";", 187: "=", 188: ",", 189: "-", 190: ".", 191: "/", 192: "'", 219: "[", 220: "\\", 221: "]", 222: "#", 223: "`", 226: "\\",
};
export const key = (c?: Combo) => {
  if (!c) return "";
  const k = c.vk, n = NAMES[k] ?? (k >= 96 && k <= 105 ? `Num ${k - 96}` : k >= 112 && k <= 135 ? `F${k - 111}` : k >= 48 && k <= 90 ? String.fromCharCode(k) : `Key ${k}`);
  return [c.mods & 1 && "Ctrl", c.mods & 2 && "Shift", c.mods & 4 && "Alt", c.mods & 8 && "Win", n].filter(Boolean).join(" + ");
};
