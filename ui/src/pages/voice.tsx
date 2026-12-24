import { useState } from "preact/hooks";
import { Headphones, MoreHorizontal, RotateCcw, Save, Trash2 } from "lucide-preact";
import { Ask, KeyButton, Menu, Pills, Row, Slider, Toggle, pct, signed } from "../controls";
import { PLAIN, audio, changed, loaded, open, run, saved, setAudio, toast, tweak } from "../state";
import type { Params } from "../types";

const db = signed("dB"), st = signed("st");
const steps = (v: number) => (Math.abs(v) < 0.05 ? "Normal" : `${v > 0 ? "+" : ""}${v.toFixed(1)}`);
const BANDS = ["60", "150", "400", "1k", "2.4k", "5k", "9k", "14k"];

export function VoicePage() {
  const a = audio.value, p = a.voice;
  const [tab, setTab] = useState<"easy" | "voice" | "tone" | "character" | "space">("easy");
  const [box, setBox] = useState(false);
  const S = (k: keyof Params, label: string, min: number, max: number, step: number, format: (v: number) => string, from = min, hint?: string) =>
    <Slider label={label} value={p[k] as number} min={min} max={max} step={step} from={from} reset={PLAIN[k] as number} format={format} hint={hint} onChange={(x) => tweak({ [k]: x } as Partial<Params>)} />;
  const P = (k: keyof Params, label: string, hint?: string) => S(k, label, 0, 1, 0.01, pct, 0, hint);
  const D = (k: keyof Params, label: string, hint?: string) => S(k, label, -15, 15, 0.5, db, 0, hint);
  const aim = p.targetHz > 0;
  const pitch = () => (aim ? S("targetHz", "Pitch", 60, 350, 1, (x) => `${Math.round(x)} Hz`, 60) : S("pitch", "Pitch", -12, 12, 0.1, steps, 0));
  return (
    <div class="page">
      <header class="title"><div><h1>Voice editor</h1><p class="soft">Move the sliders until you like how you sound. Friends hear the change straight away.</p></div>
        <Toggle bare label="Use the changed voice" on={a.voiceOn && changed.value} disabled={!changed.value} onChange={(voiceOn) => setAudio({ voiceOn })} /></header>
      <div class="btns">
        <button class={"btn" + (a.monitorVoice ? " lit" : "")} aria-pressed={a.monitorVoice} onClick={() => setAudio({ monitorVoice: !a.monitorVoice })}><Headphones size={15} />{a.monitorVoice ? "Stop listening" : "Hear myself"}</button>
        <button class="btn" disabled={!changed.value} onClick={() => setAudio({ voice: PLAIN })}><RotateCcw size={15} />Back to normal</button>
        <span class="gap" />
        <button class="btn main" disabled={!changed.value || !!loaded.value} onClick={() => setBox(true)}><Save size={15} />Save this voice</button>
      </div>
      <Pills label="Settings group" value={tab} onChange={setTab} options={[{ value: "easy", label: "Simple" }, { value: "voice", label: "Pitch and body" }, { value: "tone", label: "Tone and EQ" }, { value: "character", label: "Character" }, { value: "space", label: "Radio and room" }]} />

      {tab === "easy" && <section class="card easy">
        {([
          [pitch(), "Left is lower, right is higher"],
          [S("formant", "Age", -7, 12, 0.1, steps, 0), "Left sounds older and bigger, right sounds younger and smaller"],
          [S("intonation", "Expression", 0, 2, 0.01, pct, 1), "Left is flat like a robot, right is lively"],
          [P("breath", "Breathiness"), "Adds soft air, like speaking close to the mic"],
          [D("brightness", "Clarity"), "Left is dull, right is crisp"],
          [D("bass", "Bass"), "Left is thin, right is full and deep"],
          [P("roughness", "Roughness"), "Adds a hoarse rasp"],
          [P("robot", "Robot"), "Turns you into a machine"],
          [P("reverb", "Room"), "Puts you in a bigger space"],
          [S("intensity", "Strength", 0, 1, 0.01, pct, 0), "How much of all the changes to use"],
        ] as [any, string][]).map(([s, d]) => <div key={d}>{s}<small class="soft">{d}</small></div>)}
      </section>}

      {tab === "voice" && <div class="grid2">
        <section class="card"><h2>Pitch</h2>
          <Pills label="Pitch mode" value={aim ? "aim" : "shift"} onChange={(m) => tweak(m === "aim" ? { targetHz: 120, pitch: 0 } : { targetHz: 0 })} options={[{ value: "shift", label: "Higher or lower" }, { value: "aim", label: "Aim for a pitch" }]} />
          {pitch()}
          {aim && <small class="soft">Your own pitch is measured while you talk and moved here.</small>}
          {S("intonation", "Melody", 0, 2, 0.01, pct, 1, "0% is monotone, 100% is your own melody")}
          {P("pitchSnap", "Snap to notes")}
        </section>
        <section class="card"><h2>Body</h2>
          {S("formant", "Age", -7, 12, 0.1, steps, 0, "Size of the throat and mouth. Lower sounds older, higher sounds younger")}
          {D("resonance", "Resonance")}
          {S("resonanceHz", "Resonance position", 150, 6000, 10, (x) => (x < 1000 ? `${Math.round(x)} Hz` : `${(x / 1000).toFixed(1)} kHz`), 150)}
          {S("output", "Loudness", -24, 12, 0.5, db, 0)}
        </section>
      </div>}

      {tab === "tone" && <div class="grid2">
        <section class="card"><h2>Tone</h2>{D("bass", "Bass")}{D("warmth", "Warmth")}{D("tone", "Tilt", "Negative is darker, positive is brighter overall")}{D("brightness", "Brightness")}{D("treble", "Treble")}</section>
        <section class="card"><h2>Equaliser</h2>
          <div class="eq">{BANDS.map((b, i) => (
            <label key={b}><input type="range" min={-15} max={15} step={0.5} value={p.eq[i]} aria-label={`${b} Hz`} style={{ "--a": `${Math.min(50, ((p.eq[i] + 15) / 30) * 100)}%`, "--b": `${Math.max(50, ((p.eq[i] + 15) / 30) * 100)}%` } as any}
              onInput={(e) => tweak({ eq: p.eq.map((x, k) => (k === i ? +e.currentTarget.value : x)) })} onDblClick={() => tweak({ eq: p.eq.map((x, k) => (k === i ? 0 : x)) })} /><span class="num">{p.eq[i] > 0 ? "+" : ""}{p.eq[i]}</span><small>{b}</small></label>))}</div>
        </section>
        <section class="card wide2"><h2>Dynamics</h2><div class="cols">{P("compression", "Compression", "Evens out quiet and loud")}{P("deEss", "Soften S sounds")}{P("distortion", "Distortion")}</div></section>
      </div>}

      {tab === "character" && <div class="grid2">
        <section class="card"><h2>Throat</h2>{P("breath", "Breath")}{P("roughness", "Roughness")}{P("tremor", "Tremor")}</section>
        <section class="card"><h2>Machine</h2>{P("robot", "Robot")}{S("robotHz", "Robot note", 0, 300, 1, (x) => (x < 40 ? "Follows you" : `${Math.round(x)} Hz`))}{P("ring", "Metallic ring")}{S("ringHz", "Ring frequency", 5, 600, 1, (x) => `${Math.round(x)} Hz`)}</section>
        <section class="card"><h2>Second voice</h2>{P("layer1", "Amount")}{S("layer1Pitch", "Pitch", -24, 24, 0.5, st, 0)}{S("layer1Formant", "Age", -7, 12, 0.1, steps, 0)}</section>
        <section class="card"><h2>Third voice</h2>{P("layer2", "Amount")}{S("layer2Pitch", "Pitch", -24, 24, 0.5, st, 0)}{S("layer2Formant", "Age", -7, 12, 0.1, steps, 0)}</section>
      </div>}

      {tab === "space" && <div class="grid2">
        <section class="card"><h2>Radio</h2>{P("radio", "Small speaker")}{P("radioNoise", "Static")}<Toggle label="Squelch" detail="A short hiss when you stop talking" on={p.squelch} onChange={(x) => tweak({ squelch: x })} /></section>
        <section class="card"><h2>Room</h2>{P("reverb", "Reverb")}{P("reverbSize", "Room size")}{P("chorus", "Chorus")}</section>
        <section class="card wide2"><h2>Echo</h2><div class="cols">{P("echo", "Echo")}{S("echoMs", "Echo time", 20, 600, 5, (x) => `${Math.round(x)} ms`, 20)}</div></section>
      </div>}
      <p class="soft tip">Double-click a slider to put it back. Microphone volume and noise removal are under <button class="link" onClick={() => open("settings", "audio")}>Settings, Audio</button>.</p>

      <section class="card"><h2>Your saved voices</h2>
        {saved.value.length ? <div class="mine">{saved.value.map((v) => { const on = a.voiceOn && loaded.value?.id === v.id; return (
          <article key={v.id} class={on ? "on" : ""}><button aria-pressed={on} onClick={() => run("voice.use", { id: v.id })}>{v.name}</button><KeyButton small action={`voice:${v.id}`} label={v.name} />
            <Menu label={`More for ${v.name}`} icon={<MoreHorizontal size={15} />} items={[{ label: "Replace with the current settings", icon: Save, onClick: () => run("voice.save", { id: v.id, name: v.name }).then(() => toast(`Saved ${v.name}.`)) }, { label: "Delete this voice", icon: Trash2, danger: true, onClick: () => run("voice.delete", { id: v.id }) }]} /></article>); })}</div>
          : <p class="soft">Nothing saved yet. Change something above, then click Save this voice. Each saved voice can have its own key.</p>}
      </section>
      <section class="card rows"><h2>Keys</h2>
        <Row label="Changed voice on or off"><KeyButton action="toggleVoice" label="Changed voice on or off" /></Row>
        <Row label="Hear myself on or off"><KeyButton action="hearSelf" label="Hear myself on or off" /></Row>
      </section>
      {box && <Ask title="Save this voice" label="Name" value={`My voice ${saved.value.length + 1}`} action="Save voice" onClose={() => setBox(false)} onDone={(name) => run("voice.save", { name }).then(() => toast(`Saved ${name}.`))} />}
    </div>
  );
}
