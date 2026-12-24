import "@fontsource-variable/instrument-sans/wght.css";
import "./style.css";
import { render } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";
import { Disc, FileAudio, Grid2x2, History, Mic, MicOff, Settings as Gear, SlidersHorizontal } from "lucide-preact";
import { VoicePage } from "./pages/voice";
import { Sounds } from "./pages/sounds";
import { Recordings, ReplayPage } from "./pages/capture";
import { Settings } from "./pages/settings";
import { Setup } from "./pages/setup";
import { Live, Meter, Toggle } from "./controls";
import { audio, changed, dragging, live, loaded, open, page, ready, replay, setAudio, setup, start, status, toasts, ui, type Page } from "./state";
import { clock, words } from "./util";

const NAV: [Page, string, string, any][] = [
  ["sounds", "Soundboard", "Play sounds to friends", Grid2x2],
  ["voice", "Voice editor", "Pitch, age, effects", SlidersHorizontal],
  ["replay", "Instant replay", "Save what just happened", History],
  ["recordings", "Recordings", "Record for as long as you like", FileAudio],
];
const PAGES: Record<Page, () => any> = { sounds: Sounds, voice: VoicePage, replay: ReplayPage, recordings: Recordings, settings: Settings };

/** Lives in the browser's top layer, so messages are visible over dialogs. */
function Toasts() {
  const ref = useRef<HTMLDivElement>(null), l = toasts.value;
  useLayoutEffect(() => { const e = ref.current!; e.hidePopover(); if (l.length) e.showPopover(); }, [l]);
  return <div ref={ref} popover="manual" class="toasts" role="status">{l.map((t) => <p key={t.id} class={t.kind}><b>{t.text}</b>{t.detail && <small>{t.detail}</small>}</p>)}</div>;
}

function NavButton({ id, name, about, Icon, dot }: { id: Page; name: string; about: string; Icon: any; dot?: string }) {
  const on = page.value === id;
  return (
    <button class={on ? "on" : ""} aria-current={on ? "page" : undefined} aria-label={name} onClick={() => open(id)}>
      <Icon size={20} strokeWidth={1.8} />
      <span class="nav-text"><b>{name}</b><small>{about}</small></span>
      {dot && <i class={"dot " + dot} />}
    </button>
  );
}

function App() {
  if (!ready.value) return null;
  const P = PAGES[page.value], a = audio.value, l = live.value;
  return (
    <div class={"app " + ui.value.sidebar}>
      <nav class="side" aria-label="Pages">
        <div class="brand"><svg viewBox="0 0 34 30" aria-hidden="true"><path d="M3 5v9M10 8v13" /><path class="mid" d="M17 13v13" /><path d="M24 8v13M31 5v9" /></svg><span><b>VANTA</b> VOICE</span></div>
        {NAV.map(([id, name, about, Icon]) => <NavButton key={id} id={id} name={name} about={id === "replay" ? (replay.value.on ? `On, last ${words(replay.value.seconds)}` : "Off") : id === "recordings" && l.recording && !l.clip ? "Recording now" : about} Icon={Icon} dot={id === "replay" && replay.value.on ? "live" : id === "recordings" && l.recording && !l.clip ? "rec" : id === "sounds" && l.clip ? "rec" : undefined} />)}
        <span class="gap" />
        <NavButton id="settings" name="Settings" about="Microphone, keys, themes" Icon={Gear} />
      </nav>
      <main key={page.value}><P /></main>
      <footer class="bar">
        <button class={"mic" + (a.muted ? " muted" : "")} aria-pressed={a.muted} aria-label={a.muted ? "Unmute microphone" : "Mute microphone"} title={a.muted ? "Click to unmute" : "Click to mute"} onClick={() => setAudio({ muted: !a.muted })}>{a.muted ? <MicOff size={18} /> : <Mic size={18} />}</button>
        <div class="bar-meter"><small>{a.muted ? "Muted" : a.pushToTalk && !l.talking ? "Hold your talk key" : "Your microphone"}</small><Meter of={(m) => m.in} /></div>
        <div class="bar-voice"><Toggle bare label="Changed voice" on={a.voiceOn && changed.value} disabled={!changed.value} onChange={(voiceOn) => setAudio({ voiceOn })} /><button onClick={() => open("voice")}><b>{a.voiceOn && changed.value ? loaded.value?.name ?? "Changed voice" : "Your normal voice"}</b><small>{!changed.value ? "Click to change it" : a.voiceOn ? "On" : "Changed voice is off"}</small></button></div>
        <div class="bar-meter"><small>{status.value.cable.health === "ok" ? "What others hear" : "No virtual microphone"}</small><Meter of={(m) => m.out} tone="accent" /></div>
        {l.recording && <button class="recnow" onClick={() => open(l.clip ? "sounds" : "recordings")}><Disc size={15} /><Live of={(m) => clock(m.rec)} /></button>}
      </footer>
      {dragging.value && <div class="dropover"><b>Drop to add to your soundboard</b></div>}
      {setup.value && <Setup />}
      <Toasts />
    </div>
  );
}
render(<App />, document.getElementById("app")!);
start();
