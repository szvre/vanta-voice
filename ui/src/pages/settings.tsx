import { useState } from "preact/hooks";
import { Copy, Gamepad2, Info, Keyboard, Mic, Palette, Plus, RefreshCw, Trash2 } from "lucide-preact";
import { Confirm, KeyButton, Live, Meter, Pills, Row, Select, Slider, Toggle, pct, volume } from "../controls";
import { ask } from "../api";
import { audio, boards, hotkeys, info, prefs, run, saved, setAudio, setPrefs, setUi, setup, status, tab, takes, toast, ui, type Tab } from "../state";
import { THEMES, lum, mix, resolve } from "../theme";
import type { Device, Theme, UiPrefs } from "../types";

const TABS: [Tab, string, string, any][] = [
  ["audio", "Audio", "Microphone and headphones", Mic],
  ["shortcuts", "Keys and pop-ups", "Control the app inside games", Keyboard],
  ["gaming", "Gaming mode", "Use as little of the PC as possible", Gamepad2],
  ["look", "Appearance", "Themes, colours and size", Palette],
  ["app", "App", "Start-up, updates and setup", Info],
];
export function Settings() {
  const P = { audio: AudioPage, shortcuts: Shortcuts, gaming: Gaming, look: Look, app: AppPage }[tab.value];
  return (
    <div class="page settings">
      <aside class="subnav" aria-label="Settings"><h1>Settings</h1>
        {TABS.map(([id, name, about, Icon]) => <button key={id} class={tab.value === id ? "on" : ""} aria-label={name} aria-current={tab.value === id ? "page" : undefined} onClick={() => (tab.value = id)}><Icon size={18} strokeWidth={1.8} /><span class="nav-text"><b>{name}</b><small>{about}</small></span></button>)}
      </aside>
      <div class="subpage" key={tab.value}><P /></div>
    </div>
  );
}

function Gaming() {
  const a = audio.value, p = prefs.value;
  return (
    <>
      <header class="title"><div><h2 class="big">Gaming mode</h2><p class="soft">Closes this window and keeps only the sound engine running in the tray, next to the clock. Your voice, sounds and shortcuts keep working.</p></div></header>
      <section class="card gamecard"><span class="vicon large" style={{ "--c": "var(--accent)" } as any}><Gamepad2 size={26} strokeWidth={1.7} /></span><div class="row-text"><b>Start gaming mode</b><small>Click the Vanta Voice icon in the tray to come back</small></div><span class="gap" /><button class="btn main big" onClick={() => run("gaming")}>Start now</button></section>
      <section class="card rows">
        <Row label="Shortcut" detail="Starts gaming mode from anywhere"><KeyButton action="gaming" label="Gaming mode" /></Row>
        <Row label="Delay" detail="Lowest reacts fastest. Choose Safe if you hear crackling while a heavy game runs"><Pills label="Delay" value={a.latency} options={[{ value: "low", label: "Lowest" }, { value: "balanced", label: "Balanced" }, { value: "safe", label: "Safe" }]} onChange={(latency) => setAudio({ latency })} /></Row>
        <Toggle label="Low performance mode" detail="No animations and slower meters. Behind a game the window already slows down by itself" on={p.lowPower} onChange={(lowPower) => setPrefs({ lowPower })} />
        <Toggle label="Keep running when closed" detail="The close button then works like gaming mode" on={p.closeToTray} onChange={(closeToTray) => setPrefs({ closeToTray })} />
      </section>
      <section class="card"><h3>Right now</h3><dl class="stats"><div><dt>Added delay</dt><dd><Live of={(m) => `${Math.round(m.delay)} ms`} /></dd></div><div><dt>Audio time in use</dt><dd><Live of={(m) => `${(m.load * 100).toFixed(1)}%`} /></dd></div><div><dt>Gaps in the sound</dt><dd><Live of={(m) => String(m.underruns)} /></dd></div></dl></section>
    </>
  );
}

function AudioPage() {
  const a = audio.value, s = status.value;
  const gone = (id: string, l: Device[]) => !!id && !l.some((d) => d.id === id);
  const opts = (l: Device[], auto: string, now: string) => [{ value: "", label: auto }, ...l.map((d) => ({ value: d.id, label: d.name })), ...(gone(now, l) ? [{ value: now, label: "Your device (not connected)" }] : [])];
  const Away = ({ id, l, using }: { id: string; l: Device[]; using: string }) => (gone(id, l) && using ? <p class="soft">The device you chose isn't connected. Using {using} until it's back.</p> : null);
  const mics = s.devices.inputs.filter((d) => !d.isVirtual), real = s.devices.outputs.filter((d) => !d.isVirtual), cable = s.devices.outputs.filter((d) => d.isVirtual);
  return (
    <>
      <header class="title"><div><h2 class="big">Audio</h2><p class="soft">Changes apply straight away. New devices appear by themselves.</p></div><button class="btn" onClick={() => run("devices.refresh")}><RefreshCw size={15} />Reconnect devices</button></header>
      <div class="grid2">
        <section class="card"><h2>Microphone</h2>
          <Select wide label="Microphone" value={a.input} options={opts(mics, "Windows default microphone", a.input)} onChange={(input) => setAudio({ input })} />
          <Away id={a.input} l={mics} using={s.mic.health === "ok" ? s.mic.name : ""} />
          {s.mic.health !== "ok" && <p class="bad">{s.mic.message}</p>}
          <Meter of={(m) => m.in} mark={a.gate ? 1 + a.gateDb / 54 : undefined} />
          <Slider label="Volume" value={a.micVolume} min={-60} max={24} step={0.5} from={-60} reset={0} format={volume} onChange={(micVolume) => setAudio({ micVolume })} />
          <Toggle label="Mute" on={a.muted} onChange={(muted) => setAudio({ muted })} />
          <Toggle label="Push to talk" detail="Only sends your voice while the key is held" on={a.pushToTalk} onChange={(pushToTalk) => setAudio({ pushToTalk })} />
          {a.pushToTalk && <Row label="Talk key"><KeyButton action="talk" label="Push to talk" /></Row>}
        </section>
        <section class="card"><h2>Virtual microphone</h2>
          {s.cable.health === "ok"
            ? <><p>In your other apps, choose this microphone:</p><button class="btn copy" onClick={() => { navigator.clipboard?.writeText(s.micName); toast("Copied."); }}><span>{s.micName}</span><Copy size={15} /></button></>
            : <><p class="bad">{s.cable.message}</p><button class="btn main" onClick={() => (setup.value = true)}>Set up the virtual microphone</button></>}
          {cable.length > 1 && <Row label="Send through"><Select label="Virtual device" value={a.virtualOut} options={opts(cable, "Choose for me", a.virtualOut)} onChange={(virtualOut) => setAudio({ virtualOut })} /></Row>}
          <Meter of={(m) => m.out} tone="accent" />
          <Slider label="Volume" value={a.outputVolume} min={-60} max={12} step={0.5} from={-60} reset={0} format={volume} onChange={(outputVolume) => setAudio({ outputVolume })} />
          <p class="soft">A limiter always keeps the signal from clipping.</p>
        </section>
        <section class="card"><h2>Make my voice clearer</h2>
          <Toggle label="Clear voice" detail="Makes a muffled microphone brighter. A clear one is left alone" on={a.clarity} onChange={(clarity) => setAudio({ clarity })} />
          <Slider label="Noise removal" value={a.noiseReduction} min={0} max={1} step={0.01} reset={0.85} format={(v) => (v === 0 ? "Off" : pct(v))} hint="Removes fans, hum and hiss" onChange={(noiseReduction) => setAudio({ noiseReduction })} />
          <Toggle label="Noise gate" detail="Silence when you are not talking" on={a.gate} onChange={(gate) => setAudio({ gate })} />
          {a.gate && <Slider label="Opens at" value={a.gateDb} min={-54} max={-10} step={1} reset={-48} from={-54} format={(v) => `${v} dB`} hint="The mark on the microphone meter shows this level" onChange={(gateDb) => setAudio({ gateDb })} />}
          <Toggle label="Echo prevention" detail="Turn on if you use loudspeakers instead of headphones" on={a.echoCancel} onChange={(echoCancel) => setAudio({ echoCancel })} />
        </section>
        <section class="card"><h2>Your headphones</h2>
          <Select wide label="Headphones" value={a.monitor} options={opts(real, "Windows default output", a.monitor)} onChange={(monitor) => setAudio({ monitor })} />
          <Away id={a.monitor} l={real} using={s.monitor.name} />
          {s.monitor.health === "error" || s.monitor.health === "missing" ? <p class="bad">{s.monitor.message}</p> : null}
          <Toggle label="Hear myself" detail="Use headphones, or the microphone picks it up again" on={a.monitorVoice} onChange={(monitorVoice) => setAudio({ monitorVoice })} />
          <Slider label="My voice" value={a.monitorVolume} min={-60} max={12} step={0.5} from={-60} reset={0} format={volume} onChange={(monitorVolume) => setAudio({ monitorVolume })} />
          <Slider label="Soundboard" value={a.soundMonitorVolume} min={-60} max={12} step={0.5} from={-60} reset={-6} format={volume} onChange={(soundMonitorVolume) => setAudio({ soundMonitorVolume })} />
        </section>
      </div>
    </>
  );
}

const ACTIONS: [string, [string, string, string?][]][] = [
  ["Instant replay", [["saveReplay", "Save the replay", "Keeps what you just heard as a file"], ["replayToBoard", "Save the replay as a sound", "Goes straight to your soundboard"], ["playReplay", "Play the last replay to friends", "Press again to stop"], ["toggleReplay", "Instant replay on or off"]]],
  ["Recordings", [["record", "Start or stop recording"], ["pauseRecord", "Pause or continue recording"]]],
  ["Soundboard", [["stopSounds", "Stop all sounds"], ["recordSound", "Record a new sound", "Press to start, press again to add it to your soundboard"]]],
  ["Voice", [["mute", "Mute or unmute my microphone"], ["toggleVoice", "Changed voice on or off"], ["hearSelf", "Hear myself on or off"], ["talk", "Push to talk", "Hold to speak. Turn it on under Audio"]]],
  ["App", [["gaming", "Start gaming mode"]]],
];
function Shortcuts() {
  const h = hotkeys.value, sounds = boards.value.boards.flatMap((b) => b.sounds).filter((s) => h[`sound:${s.id}`]), vs = saved.value.filter((v) => h[`voice:${v.id}`]), ts = takes.value.filter((t) => h[`take:${t.id}`]);
  return (
    <>
      <header class="title"><div><h2 class="big">Keys and pop-ups</h2><p class="soft">Click Set key, then press the key you want. Keys work inside games and while Vanta Voice is hidden, unless the game runs as administrator.</p></div></header>
      <section class="card rows"><h3>Pop-ups</h3>
        <Toggle label="Show a small pop-up when a key does something" detail="Appears in the top right corner over your game, for example when a replay was saved. Some games only show it in borderless or windowed mode" on={prefs.value.popups} onChange={(popups) => setPrefs({ popups })} />
        <Row label="See how it looks"><button class="btn" onClick={() => run("popup.test")}>Show one</button></Row>
      </section>
      {sounds.length > 0 && <section class="card rows"><h3>Your sounds</h3>{sounds.map((s) => <Row key={s.id} label={s.name}><KeyButton action={`sound:${s.id}`} label={s.name} /></Row>)}</section>}
      {ACTIONS.map(([g, l]) => <section key={g} class="card rows"><h3>{g}</h3>{l.map(([a, n, d]) => <Row key={a} label={n} detail={d}><KeyButton action={a} label={n} /></Row>)}</section>)}
      {vs.length > 0 && <section class="card rows"><h3>Your voices</h3>{vs.map((v) => <Row key={v.id} label={v.name}><KeyButton action={`voice:${v.id}`} label={v.name} /></Row>)}</section>}
      {ts.length > 0 && <section class="card rows"><h3>Your replays and recordings</h3>{ts.map((t) => <Row key={t.id} label={t.name}><KeyButton action={`take:${t.id}`} label={t.name} /></Row>)}</section>}
      <p class="soft">Every sound, saved voice, replay and recording has its own Set key button.</p>
    </>
  );
}

function Swatch({ t, on, pick }: { t: Theme; on: boolean; pick: () => void }) {
  return (
    <button class={"theme" + (on ? " on" : "")} aria-pressed={on} onClick={pick} style={{ background: t.bg, color: t.text, borderColor: mix(t.bg, t.text, 0.16) }}>
      <svg viewBox="0 0 120 56" aria-hidden="true"><rect x="0" y="0" width="28" height="56" fill={t.surface} /><rect x="36" y="8" width="76" height="26" rx="5" fill={t.surface} /><path d="M42 21q6-14 12 0t12 0 12 0 12 0 12 0" fill="none" stroke={t.accent} stroke-width="2" /><rect x="36" y="40" width="26" height="9" rx="4.5" fill={t.accent} /><rect x="66" y="40" width="26" height="9" rx="4.5" fill={t.button} /><rect x="6" y="10" width="16" height="3" rx="1.5" fill={t.text} opacity=".7" /><rect x="6" y="18" width="12" height="3" rx="1.5" fill={t.text} opacity=".35" /><rect x="6" y="26" width="14" height="3" rx="1.5" fill={t.text} opacity=".35" /></svg>
      <b>{t.name}</b>
    </button>
  );
}
const PARTS: [keyof Theme, string][] = [["bg", "Background"], ["surface", "Panels"], ["text", "Text"], ["accent", "Accent"], ["button", "Buttons"]];
function Look() {
  const u = ui.value, p = prefs.value, now = resolve(u), mine = u.custom.find((t) => t.id === u.theme);
  const choose = (t: Theme) => setUi({ theme: t.id, accent: "", mode: lum(t.bg) > 0.35 ? "light" : "dark" });
  const create = () => { const t = { ...now, id: `t${Date.now()}`, name: `My theme ${u.custom.length + 1}` }; setUi({ custom: [...u.custom, t], theme: t.id, accent: "" }); };
  const edit = (x: Partial<Theme>) => setUi({ custom: u.custom.map((t) => (t.id === u.theme ? { ...t, ...x } : t)), mode: x.bg ? (lum(x.bg) > 0.35 ? "light" : "dark") : u.mode });
  return (
    <>
      <header class="title"><div><h2 class="big">Appearance</h2><p class="soft">Pick a theme, then change anything you like.</p></div><Pills label="Light or dark" value={u.mode} options={[{ value: "dark", label: "Dark" }, { value: "light", label: "Light" }]} onChange={(mode) => setUi({ mode })} /></header>
      <section><div class="themes">{[...THEMES, ...u.custom].map((t) => <Swatch key={t.id} t={t} on={t.id === u.theme} pick={() => choose(t)} />)}<button class="theme new" onClick={create}><Plus size={20} /><b>Make your own</b></button></div></section>
      <div class="grid2">
        <section class="card"><h2>Colours</h2>
          {mine ? <><label class="field"><span>Theme name</span><input value={mine.name} maxLength={30} onChange={(e) => edit({ name: e.currentTarget.value.trim() || mine.name })} /></label>
            {PARTS.map(([k, l]) => <Row key={k} label={l}><input type="color" aria-label={l} value={mine[k]} onInput={(e) => edit({ [k]: e.currentTarget.value })} /></Row>)}
            <button class="btn" onClick={() => setUi({ custom: u.custom.filter((t) => t.id !== mine.id), theme: "vanta", mode: "dark" })}><Trash2 size={15} />Delete theme</button></>
            : <><Row label="Accent colour" detail={u.accent ? "Your own" : "From the theme"}><span class="btns">{u.accent && <button class="link" onClick={() => setUi({ accent: "" })}>Use theme colour</button>}<input type="color" aria-label="Accent colour" value={now.accent} onInput={(e) => setUi({ accent: e.currentTarget.value })} /></span></Row>
              <p class="soft">Make your own theme to change background, panel, text and button colours too. Text is adjusted when needed so it stays readable.</p></>}
        </section>
        <section class="card"><h2>Layout</h2>
          <Row label="Size"><Select label="Interface size" value={p.zoom} options={[0.8, 0.9, 1, 1.1, 1.25, 1.4].map((v) => ({ value: v, label: pct(v) }))} onChange={(zoom) => setPrefs({ zoom })} /></Row>
          <Row label="Sidebar"><Pills label="Sidebar" value={u.sidebar} options={[{ value: "full", label: "Detailed" }, { value: "slim", label: "Small" }]} onChange={(sidebar) => setUi({ sidebar })} /></Row>
          <Row label="Sounds"><Pills label="Soundboard size" value={u.pads} options={[{ value: "large", label: "Waveforms" }, { value: "compact", label: "Compact" }]} onChange={(pads) => setUi({ pads })} /></Row>
          <Row label="Animations"><Pills<UiPrefs["motion"]> label="Animations" value={u.motion} options={[{ value: "full", label: "Full" }, { value: "less", label: "Few" }, { value: "none", label: "None" }]} onChange={(motion) => setUi({ motion })} /></Row>
        </section>
      </div>
    </>
  );
}

function AppPage() {
  const p = prefs.value;
  const [checking, setChecking] = useState(false), [found, setFound] = useState<any>(null);
  const update = async () => {
    setChecking(true);
    try { const r = await ask("update.check"); if (!r) toast("You have the newest version."); else setFound(r); }
    catch (e: any) { toast(e.message, "error"); }
    setChecking(false);
  };
  return (
    <>
      <header class="title"><div><h2 class="big">App</h2><p class="soft">How Vanta Voice starts, closes and updates.</p></div></header>
      {found && <Confirm title={`Version ${found.version} is available`} text={`${found.notes} Vanta Voice closes while the update is installed.`} action="Install update" onClose={() => setFound(null)} onDone={() => run("update.install", found)} />}
      <div class="grid2">
        <section class="card"><h2>Windows</h2>
          <Toggle label="Keep running when closed" detail="Closing the window leaves only the sound engine, in the tray" on={p.closeToTray} onChange={(closeToTray) => setPrefs({ closeToTray })} />
          <Toggle label="Start with Windows" on={info.value.autostart} onChange={(on) => run("autostart", { on }).then(() => (info.value = { ...info.value, autostart: on }))} />
          <Toggle label="Start hidden in the tray" on={p.startHidden} onChange={(startHidden) => setPrefs({ startHidden })} />
        </section>
        <section class="card"><h2>About</h2>
          <Row label="Vanta Voice" detail={`Version ${info.value.version}`}>{info.value.updates ? <button class="btn" disabled={checking} onClick={update}>{checking ? "Checking…" : "Check for updates"}</button> : <span />}</Row>
          <p class="soft">The virtual microphone is VB-CABLE by VB-Audio. It is donationware: if you find it useful, <button class="link" onClick={() => run("open.url", { url: info.value.driverPage })}>support VB-Audio</button>.</p>
          <div class="btns"><button class="btn" onClick={() => (setup.value = true)}>Run setup again</button><button class="btn" onClick={() => run("quit")}>Quit Vanta Voice</button></div>
        </section>
      </div>
    </>
  );
}
