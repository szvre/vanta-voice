import { useEffect, useRef, useState } from "preact/hooks";
import { Pause, Play, RotateCcw, RotateCw, Scissors } from "lucide-preact";
import { Dialog, Wave } from "./controls";
import { live, run, tap, toast } from "./state";
import { clock, tenths } from "./util";
import type { Take } from "./types";

/** The player that plays recordings */
const TAKE = 3;
const place = (m: { playing: [number, number, boolean][] }) => m.playing.find((p) => p[0] === TAKE)?.[1];

/** Drag to any place in a recording. Works while it plays, is paused or has ended. */
export function SkipBar({ t, onCrop }: { t: Take; onCrop: () => void }) {
  const bar = useRef<HTMLInputElement>(null), now = useRef<HTMLElement>(null), drag = useRef(false), at = useRef(0), until = useRef(0), max = Math.max(0.1, t.seconds);
  const show = (s: number) => {
    at.current = s;
    const b = bar.current;
    if (!b) return;
    b.value = String(s);
    b.style.setProperty("--b", `${(s / max) * 100}%`);
    b.setAttribute("aria-valuetext", clock(s));
    now.current!.textContent = clock(s);
  };
  // Right after a jump the player may still report the old place for a moment.
  useEffect(() => tap((m) => { const p = place(m); if (!drag.current && p !== undefined && performance.now() > until.current) show(Math.min(p, max)); }), [t.id, max]);
  const go = (s: number) => {
    s = Math.max(0, Math.min(max, s));
    until.current = performance.now() + 150;
    show(s);
    if (live.value.playing.includes(TAKE)) run("take.seek", { seconds: s });
    else run("take.play", { id: t.id, at: s >= max - 0.05 ? 0 : s });
  };
  return (
    <div class="skip">
      <button class="icon" aria-label="Back 5 seconds" title="Back 5 seconds" onClick={() => go(at.current - 5)}><RotateCcw size={16} /></button>
      <span class="num" ref={now as any}>0:00</span>
      <input ref={bar} type="range" min={0} max={max} step={0.01} aria-label={`Place in ${t.name}`} style={{ "--a": "0%", "--b": "0%" } as any}
        onPointerDown={() => (drag.current = true)} onInput={(e) => show(+e.currentTarget.value)}
        onChange={(e) => { drag.current = false; go(+e.currentTarget.value); }} onPointerUp={() => (drag.current = false)} />
      <span class="num soft">{clock(t.seconds)}</span>
      <button class="icon" aria-label="Forward 5 seconds" title="Forward 5 seconds" onClick={() => go(at.current + 5)}><RotateCw size={16} /></button>
      <button class="btn slimbtn" onClick={onCrop}><Scissors size={14} />Crop</button>
    </div>
  );
}

/** Choose the part to keep with two handles. */
/** With `clip` it is a file that is not a recording yet, and the part becomes a sound. */
export function Crop({ t, onClose, clip }: { t: Take; onClose: () => void; clip?: (name: string, from: number, to: number) => Promise<boolean> }) {
  const [name, setName] = useState(t.name);
  const [a, setA] = useState(0), [b, setB] = useState(t.seconds), [busy, setBusy] = useState(false);
  const box = useRef<HTMLDivElement>(null), head = useRef<HTMLElement>(null), len = Math.max(0.1, t.seconds), least = Math.min(0.2, len);
  const ends = useRef({ a, b }); ends.current = { a, b };
  const mine = useRef(false), on = live.value.playing.includes(TAKE) && mine.current;
  const stop = () => { if (mine.current) run("take.stop"); mine.current = false; };
  const left = (v: number) => setA(Math.max(0, Math.min(ends.current.b - least, v)));
  const right = (v: number) => setB(Math.min(len, Math.max(ends.current.a + least, v)));
  useEffect(() => { run("take.stop"); return stop; }, []);
  useEffect(() => tap((m) => {
    const p = mine.current ? place(m) : undefined, h = head.current;
    if (h) { h.hidden = p === undefined; if (p !== undefined) h.style.left = `${Math.min(100, (p / len) * 100)}%`; }
    // Only the part that is kept is played.
    if (p !== undefined && p >= ends.current.b) stop();
  }), [len]);
  const hold = (set: (v: number) => void) => ({
    onPointerDown: (e: PointerEvent) => { stop(); (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); },
    onPointerMove: (e: PointerEvent) => { if (!(e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) return; const r = box.current!.getBoundingClientRect(); set(((e.clientX - r.left) / r.width) * len); },
  });
  const keys = (v: number, set: (v: number) => void) => (e: KeyboardEvent) => { const d = e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : 0; if (d) { e.preventDefault(); stop(); set(v + d * (e.shiftKey ? 1 : 0.1)); } };
  const listen = () => { if (on) return stop(); mine.current = true; clip ? run("clip.play", { path: t.path, seconds: t.seconds, at: a }) : run("take.play", { id: t.id, at: a }); };
  const add = () => { stop(); setBusy(true); clip!(name.trim() || t.name, a, b).then((ok) => ok || setBusy(false)); };
  const save = (copy: boolean) => {
    stop(); setBusy(true);
    run("take.crop", { id: t.id, from: a, to: b, copy }).then((r) => { setBusy(false); if (r !== undefined) { toast(copy ? "Saved as a new recording." : "Cropped.", "ok", `${tenths(b - a)} long`); onClose(); } });
  };
  const whole = a <= 0 && b >= len, pc = (v: number) => `${(v / len) * 100}%`;
  const Edge = ({ name, v, set }: { name: string; v: number; set: (v: number) => void }) => (
    <div class="edge"><small class="soft">{name}</small><span><button class="icon small" aria-label={`${name} earlier`} title="A tenth of a second earlier" onClick={() => { stop(); set(v - 0.1); }}>−</button><b class="num">{tenths(v)}</b><button class="icon small" aria-label={`${name} later`} title="A tenth of a second later" onClick={() => { stop(); set(v + 0.1); }}>+</button></span></div>);
  return (
    <Dialog wide title={clip ? "Choose the part you want" : `Crop ${t.name}`} onClose={() => !busy && onClose()}>
      <p class="soft">Drag the two handles. The bright part between them is what you keep.</p>
      <div class="crop" ref={box}>
        <Wave peaks={t.peaks} />
        <i class="cut" style={{ left: 0, width: pc(a) }} /><i class="cut" style={{ left: pc(b), right: 0 }} />
        <i class="keep" style={{ left: pc(a), width: pc(b - a) }} />
        <i class="now" ref={head as any} hidden />
        <button class="grip" role="slider" aria-label="Start" aria-valuemin={0} aria-valuemax={len} aria-valuenow={a} aria-valuetext={tenths(a)} style={{ left: pc(a) }} {...hold(left) as any} onKeyDown={keys(a, left)} />
        <button class="grip" role="slider" aria-label="End" aria-valuemin={0} aria-valuemax={len} aria-valuenow={b} aria-valuetext={tenths(b)} style={{ left: pc(b) }} {...hold(right) as any} onKeyDown={keys(b, right)} />
      </div>
      <div class="edges">{Edge({ name: "Start", v: a, set: left })}<button class="btn" onClick={listen}>{on ? <Pause size={15} /> : <Play size={15} />}{on ? "Stop" : "Listen to this part"}</button>{Edge({ name: "End", v: b, set: right })}</div>
      {clip && <label class="field"><span>Name</span><input value={name} maxLength={80} onInput={(e) => setName(e.currentTarget.value)} /></label>}
      <p class="soft">You keep <b class="num">{tenths(b - a)}</b> of {tenths(len)}.{clip ? " Short sounds work best on a soundboard." : " If you crop this one, the full version goes to the Recycle Bin."}</p>
      {clip ? <footer><button class="btn" disabled={busy} onClick={onClose}>Back</button><button class="btn main" disabled={busy} onClick={add}>{busy ? "Adding…" : "Add to soundboard"}</button></footer>
      : <footer><button class="btn" disabled={busy || whole} onClick={() => save(true)}>Save as a new one</button><button class="btn main" disabled={busy || whole} onClick={() => save(false)}>{busy ? "Cropping…" : "Crop this one"}</button></footer>}
    </Dialog>
  );
}
