import { useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import { Activity, AudioWaveform, Baby, Bot, ChartNoAxesColumn, Headphones, MoreHorizontal, Mountain, Music, PersonStanding, Radio, Repeat, RotateCcw, Save, SlidersHorizontal, Trash2, Users, Venus, Volume2, Wind, Zap } from "lucide-preact";
import { Ask, KeyButton, Menu, Pills, Row, Slider, Toggle, pct, signed } from "../controls";
import { PLAIN, audio, changed, loaded, open, run, saved, setAudio, toast, tweak } from "../state";
import type { Params } from "../types";

const db = signed("dB"), st = signed("st");
const steps = (v: number) => (Math.abs(v) < 0.05 ? "Normal" : `${v > 0 ? "+" : ""}${v.toFixed(1)}`);
type Group = { id: string; name: string; icon: typeof Zap; about: string; keys: (keyof Params)[]; items: [ComponentChildren, string][] };
const BANDS = ["60", "150", "400", "1k", "2.4k", "5k", "9k", "14k"];

export function VoicePage() {
  const a = audio.value, p = a.voice;
  const [tab, setTab] = useState("easy");
  const [box, setBox] = useState(false);
  const S = (k: keyof Params, label: string, min: number, max: number, step: number, format: (v: number) => string, from = min) =>
    <Slider label={label} value={p[k] as number} min={min} max={max} step={step} from={from} reset={PLAIN[k] as number} format={format} onChange={(x) => tweak({ [k]: x } as Partial<Params>)} />;
  const P = (k: keyof Params, label: string) => S(k, label, 0, 1, 0.01, pct, 0);
  const D = (k: keyof Params, label: string) => S(k, label, -15, 15, 0.5, db, 0);
  /** A woman or a child, never both. Moving one of the details switches the whole thing on. */
  const who = (w: "feminine" | "kid", to: Partial<Params>) => tweak({ ...(w === "kid" ? { feminine: 0 } : { kid: 0 }), ...(p[w] ? {} : { [w]: 0.9 }), ...to });
  const W = (w: "feminine" | "kid", k: keyof Params, label: string, min = 0, max = 1, step = 0.01, format: (v: number) => string = pct) =>
    <Slider label={label} value={p[k] as number} min={min} max={max} step={step} from={min} reset={PLAIN[k] as number} format={format} onChange={(x) => who(w, { [k]: x } as Partial<Params>)} />;
  const aim = p.targetHz > 0;
  const pitch = () => (aim ? S("targetHz", "Pitch", 60, 350, 1, (x) => `${Math.round(x)} Hz`, 60) : S("pitch", "Pitch", -12, 12, 0.1, steps, 0));
  const hz = (x: number) => `${x < 10 ? x.toFixed(1) : Math.round(x)} times a second`, ms = (x: number) => `${Math.round(x)} ms`;
  const groups: Group[] = [
    { id: "easy", name: "Simple", icon: SlidersHorizontal, about: "The most useful sliders in one place.", keys: [], items: [
      [pitch(), "Left is lower, right is higher"],
      [S("formant", "Age", -7, 12, 0.1, steps, 0), "Left sounds older and bigger, right sounds younger and smaller. For a child, use Kid"],
      [S("intonation", "Expression", 0, 2, 0.01, pct, 1), "Left is flat like a robot, right is lively"],
      [P("breath", "Breathiness"), "Adds soft air, like speaking close to the mic"],
      [D("brightness", "Clarity"), "Left is dull, right is crisp"],
      [D("bass", "Bass"), "Left is thin, right is full and deep"],
      [P("roughness", "Roughness"), "Adds a hoarse rasp"],
      [P("robot", "Robot"), "Turns you into a machine"],
      [P("reverb", "Room"), "Puts you in a bigger space"],
      [S("intensity", "Strength", 0, 1, 0.01, pct, 0), "How much of all the changes to use"]] },
    { id: "feminine", name: "Feminine", icon: Venus, about: "Makes your voice sound like a woman's. Start with the first slider, then fine-tune.", keys: ["feminine", "feminineHz", "feminineSize", "feminineMelody", "feminineSoft", "feminineChest"], items: [
      [W("feminine", "feminine", "How feminine"), "Changes pitch, throat, melody and tone together. Around 80 to 100% works best"],
      [W("feminine", "feminineHz", "Pitch", 160, 280, 1, (x) => (x < 185 ? "Low" : x < 225 ? "Average" : x < 255 ? "High" : "Very high") + `, ${Math.round(x)} Hz`), "Your own pitch is measured and moved here"],
      [W("feminine", "feminineSize", "Younger or smaller"), "Left is a grown woman, right is a girl"],
      [W("feminine", "feminineMelody", "Lively"), "How much your voice goes up and down"],
      [W("feminine", "feminineSoft", "Soft and airy"), "Adds gentle breath"],
      [W("feminine", "feminineChest", "Less chest"), "Takes out the deep, heavy part of your voice"]] },
    { id: "kid", name: "Kid", icon: Baby, about: "Makes you sound like a child. Start with the first slider, then fine-tune.", keys: ["kid", "kidHz", "kidSize", "kidLively", "kidBoyish"], items: [
      [W("kid", "kid", "How childlike"), "Changes pitch, throat and melody together. Around 80 to 100% works best"],
      [W("kid", "kidHz", "Pitch", 220, 380, 1, (x) => (x < 250 ? "Low" : x < 290 ? "Average" : x < 330 ? "High" : "Very high") + `, ${Math.round(x)} Hz`), "Your own pitch is measured and moved here"],
      [W("kid", "kidSize", "Younger"), "Left is about twelve, right is about five"],
      [W("kid", "kidLively", "Lively"), "How much your voice goes up and down"],
      [W("kid", "kidBoyish", "Girl or boy"), "Left is softer like a girl, right is rougher like a boy"]] },
    { id: "pitch", name: "Pitch", icon: Music, about: "How high or low you speak.", keys: ["pitch", "targetHz", "intonation", "pitchSnap"], items: [
      [<Pills label="Pitch mode" value={aim ? "aim" : "shift"} onChange={(m) => tweak(m === "aim" ? { targetHz: 120, pitch: 0 } : { targetHz: 0 })} options={[{ value: "shift", label: "Higher or lower" }, { value: "aim", label: "Aim for a pitch" }]} />, aim ? "Your own pitch is measured while you talk and moved to this one" : "Moves your own pitch up or down"],
      [pitch(), "Left is lower, right is higher"],
      [S("intonation", "Melody", 0, 2, 0.01, pct, 1), "0% is one flat note, 100% is your own melody"],
      [P("pitchSnap", "Autotune"), "Snaps your voice to musical notes"]] },
    { id: "body", name: "Age and body", icon: PersonStanding, about: "The size of the person speaking.", keys: ["formant", "nasal", "resonance", "resonanceHz"], items: [
      [S("formant", "Age", -7, 12, 0.1, steps, 0), "Left sounds older and bigger, right sounds younger and smaller. For a child, use Kid"],
      [P("nasal", "Blocked nose"), "Talks through the nose, like having a cold"],
      [D("resonance", "Resonance"), "Makes one part of your voice ring out or disappear"],
      [S("resonanceHz", "Resonance position", 150, 6000, 10, (x) => (x < 1000 ? `${Math.round(x)} Hz` : `${(x / 1000).toFixed(1)} kHz`), 150), "Left is the chest, right is the teeth. Needs Resonance"]] },
    { id: "throat", name: "Throat", icon: Wind, about: "Air, rasp and shaking.", keys: ["breath", "whisper", "roughness", "tremor", "tremorHz"], items: [
      [P("whisper", "Whisper"), "Takes the tone out of your voice and leaves only air"],
      [P("breath", "Breathiness"), "Adds soft air, like speaking close to the mic"],
      [P("roughness", "Roughness"), "Adds a hoarse rasp"],
      [P("tremor", "Shaky voice"), "Trembles like someone cold, scared or very old"],
      [S("tremorHz", "Shaking speed", 1, 14, 0.1, hz), "Needs Shaky voice"]] },
    { id: "tone", name: "Tone", icon: AudioWaveform, about: "Deep, warm, bright or sharp.", keys: ["bass", "warmth", "tone", "brightness", "treble"], items: [
      [D("bass", "Bass"), "Left is thin, right is full and deep"],
      [D("warmth", "Warmth"), "Fills out the lower middle"],
      [D("tone", "Dark or bright"), "Tilts the whole voice one way"],
      [D("brightness", "Clarity"), "Left is dull, right is crisp"],
      [D("treble", "Treble"), "The air at the very top"]] },
    { id: "eq", name: "Equaliser", icon: ChartNoAxesColumn, about: "Turn eight parts of the sound up or down. Left is deep, right is sharp.", keys: ["eq"], items: [] },
    { id: "level", name: "Loudness", icon: Volume2, about: "Even, loud and easy to hear.", keys: ["compression", "deEss", "output"], items: [
      [P("compression", "Even out"), "Makes quiet words louder and shouts softer"],
      [P("deEss", "Soften S sounds"), "Takes the hiss out of sharp S sounds"],
      [S("output", "Loudness", -24, 12, 0.5, db, 0), "How loud the changed voice is"]] },
    { id: "grit", name: "Distortion", icon: Zap, about: "Broken mics and old consoles.", keys: ["distortion", "crush", "crushRate"], items: [
      [P("distortion", "Distortion"), "Overloaded, like shouting into a cheap mic"],
      [P("crush", "8-bit"), "Coarse and buzzy, like an old game"],
      [P("crushRate", "Old recording"), "Fewer samples, so the top turns metallic"]] },
    { id: "robot", name: "Robot", icon: Bot, about: "Machines and metal.", keys: ["robot", "robotHz", "ring", "ringHz"], items: [
      [P("robot", "Robot"), "Turns you into a machine"],
      [S("robotHz", "Robot note", 0, 300, 1, (x) => (x < 40 ? "Follows you" : `${Math.round(x)} Hz`)), "Far left follows your voice, the rest is one fixed note. Needs Robot"],
      [P("ring", "Metallic ring"), "A clanging, alien edge"],
      [S("ringHz", "Ring pitch", 5, 600, 1, (x) => `${Math.round(x)} Hz`), "Low flutters, high clangs. Needs Metallic ring"]] },
    { id: "layers", name: "Extra voices", icon: Users, about: "More people speaking along with you.", keys: ["layer1", "layer1Pitch", "layer1Formant", "layer2", "layer2Pitch", "layer2Formant"], items: [
      [P("layer1", "Second voice"), "How loud it is"],
      [P("layer2", "Third voice"), "How loud it is"],
      [S("layer1Pitch", "Second voice pitch", -24, 24, 0.5, st, 0), "12 is a whole octave"],
      [S("layer2Pitch", "Third voice pitch", -24, 24, 0.5, st, 0), "12 is a whole octave"],
      [S("layer1Formant", "Second voice age", -7, 12, 0.1, steps, 0), "Left is older, right is younger"],
      [S("layer2Formant", "Third voice age", -7, 12, 0.1, steps, 0), "Left is older, right is younger"]] },
    { id: "motion", name: "Movement", icon: Activity, about: "Sounds that keep moving while you talk.", keys: ["wobble", "wobbleHz", "wah", "wahHz", "flanger", "chorus"], items: [
      [P("wobble", "Wobble"), "Your volume goes up and down, like talking into a fan"],
      [S("wobbleHz", "Wobble speed", 0.3, 20, 0.1, hz), "Needs Wobble"],
      [P("wah", "Wah"), "Opens and closes like a mouth"],
      [S("wahHz", "Wah speed", 0.1, 8, 0.1, hz), "Needs Wah"],
      [P("flanger", "Jet"), "A swooshing sweep, like a plane passing"],
      [P("chorus", "Chorus"), "Wide and dreamy, like a small crowd"]] },
    { id: "radio", name: "Radio and calls", icon: Radio, about: "Walkie-talkies, phones and bad signal.", keys: ["radio", "radioNoise", "squelch", "dropout"], items: [
      [P("radio", "Small speaker"), "Like a phone or a walkie-talkie"],
      [P("radioNoise", "Static"), "Hiss and crackle while you talk"],
      [P("dropout", "Bad signal"), "Your voice keeps cutting out"],
      [<Toggle label="End hiss" detail="A short hiss when you stop talking. Needs Static or Small speaker" on={p.squelch} onChange={(x) => tweak({ squelch: x })} />, ""]] },
    { id: "space", name: "Places", icon: Mountain, about: "Where you seem to be.", keys: ["reverb", "reverbSize", "underwater"], items: [
      [P("reverb", "Room"), "Puts you in a bigger space"],
      [P("reverbSize", "Room size"), "Left is a bathroom, right is a cathedral. Needs Room"],
      [P("underwater", "Underwater"), "Muffled and swaying"]] },
    { id: "echo", name: "Echo and stutter", icon: Repeat, about: "Your words come back again.", keys: ["echo", "echoMs", "echoRepeats", "stutter", "stutterMs"], items: [
      [P("echo", "Echo"), "How loud the echo is"],
      [S("echoMs", "Echo time", 20, 600, 5, ms, 20), "How long until it comes back. Needs Echo"],
      [P("echoRepeats", "Echo repeats"), "Right keeps coming back for longer. Needs Echo"],
      [P("stutter", "Stutter"), "Repeats bits of words, like a glitching game"],
      [S("stutterMs", "Stutter length", 30, 220, 5, ms), "Short buzzes, long repeats whole sounds. Needs Stutter"]] },
  ];
  const differs = (k: keyof Params) => { const x = p[k], y = PLAIN[k]; return Array.isArray(x) ? x.some((n, i) => Math.abs(n - (y as number[])[i]) > 1e-3) : typeof x === "number" ? Math.abs(x - (y as number)) > 1e-3 : x !== y; };
  /** The details of Feminine and Kid do nothing while their first slider is at zero */
  const inUse = (x: Group) => (x.id === "feminine" || x.id === "kid" ? p[x.id] > 0 : x.keys.some(differs));
  const g = groups.find((x) => x.id === tab)!, used = inUse(g);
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
      <div class="cats" role="radiogroup" aria-label="Categories">{groups.map((x) => { const on = inUse(x); return (
        <button key={x.id} role="radio" aria-checked={x.id === tab} aria-label={x.name + (on ? ", changed" : "")} onClick={() => setTab(x.id)}><x.icon size={19} /><span>{x.name}</span>{on && <i title="Something here is changed" />}</button>); })}</div>

      <section class="card">
        <header class="row"><div class="row-text"><h2>{g.name}</h2><small>{g.about}</small></div>
          {used && <button class="btn slimbtn" onClick={() => tweak(Object.fromEntries(g.keys.map((k) => [k, PLAIN[k]])) as Partial<Params>)}><RotateCcw size={13} />Reset {g.name.toLowerCase()}</button>}</header>
        {tab === "eq" ? <div class="eq">{BANDS.map((b, i) => (
            <label key={b}><input type="range" min={-15} max={15} step={0.5} value={p.eq[i]} aria-label={`${b} Hz`} style={{ "--a": `${Math.min(50, ((p.eq[i] + 15) / 30) * 100)}%`, "--b": `${Math.max(50, ((p.eq[i] + 15) / 30) * 100)}%` } as any}
              onInput={(e) => tweak({ eq: p.eq.map((x, k) => (k === i ? +e.currentTarget.value : x)) })} onDblClick={() => tweak({ eq: p.eq.map((x, k) => (k === i ? 0 : x)) })} /><span class="num">{p.eq[i] > 0 ? "+" : ""}{p.eq[i]}</span><small>{b}</small></label>))}</div>
          : <div class="easy" key={tab}>{g.items.map(([s, d], i) => <div key={i}>{s}{d && <small class="soft">{d}</small>}</div>)}</div>}
      </section>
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
