import type { Theme, UiPrefs } from "./types";

export const THEMES: Theme[] = [
  { id: "vanta", name: "Vanta", bg: "#0a0a0c", surface: "#101014", text: "#ececf1", accent: "#7c8cff", button: "#24242c" },
  { id: "midnight", name: "Midnight", bg: "#0d0f16", surface: "#161923", text: "#e8eaf3", accent: "#93a5ff", button: "#252a3a" },
  { id: "cyberpunk", name: "Cyberpunk", bg: "#100b18", surface: "#1b1328", text: "#f5ecff", accent: "#f7e14b", button: "#33204a" },
  { id: "ocean", name: "Ocean", bg: "#07141b", surface: "#0e2029", text: "#e1f0f4", accent: "#46c8dc", button: "#17343f" },
  { id: "crimson", name: "Crimson", bg: "#140b0c", surface: "#211315", text: "#f7e9e8", accent: "#ff6b62", button: "#3a1f21" },
  { id: "haze", name: "Purple Haze", bg: "#120e1b", surface: "#1d172b", text: "#efe9fb", accent: "#c49bff", button: "#2f2545" },
  { id: "arctic", name: "Arctic", bg: "#e9eff4", surface: "#f8fbfd", text: "#13202b", accent: "#1f6fb5", button: "#d6e1ea" },
  { id: "minimal", name: "Minimal Black", bg: "#0a0a0a", surface: "#141414", text: "#ededed", accent: "#f2f2f2", button: "#242424" },
  { id: "pure", name: "Pure Dark", bg: "#000000", surface: "#0b0c0d", text: "#dfe3e2", accent: "#6fd3a5", button: "#191c1b" },
];

const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const hex = (c: number[]) => "#" + c.map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, "0")).join("");
export const mix = (a: string, b: string, t: number) => { const [x, y] = [rgb(a), rgb(b)]; return hex(x.map((v, i) => v + (y[i] - v) * t)); };
const lin = (v: number) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
export const lum = (h: string) => { const [r, g, b] = rgb(h).map(lin); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
const contrast = (a: string, b: string) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
/** Push a colour towards black or white until it can be read on the background. */
function readable(c: string, bg: string, want: number) {
  const to = lum(bg) > 0.35 ? "#000000" : "#ffffff";
  let out = c;
  for (let t = 0.08; contrast(out, bg) < want && t <= 1; t += 0.08) out = mix(c, to, t);
  return out;
}

export function resolve(ui: UiPrefs): Theme {
  let t = [...THEMES, ...ui.custom].find((x) => x.id === ui.theme) ?? THEMES[0];
  if (ui.accent) t = { ...t, accent: ui.accent };
  const light = lum(t.bg) > 0.35;
  if (ui.mode === "light" && !light) {
    const tint = mix(t.accent, "#ffffff", 0.9);
    t = { ...t, bg: mix("#eceef2", tint, 0.6), surface: "#fcfcfe", text: mix(t.bg, "#101218", 0.4), button: mix("#dcdfe6", tint, 0.3) };
  } else if (ui.mode === "dark" && light) {
    t = { ...t, bg: "#0c1218", surface: "#151e27", text: "#e6eef4", accent: mix(t.accent, "#9fd4ff", 0.6), button: "#223040" };
  }
  return t;
}

export function apply(ui: UiPrefs, still: boolean) {
  const t = resolve(ui), s = document.documentElement.style;
  const light = lum(t.bg) > 0.35;
  const accent = readable(t.accent, t.surface, 3);
  const text = readable(t.text, t.surface, 7);
  const vars: Record<string, string> = {
    bg: t.bg, surface: t.surface, text, accent, button: t.button,
    raised: light ? mix(t.surface, "#ffffff", 0.5) : mix(t.surface, t.button, 0.42),
    line: mix(t.surface, text, light ? 0.13 : 0.1),
    soft: readable(mix(t.surface, text, 0.62), t.surface, 4.6),
    track: mix(t.surface, text, light ? 0.16 : 0.15),
    "on-accent": lum(accent) > 0.4 ? "#0b0c10" : "#ffffff",
    hot: light ? "#c2410c" : "#ffb07a",
    bad: light ? "#b91c1c" : "#ff7b72",
    good: light ? "#15803d" : "#7ddba3",
  };
  for (const k in vars) s.setProperty(`--${k}`, vars[k]);
  document.documentElement.dataset.motion = still ? "none" : ui.motion;
  document.documentElement.style.colorScheme = light ? "light" : "dark";
  return { background: t.bg, text, accent };
}
