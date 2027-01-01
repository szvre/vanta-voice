import { useEffect, useState } from "preact/hooks";
import { Film, FolderOpen, Search } from "lucide-preact";
import { Dialog } from "./controls";
import { Crop } from "./player";
import { run, toast } from "./state";
import { clock, when } from "./util";

type Clip = { path: string; name: string; game: string; when: number; seconds: number; image: string };
const label = (c: Clip) => c.name || `${c.game || "Clip"}, ${when(c.when)}`;

/** Choose a Medal clip, keep the best part of it, and it becomes a sound. */
export function Medal({ category, onClose }: { category: string; onClose: () => void }) {
  const [list, setList] = useState<Clip[] | null>(null), [q, setQ] = useState(""), [game, setGame] = useState(""), [more, setMore] = useState(60);
  const [busy, setBusy] = useState(""), [pick, setPick] = useState<{ c: Clip; seconds: number; peaks: number[] } | null>(null);
  const load = (cmd: string) => run<Clip[]>(cmd).then((l) => { setList(l ?? []); setGame(""); });
  useEffect(() => void load("medal.list"), []);
  const choose = (c: Clip) => {
    if (busy) return;
    setBusy(c.path);
    run("clip.open", { path: c.path }).then((r) => { setBusy(""); if (r) setPick({ c, ...r }); });
  };
  if (pick) return <Crop t={{ id: 0, path: pick.c.path, name: label(pick.c), kind: "clip", seconds: pick.seconds, created: pick.c.when, bytes: 0, peaks: pick.peaks }} onClose={() => setPick(null)}
    clip={(name, from, to) => run("clip.add", { path: pick.c.path, name, from, to, category }).then((r) => { if (r === undefined) return false; toast("Added to your soundboard.", "ok", name); onClose(); return true; })} />;
  const games = [...new Set((list ?? []).map((c) => c.game).filter(Boolean))].sort(), s = q.trim().toLowerCase();
  const hits = (list ?? []).filter((c) => (!game || c.game === game) && (!s || `${label(c)} ${c.game}`.toLowerCase().includes(s)));
  return (
    <Dialog wide title="Add from Medal" onClose={onClose}>
      <p class="soft">Pick a clip, keep the part you want, and only its sound goes on your soundboard. Your clip in Medal isn't changed.</p>
      {list && list.length > 0 && <div class="filter">
        <label class="search"><Search size={15} /><input type="search" placeholder="Search clips" aria-label="Search clips" value={q} onInput={(e) => { setQ(e.currentTarget.value); setMore(60); }} /></label>
        {games.length > 1 && <span class="select"><select aria-label="Game" value={game} onChange={(e) => { setGame(e.currentTarget.value); setMore(60); }}><option value="">All games</option>{games.map((g) => <option key={g} value={g}>{g}</option>)}</select></span>}
      </div>}
      {!list ? <p class="soft">Looking for your clips…</p>
        : !list.length ? <div class="empty"><p>No Medal clips found on this PC. If you keep them somewhere else, choose that folder below.</p></div>
        : !hits.length ? <div class="empty"><p>No clip matches.</p></div>
        : <div class="clips">{hits.slice(0, more).map((c) => (
            <button type="button" key={c.path} class={busy === c.path ? "busy" : ""} aria-label={`Use ${label(c)}`} title={label(c)} onClick={() => choose(c)}>
              <span class="shot"><Film size={22} />{c.image && <img src={c.image} alt="" loading="lazy" onError={(e) => (e.currentTarget.hidden = true)} />}{c.seconds > 0 && <em class="num">{clock(c.seconds)}</em>}</span>
              <b>{busy === c.path ? "Opening…" : label(c)}</b><small>{c.name ? `${c.game ? c.game + ", " : ""}${when(c.when)}` : c.game ? "Medal clip" : ""}</small>
            </button>))}
            {hits.length > more && <button type="button" class="btn morebtn" onClick={() => setMore(more + 120)}>Show more</button>}
          </div>}
      <footer><button type="button" class="btn" onClick={() => load("medal.folder")}><FolderOpen size={15} />Choose another folder</button></footer>
    </Dialog>
  );
}
