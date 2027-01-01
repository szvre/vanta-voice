import { useState } from "preact/hooks";
import { CircleDot, Copy, Film, Headphones, MoreHorizontal, Pause, Pencil, Play, Plus, Repeat, Search, Settings2, Sparkles, Square, Star, Trash2, TriangleAlert } from "lucide-preact";
import { Ask, Confirm, Dialog, KeyButton, Live, Menu, Pills, Row, Select, Slider, Toggle, Wave, volume } from "../controls";
import { adding, audio, board, boards, live, open, record, run, setAudio, setRecord, setUi, setup, status, toast, ui } from "../state";
import { Medal } from "../medal";
import { clock, short } from "../util";
import type { Sound, Sources } from "../types";

const CLIPS: { value: string; label: string; s: Sources }[] = [
  { value: "voice", label: "My voice", s: { mic: false, voice: true, sounds: false, system: false } },
  { value: "system", label: "What I hear", s: { mic: false, voice: false, sounds: false, system: true } },
];

type Box = { kind: "newBoard" | "renameBoard" | "deleteBoard" | "newCat" | "renameCat" | "remove"; s?: Sound };

export function Sounds() {
  const b = board.value, a = audio.value, st = status.value;
  const [q, setQ] = useState(""), [cat, setCat] = useState(""), [sort, setSort] = useState<"added" | "name" | "length" | "used">("added");
  const [edit, setEdit] = useState<number | null>(null), [box, setBox] = useState<Box | null>(null), [held, setHeld] = useState(false), [medal, setMedal] = useState(false);
  const at = cat === "*" || b.categories.includes(cat) ? cat : "", s = q.trim().toLowerCase();
  const list = b.sounds.filter((x) => (at === "" || (at === "*" ? x.favourite : x.category === at)) && (!s || x.name.toLowerCase().includes(s)));
  if (sort === "name") list.sort((x, y) => x.name.localeCompare(y.name));
  if (sort === "length") list.sort((x, y) => x.seconds - y.seconds);
  if (sort === "used") list.sort((x, y) => y.plays - x.plays);
  const playing = live.value.playing.filter((k) => k > 3), now = b.sounds.find((x) => x.id === edit);
  const set = (id: number, v: Partial<Sound>, quiet = false) => {
    if (quiet) boards.value = { ...boards.value, boards: boards.value.boards.map((y) => ({ ...y, sounds: y.sounds.map((x) => (x.id === id ? { ...x, ...v } : x)) })) };
    run("sound.set", { id, set: v, quiet });
  };
  const taping = live.value.clip, from = CLIPS.find((c) => record.value.clip[c.value as keyof Sources]) ?? CLIPS[0];
  const pauseAll = () => { run("sound.pauseAll", { on: !held }); setHeld(!held); };
  if (!playing.length && held) setHeld(false);
  return (
    <div class="page">
      <header class="title">
        <div><h1>Soundboard</h1><p class="soft">Click a sound and everyone in your voice chat hears it. Set a key to play it from inside a game.</p></div>
        <div class="btns">
          {playing.length > 0 && <><button class="btn" onClick={pauseAll}>{held ? <Play size={15} /> : <Pause size={15} />}{held ? "Resume" : "Pause"}</button>
          <button class="btn" onClick={() => run("sound.stopAll")}><Square size={14} />Stop all</button></>}
          <Menu label="Soundboard options" text="Options" icon={<Settings2 size={16} />} items={[
            { label: "Record a new sound", icon: CircleDot, onClick: () => run("sound.record") },
            { label: "Add the starter sounds", icon: Sparkles, onClick: () => run("sound.starter") },
            "-",
            { label: "New soundboard", icon: Plus, onClick: () => setBox({ kind: "newBoard" }) },
            { label: "Rename this soundboard", icon: Pencil, onClick: () => setBox({ kind: "renameBoard" }) },
            boards.value.boards.length > 1 && { label: "Delete this soundboard", icon: Trash2, danger: true, onClick: () => setBox({ kind: "deleteBoard" }) },
          ]} />
          <button class="btn" onClick={() => setMedal(true)}><Film size={16} />Add from Medal</button>
          <button class="btn main" onClick={() => run("sound.add", { category: at && at !== "*" ? at : null })}><Plus size={16} />Add sounds</button>
        </div>
      </header>

      {st.mic.health !== "ok" && <section class="card notice"><TriangleAlert size={19} /><div class="row-text"><b>Microphone problem</b><small>{st.mic.message}</small></div><span class="gap" /><button class="btn" onClick={() => open("settings", "audio")}>Audio settings</button></section>}
      {st.cable.health === "ok"
        ? <p class="soft micline">In Discord or your game, choose <button class="link" title="Copy the name" onClick={() => { navigator.clipboard?.writeText(st.micName); toast("Copied."); }}>{st.micName}<Copy size={13} /></button> as the microphone.</p>
        : <section class="card notice"><TriangleAlert size={19} /><div class="row-text"><b>Friends can't hear your sounds yet</b><small>Voice chat needs the virtual microphone. It takes about a minute to set up.</small></div><span class="gap" /><button class="btn main" onClick={() => (setup.value = true)}>Set it up</button></section>}

      {boards.value.boards.length > 1 && <Pills label="Soundboard" value={b.id} options={boards.value.boards.map((x) => ({ value: x.id, label: x.name }))} onChange={(id) => { run("board.select", { id }); setCat(""); }} />}
      {b.sounds.length > 0 && <div class="filter">
        <label class="search"><Search size={15} /><input type="search" placeholder="Search sounds" aria-label="Search sounds" value={q} onInput={(e) => setQ(e.currentTarget.value)} /></label>
        <div class="tabs">
          {[["", "All"], ["*", "Favourites"], ...b.categories.map((c) => [c, c])].map(([k, n]) => <button key={k} class={k === at ? "on" : ""} aria-pressed={k === at} onClick={() => setCat(k)}>{n}</button>)}
          <button class="add" aria-label="New group" title="Make a new group" onClick={() => setBox({ kind: "newCat" })}><Plus size={14} /></button>
          {at && at !== "*" && <Menu label="Group options" icon={<MoreHorizontal size={15} />} items={[{ label: "Rename group", icon: Pencil, onClick: () => setBox({ kind: "renameCat" }) }, { label: "Remove group, keep its sounds", icon: Trash2, onClick: () => { run("category.delete", { name: at }); setCat(""); } }]} />}
        </div>
        <Select label="Sort by" value={sort} onChange={setSort} options={[{ value: "added", label: "Sort: Oldest first" }, { value: "name", label: "Sort: A to Z" }, { value: "length", label: "Sort: Shortest first" }, { value: "used", label: "Sort: Most played" }]} />
      </div>}

      <div class={"pads " + ui.value.pads}>
        {list.map((x) => {
          const on = playing.includes(x.id);
          return (
            <article key={x.id} class={"pad" + (on ? " on" : "")}>
              <button class="pad-hit" aria-label={`Play ${x.name}`} onClick={() => run("sound.play", { id: x.id })} />
              <div class="pad-top"><b>{x.name}</b><small class="num soft">{short(x.seconds)}</small></div>
              {ui.value.pads === "large" && <Wave peaks={x.peaks} id={x.id} seconds={x.seconds} />}
              <footer><KeyButton small action={`sound:${x.id}`} label={x.name} />{x.looped && <Repeat size={12} class="soft" />}<span class="gap" />
                {on && <button class="icon" aria-label={`Stop ${x.name}`} onClick={() => run("sound.stop", { id: x.id })}><Square size={13} /></button>}
                <button class="icon" aria-label={`Hear ${x.name} privately`} title="Listen first: only you hear it" onClick={() => run("sound.play", { id: x.id, private: true })}><Headphones size={14} /></button>
                <button class={"icon" + (x.favourite ? " lit" : "")} aria-label={`Favourite ${x.name}`} title={x.favourite ? "Remove from favourites" : "Add to favourites"} aria-pressed={x.favourite} onClick={() => set(x.id, { favourite: !x.favourite })}><Star size={14} /></button>
                <Menu label={`More for ${x.name}`} icon={<MoreHorizontal size={14} />} items={[
                  { label: "Edit name and volume", icon: Pencil, onClick: () => setEdit(x.id) },
                  { label: "Listen first, only you hear it", icon: Headphones, onClick: () => run("sound.play", { id: x.id, private: true }) },
                  on && { label: "Pause", icon: Pause, onClick: () => run("sound.pause", { id: x.id, on: true }) },
                  on && { label: "Resume", icon: Play, onClick: () => run("sound.pause", { id: x.id, on: false }) },
                  { label: x.looped ? "Play it only once" : "Repeat until stopped", icon: Repeat, onClick: () => set(x.id, { looped: !x.looped }) },
                  "-",
                  { label: "Remove from soundboard", icon: Trash2, danger: true, onClick: () => setBox({ kind: "remove", s: x }) },
                ]} />
              </footer>
            </article>);
        })}
      </div>
      {adding.value > 0 && <p class="soft">Reading {adding.value} file{adding.value === 1 ? "" : "s"}…</p>}
      {!b.sounds.length && !adding.value && <button class="drop" onClick={() => run("sound.add")}><Plus size={22} /><b>Drop audio files here</b><span class="soft">or click to choose. MP3, WAV, OGG, FLAC, M4A and more.</span></button>}
      {b.sounds.length > 0 && !list.length && <div class="empty"><p>{s ? `No sound matches "${q}".` : "Nothing here yet. Edit a sound to put it in this group."}</p></div>}

      <section class={"card recsound" + (taping ? " on" : "")}>
        <button class="recbtn small" aria-label={taping ? "Finish the sound" : "Record a sound"} onClick={() => run("sound.record")}>{taping ? <Square size={16} /> : <CircleDot size={20} />}</button>
        <div class="row-text"><b>{taping ? <>Recording your sound, <Live of={(m) => clock(m.rec)} /></> : "Record a sound"}</b><small>{taping ? "Press again to add it to this soundboard" : "Say or play something and it becomes a new sound button"}</small></div>
        <span class="gap" />
        <Select label="Record from" value={from.value} options={CLIPS.map((c) => ({ ...c, label: `Record ${c.label.toLowerCase()}` }))} onChange={(v) => setRecord({ clip: CLIPS.find((c) => c.value === v)!.s })} />
        <KeyButton action="recordSound" label="Record a sound" />
      </section>
      <div class="grid2">
        <section class="card"><h2>Volume</h2>
          <Slider label="Others hear" value={a.soundVolume} min={-60} max={12} step={0.5} from={-60} reset={-3} format={volume} disabled={!a.soundsToMic} onChange={(v) => setAudio({ soundVolume: v })} />
          <Slider label="You hear" value={a.soundMonitorVolume} min={-60} max={12} step={0.5} from={-60} reset={-6} format={volume} onChange={(v) => setAudio({ soundMonitorVolume: v })} />
          <Toggle label="Send to voice chat" detail={a.soundsToMic ? "Your friends hear your sounds" : "Only you hear your sounds"} on={a.soundsToMic} onChange={(v) => setAudio({ soundsToMic: v })} />
        </section>
        <section class="card"><h2>Keys and playing</h2>
          <Row label="Stop all sounds"><KeyButton action="stopSounds" label="Stop all sounds" /></Row>
          <div class="again"><b>Pressing a sound that is already playing</b><Pills label="Pressing a sound that is already playing" value={ui.value.soundMode} onChange={(soundMode) => setUi({ soundMode })} options={[{ value: "restart", label: "Starts it again" }, { value: "overlap", label: "Plays it on top" }, { value: "toggle", label: "Stops it" }]} /></div>
        </section>
      </div>

      <details class="card help"><summary><b>Sounds or your voice cutting out in a call?</b><small>It's usually the voice chat removing them as noise. Click to see the fix</small></summary>
        <div><h3>Discord</h3><p>Open User Settings, then Voice. Set the input profile to <b>Studio</b>. If you don't see that, set noise suppression to <b>None</b>, and turn off echo cancellation, automatic gain control and automatic input sensitivity, then drag the sensitivity to the left.</p></div>
        <div><h3>Minecraft Simple Voice Chat</h3><p>Open its settings, turn the <b>denoiser off</b>, and use push to talk or a low voice activation level. With push to talk, hold the key while a sound plays.</p></div>
        <div><h3>Roblox and other games</h3><p>Turn off noise suppression in the game's voice settings if it has any. Vanta Voice already removes background noise from your microphone.</p></div>
      </details>

      {medal && <Medal category={at && at !== "*" ? at : ""} onClose={() => setMedal(false)} />}
      {now && <Dialog title="Edit sound" onClose={() => setEdit(null)}>
        <label class="field"><span>Name</span><input value={now.name} maxLength={80} onChange={(e) => e.currentTarget.value.trim() && set(now.id, { name: e.currentTarget.value.trim() })} /></label>
        <Wave peaks={now.peaks} id={now.id} seconds={now.seconds} />
        <Slider label="Volume" value={now.volume} min={-60} max={12} step={0.5} from={-60} reset={0} format={volume} hint="Sounds are already evened out to the same loudness" onChange={(v) => set(now.id, { volume: v }, true)} />
        <div class="row"><div class="row-text"><b>Group</b></div><Select label="Group" value={now.category} options={[{ value: "", label: "None" }, ...b.categories.map((c) => ({ value: c, label: c }))]} onChange={(category) => set(now.id, { category })} /></div>
        <Toggle label="Repeat until stopped" on={now.looped} onChange={(looped) => set(now.id, { looped })} />
        <div class="row"><div class="row-text"><b>Key</b><small>Works in games. Press Backspace to clear it</small></div><KeyButton action={`sound:${now.id}`} label={now.name} /></div>
        <footer><button class="btn" onClick={() => run("sound.play", { id: now.id, private: true })}><Headphones size={15} />Hear it</button><button class="btn main" onClick={() => setEdit(null)}>Done</button></footer>
      </Dialog>}
      {box?.kind === "newBoard" && <Ask title="New soundboard" label="Name" action="Create" onClose={() => setBox(null)} onDone={(name) => run("board.create", { name })} />}
      {box?.kind === "renameBoard" && <Ask title="Rename soundboard" label="Name" value={b.name} action="Rename" onClose={() => setBox(null)} onDone={(name) => run("board.rename", { id: b.id, name })} />}
      {box?.kind === "deleteBoard" && <Confirm title={`Delete ${b.name}?`} text="Only an empty soundboard can be deleted, so no sounds are lost by accident." action="Delete soundboard" onClose={() => setBox(null)} onDone={() => run("board.delete", { id: b.id })} />}
      {box?.kind === "newCat" && <Ask title="New group" label="Name" action="Create" onClose={() => setBox(null)} onDone={(name) => run("category.create", { name })} />}
      {box?.kind === "renameCat" && <Ask title="Rename group" label="Name" value={at} action="Rename" onClose={() => setBox(null)} onDone={(name) => run("category.rename", { old: at, name }).then(() => setCat(name))} />}
      {box?.kind === "remove" && <Confirm title={`Remove ${box.s!.name}?`} text="It leaves this soundboard. Your original file stays where it is." action="Remove sound" onClose={() => setBox(null)} onDone={() => run("sound.remove", { id: box.s!.id })} />}
    </div>
  );
}
