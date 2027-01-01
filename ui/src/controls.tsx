import type { ComponentChildren } from "preact";
import { createPortal } from "preact/compat";
import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { TriangleAlert, X } from "lucide-preact";
import { tap, run, hotkeys, clash, prefs, toast } from "./state";
import { on } from "./api";
import { key, level } from "./util";
import type { Combo, Meters } from "./types";

export function Slider(p: { label: string; value: number; min: number; max: number; step?: number; reset?: number; from?: number; unit?: string; format?: (v: number) => string; onChange: (v: number) => void; hint?: string; disabled?: boolean; children?: ComponentChildren }) {
  const { min, max, value } = p, from = p.from ?? min, step = p.step ?? 0.01;
  const at = (v: number) => ((Math.max(min, Math.min(max, v)) - min) / (max - min)) * 100;
  const a = at(from), b = at(value);
  const show = p.format ? p.format(value) : `${step >= 1 ? Math.round(value) : value.toFixed(1)}${p.unit ? ` ${p.unit}` : ""}`;
  return (
    <label class={"slider" + (p.disabled ? " off" : "")} title={p.hint}>
      <span class="slider-top"><span>{p.label}</span><output class={Math.abs(value - (p.reset ?? from)) < 0.005 ? "" : "set"}>{show}</output></span>
      <span class="slider-rail">
        <input type="range" min={min} max={max} step={step} value={value} disabled={p.disabled} aria-label={p.label} aria-valuetext={show}
          style={{ "--a": `${Math.min(a, b)}%`, "--b": `${Math.max(a, b)}%` } as any}
          onInput={(e) => p.onChange(+e.currentTarget.value)} onDblClick={() => p.onChange(p.reset ?? from)} />
        {p.children}
      </span>
    </label>
  );
}
export const pct = (v: number) => `${Math.round(v * 100)}%`;
export const signed = (u: string, d = 1) => (v: number) => `${v > 0 ? "+" : ""}${v.toFixed(d)} ${u}`;
export const volume = (v: number) => (v <= -59.5 ? "Off" : signed("dB")(v));

export function Toggle(p: { on: boolean; onChange: (v: boolean) => void; label: string; detail?: ComponentChildren; bare?: boolean; disabled?: boolean }) {
  const sw = <button type="button" role="switch" aria-checked={p.on} aria-label={p.label} class="switch" disabled={p.disabled} onClick={() => p.onChange(!p.on)}><i /></button>;
  if (p.bare) return sw;
  return <div class="row"><div class="row-text"><b>{p.label}</b>{p.detail && <small>{p.detail}</small>}</div>{sw}</div>;
}
export const Row = (p: { label: string; detail?: ComponentChildren; children: ComponentChildren }) => (
  <div class="row"><div class="row-text"><b>{p.label}</b>{p.detail && <small>{p.detail}</small>}</div>{p.children}</div>
);

export function Select<V extends string | number>(p: { value: V; options: { value: V; label: string }[]; onChange: (v: V) => void; label: string; wide?: boolean }) {
  return (
    <span class={"select" + (p.wide ? " wide" : "")}>
      <select aria-label={p.label} value={p.value} onChange={(e) => p.onChange(p.options[e.currentTarget.selectedIndex].value)}>
        {p.options.map((o) => <option key={o.value} value={o.value} selected={o.value === p.value}>{o.label}</option>)}
      </select>
    </span>
  );
}

export function Pills<V extends string | number>(p: { value: V; options: { value: V; label: string }[]; onChange: (v: V) => void; label: string }) {
  return <div class="pills" role="radiogroup" aria-label={p.label}>{p.options.map((o) => <button type="button" key={o.value} role="radio" aria-checked={o.value === p.value} onClick={() => p.onChange(o.value)}>{o.label}</button>)}</div>;
}

/** Level meter that draws itself without re-rendering anything. */
export function Meter({ of, tone, mark }: { of: (m: Meters) => number; tone?: "accent"; mark?: number }) {
  const bar = useRef<HTMLElement>(null), pk = useRef<HTMLElement>(null);
  useEffect(() => {
    let v = 0, hold = 0, age = 0, was = "";
    return tap((m) => {
      const n = level(of(m));
      v = n > v ? n : v + (n - v) * 0.25;
      if (v >= hold) { hold = v; age = 0; } else if (++age > 25) hold = Math.max(v, hold - 0.02);
      const s = `${v.toFixed(3)}|${hold.toFixed(3)}`;
      if (s === was || !bar.current || !pk.current) return;
      was = s;
      bar.current.style.transform = `scaleX(${v.toFixed(3)})`;
      pk.current.style.transform = `translateX(${(hold * 100).toFixed(1)}%)`;
      pk.current.style.opacity = hold > 0.01 ? "1" : "0";
      bar.current.parentElement!.classList.toggle("hot", hold > 0.975);
    });
  }, []);
  return <span class={"meter " + (tone ?? "")}><i ref={bar} /><em ref={pk} />{mark !== undefined && <u style={{ left: `${mark * 100}%` }} />}</span>;
}

/** Text that follows the engine, for example a running clock. */
export function Live({ of }: { of: (m: Meters) => string }) {
  const el = useRef<HTMLSpanElement>(null), f = useRef(of);
  f.current = of;
  useEffect(() => tap((m) => { const t = f.current(m); if (el.current && el.current.textContent !== t) el.current.textContent = t; }), []);
  return <span ref={el} class="num" />;
}

/** Waveform; `id` also shows the play position of that sound. */
export function Wave({ peaks, id, seconds, onSeek }: { peaks: number[]; id?: number; seconds?: number; onSeek?: (s: number) => void }) {
  const cut = useRef<SVGRectElement>(null), clip = `w${id}-${peaks.length}`;
  const n = 80, step = peaks.length / n;
  const d = Array.from({ length: n }, (_, i) => {
    const h = Math.max(1.2, (Math.max(...peaks.slice(Math.floor(i * step), Math.floor((i + 1) * step) || 1), 0) / 255) * 26);
    return `M${i * 3 + 1.5} ${14 - h / 2}V${14 + h / 2}`;
  }).join("");
  useEffect(() => {
    if (id === undefined || !seconds) return;
    let was = -1;
    return tap((m) => {
      const p = m.playing.find((x) => x[0] === id), w = p ? Math.min(1, p[1] / seconds) * 240 : 0;
      if (Math.abs(w - was) > 0.4 && cut.current) cut.current.setAttribute("width", String((was = w)));
    });
  }, [id, seconds]);
  return (
    <svg class={"wave" + (onSeek ? " seek" : "")} viewBox="0 0 240 28" preserveAspectRatio="none" aria-hidden="true"
      onClick={onSeek && ((e) => { const r = e.currentTarget.getBoundingClientRect(); onSeek(((e.clientX - r.left) / r.width) * seconds!); })}>
      <path d={d} />
      {id !== undefined && <><clipPath id={clip}><rect ref={cut} width="0" height="28" /></clipPath><path class="done" d={d} clip-path={`url(#${clip})`} /></>}
    </svg>
  );
}

/** Ends the box that is waiting for a key, if there is one */
let waiting: (() => void) | null = null;
export function KeyButton({ action, label, small }: { action: string; label: string; small?: boolean }) {
  const [wait, setWait] = useState(false);
  useEffect(() => {
    if (!wait) return;
    let open = true;
    const stop = () => setWait(false);
    waiting?.();
    waiting = stop;
    const off = on("captured", (c: Combo) => {
      open = false;
      setWait(false);
      if (c.vk === 27) return;
      if (c.vk === 8 || c.vk === 46) return void run("hotkey.set", { action, combo: null });
      const used = Object.entries(hotkeys.value).find(([a, x]) => a !== action && x.vk === c.vk && x.mods === c.mods);
      run("hotkey.set", { action, combo: c }).then(() => used && toast(`${key(c)} was already in use and has moved here.`));
    });
    // Keys pressed while choosing must not also press things in the window.
    const eat = (e: Event) => { e.preventDefault(); e.stopPropagation(); };
    window.addEventListener("keydown", eat, true);
    window.addEventListener("keyup", eat, true);
    window.addEventListener("blur", stop);
    window.addEventListener("pointerdown", stop, true);
    run("hotkey.capture", { on: true });
    return () => { off(); window.removeEventListener("keydown", eat, true); window.removeEventListener("keyup", eat, true); window.removeEventListener("blur", stop); window.removeEventListener("pointerdown", stop, true); if (waiting === stop) { waiting = null; if (open) run("hotkey.capture", { on: false }); } };
  }, [wait]);
  const c = hotkeys.value[action], both = !!c && clash.value.includes(action);
  return (
    <span class={"keyset" + (small ? " small" : "")}>
      <button type="button" class={"key" + (wait ? " wait" : c ? "" : " none")} aria-label={`Shortcut for ${label}`} title={c ? "Click to change this key" : "Click, then press the key you want"} onClick={() => setWait(true)}>{wait ? "Press a key" : c ? key(c) : "Set key"}</button>
      {both && !wait && <span class="both" title={`Another program, for example NVIDIA Overlay, also uses ${key(c)}. It works here too, but both will react. Click the key to choose another one.`}><TriangleAlert size={14} /></span>}
      {c && !wait && <button type="button" class="icon small" aria-label={`Remove shortcut for ${label}`} onClick={() => run("hotkey.set", { action, combo: null })}><X size={13} /></button>}
    </span>
  );
}

export function Dialog(p: { title: string; onClose: () => void; children: ComponentChildren; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => { const d = ref.current!; d.showModal(); (d.querySelector<HTMLElement>('input:not([type=range]), footer .main') ?? d).focus(); }, []);
  return (
    <dialog ref={ref} class={p.wide ? "wide" : ""} onCancel={(e) => { e.preventDefault(); p.onClose(); }} onMouseDown={(e) => e.target === ref.current && p.onClose()}>
      <div class="dialog"><header><h2>{p.title}</h2><button type="button" class="icon" aria-label="Close" tabIndex={0} onClick={p.onClose}><X size={16} /></button></header>{p.children}</div>
    </dialog>
  );
}

/** One question with one text field. */
export function Ask(p: { title: string; label: string; value?: string; action: string; note?: string; onDone: (v: string) => void; onClose: () => void }) {
  const [v, set] = useState(p.value ?? "");
  return (
    <Dialog title={p.title} onClose={p.onClose}>
      <form onSubmit={(e) => { e.preventDefault(); if (v.trim()) { p.onDone(v.trim()); p.onClose(); } }}>
        <label class="field"><span>{p.label}</span><input autoFocus value={v} maxLength={300} onInput={(e) => set(e.currentTarget.value)} onFocus={(e) => e.currentTarget.select()} /></label>
        {p.note && <p class="soft">{p.note}</p>}
        <footer><button type="button" class="btn" onClick={p.onClose}>Cancel</button><button class="btn main" disabled={!v.trim()}>{p.action}</button></footer>
      </form>
    </Dialog>
  );
}
export function Confirm(p: { title: string; text: string; action: string; onDone: () => void; onClose: () => void }) {
  return (
    <Dialog title={p.title} onClose={p.onClose}>
      <p>{p.text}</p>
      <footer><button type="button" class="btn" onClick={p.onClose}>Cancel</button><button type="button" class="btn main" autoFocus onClick={() => { p.onDone(); p.onClose(); }}>{p.action}</button></footer>
    </Dialog>
  );
}

export type Item = { label: string; icon?: any; onClick: () => void; danger?: boolean };
/** Items with a dash between them are separated by a line. */
export function Menu(p: { label: string; icon?: ComponentChildren; text?: string; items: (Item | "-" | false | undefined)[] }) {
  const [at, set] = useState<DOMRect | null>(null);
  const box = useRef<HTMLDivElement>(null), btn = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (!at || !box.current) return;
    // Below the button, or above it when there is no room.
    const b = box.current, w = b.offsetWidth, h = b.offsetHeight;
    b.style.left = `${Math.max(8, Math.min(at.right - w, innerWidth - w - 8))}px`;
    b.style.top = `${Math.max(8, at.bottom + h + 8 > innerHeight ? at.top - h - 5 : at.bottom + 5)}px`;
    b.querySelector("button")?.focus();
  }, [at]);
  useEffect(() => {
    if (!at) return;
    const off = (e: Event) => { if (!box.current?.contains(e.target as Node) && !btn.current?.contains(e.target as Node)) set(null); };
    // A scroll that ended before the click can still report late, so only leave when the button really moved.
    const moved = (e: Event) => { const r = btn.current?.getBoundingClientRect(); if (!r || Math.abs(r.top - at.top) > 2 || Math.abs(r.left - at.left) > 2) off(e); };
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") { set(null); btn.current?.focus(); }
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      e.preventDefault();
      const l = [...box.current!.querySelectorAll("button")], i = l.indexOf(document.activeElement as HTMLButtonElement);
      l[(i + (e.key === "ArrowDown" ? 1 : l.length - 1)) % l.length].focus();
    };
    window.addEventListener("pointerdown", off, true);
    window.addEventListener("keydown", keys);
    window.addEventListener("scroll", moved, true);
    window.addEventListener("resize", off);
    return () => { window.removeEventListener("pointerdown", off, true); window.removeEventListener("keydown", keys); window.removeEventListener("scroll", moved, true); window.removeEventListener("resize", off); };
  }, [at]);
  const items = p.items.filter(Boolean) as (Item | "-")[];
  return (
    <>
      <button ref={btn} type="button" class={p.text ? "btn" : "icon"} aria-label={p.label} title={p.text ? undefined : "More"} aria-haspopup="menu" aria-expanded={!!at} onClick={(e) => { e.stopPropagation(); set(at ? null : e.currentTarget.getBoundingClientRect()); }}>{p.icon}{p.text}</button>
      {/* Outside the card it belongs to, or the card would cover it and move it while it is clicked. */}
      {at && createPortal(<div ref={box} class="menu" role="menu">{items.map((i, n) => i === "-" ? <hr key={n} /> : <button type="button" role="menuitem" key={i.label} class={i.danger ? "danger" : ""} onClick={(e) => { e.stopPropagation(); set(null); i.onClick(); }}>{i.icon ? <i.icon size={16} strokeWidth={1.8} /> : <span />}{i.label}</button>)}</div>, btn.current!.closest("dialog") ?? document.body)}
    </>
  );
}

export const quiet = () => prefs.value.lowPower;
