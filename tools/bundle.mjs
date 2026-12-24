// Lists the built interface files for the Rust program to embed.
import { readdirSync, statSync, writeFileSync, existsSync } from "node:fs"; import { join, resolve } from "node:path";
const root = "ui/dist", walk = (d) => readdirSync(d).flatMap((f) => { const p = join(d, f); return statSync(p).isDirectory() ? walk(p) : [p]; });
const files = existsSync(root) ? walk(root) : [];
writeFileSync("app/src/bundle.rs", `static FILES: &[(&str, &[u8])] = &[\n${files.map((f) => `    (${JSON.stringify(f.slice(root.length + 1).replaceAll("\\", "/"))}, include_bytes!(r"${resolve(f)}")),`).join("\n")}\n];\n`);
console.log(files.length, "files,", Math.round(files.reduce((a, f) => a + statSync(f).size, 0) / 1024), "KB");
