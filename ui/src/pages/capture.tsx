import { useEffect, useRef, useState } from "preact/hooks";
import { Circle, FileDown, FolderOpen, History, MoreHorizontal, Pause, Pencil, Play, Plus, Power, Scissors, Square, Trash2, Volume2 } from "lucide-preact";
import { Ask, Confirm, Dialog, KeyButton, Live, Menu, Meter, Row, Select, Slider, Toggle, Wave } from "../controls";
import { on } from "../api";
import { Crop, SkipBar } from "../player";
import { clash, info, live, record, replay, run, setRecord, setReplay, takes, tap, toast } from "../state";
import { clock, size, when, words } from "../util";
import type { Format, Sources, Take } from "../types";

const FORMATS: { value: Format; label: string; about: string }[] = [
  { value: "mp3", label: "MP3", about: "Small, plays everywhere. Best for sharing" },
  { value: "m4a", label: "M4A", about: "Smallest file, plays on phones" },
  { value: "flac", label: "FLAC", about: "Perfect quality, medium size" },
  { value: "wav", label: "WAV", about: "Perfect quality, large file" },
];
const LENGTHS = [15, 30, 60, 120, 300, 600];

type Src = keyof Sources;
function SourceList({ s, set, all }: { s: Sources; set: (s: Sources) => void; all?: boolean }) {
  const flip = (k: Src) => (v: boolean) => { const n = { ...s, [k]: v }; if (!Object.values(n).some(Boolean)) return toast("Keep at least one of these on.", "error"); set(n); };
  return (
    <>
      <Toggle label="Everything I hear" detail="Friends, games, music and videos" on={s.system} onChange={flip("system")} />
      {s.system && <ProgramPick />}
      <Toggle label="My soundboard" detail="Sounds you play" on={s.sounds} onChange={flip("sounds")} />
      <Toggle label="My voice" detail={s.voice ? "The way friends hear you" : "You are not in it"} on={s.voice} onChange={flip("voice")} />
      {all && <Toggle label="My microphone without changes" detail="Your normal voice, even while the voice editor is on" on={s.mic} onChange={flip("mic")} />}
    </>
  );
}

/** Everything the PC plays, or one program. Asked for only when wanted. */
function ProgramPick() {
  const [list, setList] = useState<{ pid: number; name: string }[]>([]), [pid, setPid] = useState(0);
  const load = () => run<{ list: { pid: number; name: string }[]; pid: number }>("programs").then((r) => { if (r) { setList(r.list); setPid(r.pid); } });
  useEffect(() => { load(); return on("source", setPid); }, []);
  const options = [{ value: 0, label: "All programs" }, ...list.map((p) => ({ value: p.pid, label: `Only ${p.name}` }))];
  if (pid && !list.some((p) => p.pid === pid)) options.push({ value: pid, label: "One program" });
  return <Row label="Hear it from" detail="Shows programs that have sound right now"><span onPointerDown={load}><Select label="Hear it from" value={pid} options={options} onChange={(v) => { setPid(v); run("system.source", { pid: v }); }} /></span></Row>;
}

function Takes({ kind }: { kind?: string }) {
  const list = takes.value.filter((t) => !kind || t.kind === kind);
  const [open, setOpen] = useState<number | null>(null);
  const [box, setBox] = useState<{ kind: "rename" | "delete" | "export" | "crop"; t: Take } | null>(null);
  const on = live.value.playing.includes(3), held = live.value.held;
  const play = (t: Take, at = 0) => {
    if (open === t.id && on && !at) return void run("take.pause", { on: !held });
    if (open === t.id && on) return void run("take.seek", { seconds: at });
    setOpen(t.id); run("take.play", { id: t.id, at });
  };
  if (!list.length) return <div class="empty"><p>{kind === "replay" ? "Nothing saved yet. Your replays appear here." : "Nothing recorded yet. Your recordings appear here."}</p></div>;
  return (
    <div class="takes">
      {list.map((t) => {
        const now = open === t.id && on;
        return (
          <article key={t.id} class={now ? "on" : ""}>
            <button class="round" aria-label={now && !held ? `Pause ${t.name}` : `Play ${t.name}`} title={now && !held ? "Pause" : "Listen, only you hear it"} onClick={() => play(t)}>{now && !held ? <Pause size={16} /> : <Play size={16} />}</button>
            <div class="take-text"><b>{t.name}</b><small class="soft num">{when(t.created)}, {size(t.bytes)}, {t.path.split(".").pop()?.toUpperCase()}</small></div>
            <Wave peaks={t.peaks} id={now ? 3 : undefined} seconds={t.seconds} onSeek={(s) => play(t, Math.max(0.01, s))} />
            <KeyButton small action={`take:${t.id}`} label={t.name} />
            <span class="num">{clock(t.seconds)}</span>
            <Menu label={`More for ${t.name}`} icon={<MoreHorizontal size={16} />} items={[
              { label: "Crop", icon: Scissors, onClick: () => setBox({ kind: "crop", t }) },
              { label: "Play to friends", icon: Volume2, onClick: () => { setOpen(t.id); run("take.play", { id: t.id, mic: true }); } },
              { label: "Add to soundboard", icon: Plus, onClick: () => run("take.toBoard", { id: t.id }) },
              "-",
              { label: "Show the file", icon: FolderOpen, onClick: () => run("take.reveal", { id: t.id }) },
              { label: "Save a copy as…", icon: FileDown, onClick: () => setBox({ kind: "export", t }) },
              { label: "Rename", icon: Pencil, onClick: () => setBox({ kind: "rename", t }) },
              "-",
              { label: "Delete", icon: Trash2, danger: true, onClick: () => setBox({ kind: "delete", t }) },
            ]} />
            {open === t.id && <SkipBar key={t.id} t={t} onCrop={() => setBox({ kind: "crop", t })} />}
          </article>);
      })}
      {box?.kind === "rename" && <Ask title="Rename" label="Name" value={box.t.name} action="Rename" onClose={() => setBox(null)} onDone={(name) => run("take.rename", { id: box.t.id, name })} />}
      {box?.kind === "delete" && <Confirm title={`Delete ${box.t.name}?`} text="The file goes to the Windows Recycle Bin." action="Delete" onClose={() => setBox(null)} onDone={() => run("take.delete", { id: box.t.id })} />}
      {box?.kind === "crop" && <Crop t={box.t} onClose={() => setBox(null)} />}
      {box?.kind === "export" && <Dialog title="Save a copy as" onClose={() => setBox(null)}><div class="choices">{FORMATS.map((f) => <button key={f.value} onClick={() => { const id = box.t.id; setBox(null); run("take.export", { id, format: f.value }).then((r) => r !== undefined && toast("Copy saved.")); }}><b>{f.label}</b><small>{f.about}</small></button>)}</div></Dialog>}
    </div>
  );
}

export function ReplayPage() {
  const r = replay.value, ring = useRef<SVGCircleElement>(null), C = 2 * Math.PI * 86, len = words(r.seconds);
  useEffect(() => tap((m) => ring.current?.setAttribute("stroke-dashoffset", String(C * (1 - (r.on ? Math.min(1, m.replay / r.seconds) : 0))))), [r.on, r.seconds]);
  return (
    <div class="page">
      <header class="title"><div><h1>Instant replay</h1><p class="soft">Did something funny just happen? Save the last {len} of what you heard.</p></div>
        <span class="stateful">{r.on ? "On" : "Off"}<Toggle bare label="Instant replay" on={r.on} onChange={(on) => setReplay({ on })} /></span></header>
      <section class={"replay" + (r.on ? "" : " off")}>
        <button class="dial" onClick={() => run("replay.save")}>
          <svg viewBox="0 0 190 190" aria-hidden="true"><circle cx="95" cy="95" r="86" /><circle ref={ring} class="fill" cx="95" cy="95" r="86" stroke-dasharray={C} stroke-dashoffset={C} transform="rotate(-90 95 95)" /></svg>
          <span>{r.on ? <><History size={24} /><b>Save the last<br />{len}</b><small class="num"><Live of={(m) => (m.replay >= r.seconds - 0.5 ? "Ready" : `${clock(m.replay)} so far`)} /></small></> : <><Power size={24} /><b>Turn it on</b></>}</span>
        </button>
        <div class="replay-side">
          <Row label="Key" detail={clash.value.includes("saveReplay") ? "It works, but another program reacts to it too" : "Press it in your game to save"}><KeyButton action="saveReplay" label="Save the replay" /></Row>
          <Row label="How far back" detail={`Uses ${Math.max(1, Math.round((r.seconds * 48000 * 4) / 1e6))} MB of memory`}><Select label="How far back" value={r.seconds} options={LENGTHS.map((x) => ({ value: x, label: x === 60 ? "1 minute" : words(x) }))} onChange={(seconds) => setReplay({ seconds })} /></Row>
          <div class="hear"><small>{r.on ? "What it hears now" : "Turned off, so it hears nothing"}</small><Meter of={(m) => (r.on ? m.heard : 0)} tone="accent" /></div>
          <div class="btns">{live.value.playing.includes(2) ? <button class="btn" onClick={() => run("preview.stop")}><Square size={13} />Stop</button> : <button class="btn" disabled={!r.on} onClick={() => run("replay.play")}><Play size={15} />Listen before saving</button>}</div>
        </div>
      </section>
      <section class="card"><header class="head flat"><div><h2>Saved replays</h2><small class="soft">Press play, then drag the bar to skip or click Crop. Set key plays one to friends from inside a game</small></div></header><Takes kind="replay" /></section>
      <div class="grid2">
        <section class="card"><h2>What gets saved</h2><SourceList s={r.sources} set={(sources) => setReplay({ sources })} /></section>
        <section class="card"><h2>More keys and file type</h2>
          <Row label="Save it as a sound" detail="Goes to your soundboard"><KeyButton action="replayToBoard" label="Save the replay as a sound" /></Row>
          <Row label="Play the last one to friends" detail="Press again to stop"><KeyButton action="playReplay" label="Play the last replay to friends" /></Row>
          <Row label="Turn instant replay on or off"><KeyButton action="toggleReplay" label="Instant replay on or off" /></Row>
          <Row label="File type" detail={FORMATS.find((f) => f.value === r.format)?.about}><Select label="Replay file type" value={r.format} options={FORMATS} onChange={(format) => setReplay({ format })} /></Row>
        </section>
      </div>
    </div>
  );
}

export function Recordings() {
  const r = record.value, l = { ...live.value, recording: live.value.recording && !live.value.clip };
  return (
    <div class="page">
      <header class="title"><div><h1>Recordings</h1><p class="soft">Click the red button to start and again to stop. The key does the same from inside a game.</p></div></header>
      <section class={"card recorder" + (l.recording ? " on" : "")}>
        <button class="recbtn" aria-label={l.recording ? "Stop recording" : "Start recording"} onClick={() => run(l.recording ? "record.stop" : "record.start")}>{l.recording ? <Square size={22} /> : <Circle size={24} />}</button>
        <div><b class="num clock">{l.recording ? <Live of={(m) => clock(m.rec)} /> : "0:00"}</b><small class="soft">{l.recording ? (l.paused ? "Paused" : "Recording now") : "Ready to record"}</small></div>
        {l.recording && <button class="btn" onClick={() => run("record.pause", { on: !l.paused })}>{l.paused ? <Play size={15} /> : <Pause size={15} />}{l.paused ? "Continue" : "Pause"}</button>}
        <span class="gap" />
        <div class="keycol"><small class="soft">Start or stop</small><KeyButton action="record" label="Start or stop recording" /></div>
        <div class="keycol"><small class="soft">Pause or continue</small><KeyButton action="pauseRecord" label="Pause or continue recording" /></div>
      </section>
      <section class="card"><header class="head flat"><div><h2>Your recordings and replays</h2><small class="soft">Press play, then drag the bar to skip or click Crop. Set key plays one to friends from inside a game</small></div></header><Takes /></section>
      <div class="grid2">
        <section class="card"><h2>What gets recorded</h2><SourceList all s={r.sources} set={(sources) => setRecord({ sources })} /></section>
        <section class="card"><h2>The file</h2>
          <Row label="File type" detail={FORMATS.find((f) => f.value === r.format)?.about}><Select label="Recording file type" value={r.format} options={FORMATS} onChange={(format) => setRecord({ format })} /></Row>
          {(r.format === "mp3" || r.format === "m4a") && <Slider label="Quality" value={r.kbps} min={96} max={320} step={32} reset={256} from={96} format={(v) => `${v} kbps`} onChange={(kbps) => setRecord({ kbps })} />}
          <Row label="Folder" detail={<span class="path" title={info.value.folder}>{info.value.folder}</span>}><button class="btn" onClick={() => run<string>("record.folder").then((f) => f && (info.value = { ...info.value, folder: f }))}><FolderOpen size={15} />Change</button></Row>
          <label class="field"><span>File names</span><input value={r.pattern} maxLength={80} onChange={(e) => setRecord({ pattern: e.currentTarget.value.trim() || "{type} {date} {time}" })} /></label>
          <p class="soft">{"{type}, {date} and {time}"} are filled in for you.</p>
        </section>
      </div>
    </div>
  );
}
