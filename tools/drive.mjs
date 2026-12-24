// Drives the real window of a `uitest` build. drive.mjs <port> <script.mjs>
import { writeFileSync } from "node:fs"; import { pathToFileURL } from "node:url";
const [port, script] = process.argv.slice(2);
let t; for (let i = 0; i < 50 && !t; i++) { try { t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x) => x.type === "page" && x.url.includes("vv.localhost")); } catch {} if (!t) await new Promise((r) => setTimeout(r, 200)); }
if (!t) { console.log("no window"); process.exit(1); }
const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
let n = 0; const wait = new Map(), log = [];
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { wait.get(m.id)(m); wait.delete(m.id); } else if (m.method === "Runtime.exceptionThrown") log.push("EXCEPTION " + (m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text)); else if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") log.push("console: " + m.params.args.map((a) => a.value ?? a.description).join(" ")); };
const send = (method, params = {}) => new Promise((r) => { const id = ++n; wait.set(id, r); ws.send(JSON.stringify({ id, method, params })); });
await send("Runtime.enable"); await send("Page.enable");
const js = async (x) => { const r = (await send("Runtime.evaluate", { expression: x, awaitPromise: true, returnByValue: true })).result; if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? x); return r.result.value; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ui = {
  js, sleep, log, send,
  shot: async (f) => writeFileSync(f, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64")),
  size: (width, height, s = 1) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: s, mobile: false }),
  /** Click the first visible element whose label or text matches exactly. */
  click: async (name, root = "document") => { const r = await js(`(()=>{const l=[...(${root}).querySelectorAll('button,[role=switch],[role=checkbox],[role=radio]')].filter(e=>e.offsetParent!==null||e.getClientRects().length);const e=l.find(e=>(e.getAttribute('aria-label')||e.innerText||'').trim()===${JSON.stringify(name)});if(!e)return false;e.click();return true})()`); if (!r) throw new Error("no button: " + name); await sleep(250); },
  text: (sel) => js(`document.querySelector(${JSON.stringify(sel)})?.innerText`),
  /** Things that do not fit */
  overflow: () => js(`[...document.querySelectorAll('main *, .bar *, .side *, dialog *')].filter(e=>e.scrollWidth>e.clientWidth+1&&e.clientWidth>0&&getComputedStyle(e).overflowX==='visible'&&getComputedStyle(e).display!=='inline').slice(0,8).map(e=>e.className+'|'+e.tagName+'|'+(e.innerText||'').slice(0,30)+'|'+e.scrollWidth+'>'+e.clientWidth)`),
};
try { await (await import(pathToFileURL(script))).default(ui); } catch (e) { console.log("FAILED", e.message); process.exitCode = 1; }
if (log.length) console.log(log.join("\n")); ws.close();
