// Collects the licence texts of everything that ships inside the program.
import { execFileSync } from "node:child_process"; import { readdirSync, readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs"; import { dirname, join } from "node:path";
const j = (a) => JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-gnu", ...a], { maxBuffer: 1 << 28 }));
const m = j([]), nodes = new Map(m.resolve.nodes.map((n) => [n.id, n])), seen = new Set(), todo = [m.packages.find((p) => p.name === "vanta-voice").id];
while (todo.length) { const id = todo.pop(); if (seen.has(id)) continue; seen.add(id); for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) todo.push(d.pkg); }
const texts = (dir) => (existsSync(dir) ? readdirSync(dir) : []).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f)).map((f) => { try { return readFileSync(join(dir, f), "utf8").trim(); } catch { return ""; } }).filter(Boolean);
const items = m.packages.filter((p) => seen.has(p.id) && p.source).map((p) => ({ name: `${p.name} ${p.version}`, lic: p.license ?? "see text", t: texts(dirname(p.manifest_path)) }));
for (const p of ["preact", "@preact/signals", "@preact/signals-core", "lucide-preact", "@fontsource-variable/instrument-sans"]) { const d = join("ui/node_modules", p), k = JSON.parse(readFileSync(join(d, "package.json"))); items.push({ name: `${p} ${k.version}`, lic: k.license, t: texts(d) }); }
items.sort((a, b) => a.name.localeCompare(b.name));
const groups = new Map(); for (const i of items) for (const t of i.t) { const k = t.replace(/\s+/g, " "); if (!groups.has(k)) groups.set(k, { t, by: [] }); groups.get(k).by.push(i.name); }
mkdirSync("dist/app", { recursive: true });
writeFileSync("dist/app/Licences.txt", `Vanta Voice\n\nVirtual microphone: VB-CABLE by VB-Audio Software (https://vb-audio.com/Cable/). It is donationware, is downloaded from VB-Audio when you ask for it, and is not part of this program.\n\nStarter sounds (all CC0 or public domain):\n${readFileSync("app/starter/SOURCES.md", "utf8").split("\n").filter((l) => /^\| (?!Sound|---)/.test(l)).map((l) => "  " + l.split("|").slice(1, 4).map((x) => x.trim()).join(" - ")).join("\n")}\n\nThis program contains the following open-source parts:\n\n${items.map((i) => `  ${i.name}  (${i.lic})`).join("\n")}\n\n${[...groups.values()].map((g) => `${"-".repeat(78)}\n${g.by.join(", ")}\n\n${g.t}\n`).join("\n")}`.replace(/\r?\n/g, "\r\n"));
const lic = {}; items.forEach((i) => (lic[i.lic] = (lic[i.lic] ?? 0) + 1)); console.log(items.length, "parts,", groups.size, "texts", lic); console.log("without text:", items.filter((i) => !i.t.length).map((i) => i.name).join(", "));

