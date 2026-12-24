import { useEffect, useState } from "preact/hooks";
import { Check as Tick } from "lucide-preact";
import { Dialog, Meter, Select } from "../controls";
import { ask, on } from "../api";
import { audio, info, run, setAudio, setPrefs, setup, status } from "../state";

const STEPS: Record<string, string> = { download: "Downloading…", verify: "Checking the signature…", install: "Waiting for the VB-CABLE installer…", finish: "Finishing…" };
export function Setup() {
  const s = status.value, a = audio.value, ok = s.cable.health === "ok";
  const [step, setStep] = useState(0);
  const [busy, setBusy] = useState(""), [err, setErr] = useState("");
  useEffect(() => on("driver", (t) => setBusy(STEPS[t] ?? t)), []);
  const done = () => { setPrefs({ setupDone: true }); setup.value = false; };
  const install = async () => {
    setErr(""); setBusy("Starting…");
    try {
      const r = await ask<string>("driver.install");
      if (r === "restart") setErr("The driver is installed. Restart Windows once so the microphone appears.");
      if (r === "declined") setErr("The installation was cancelled, so there is no virtual microphone yet.");
    } catch (e: any) { setErr(e.message); }
    setBusy("");
  };
  const steps = ["Microphone", "Virtual microphone"];
  return (
    <Dialog wide title="Set up Vanta Voice" onClose={done}>
      <ol class="steps">{steps.map((n, i) => <li key={n} class={i === step ? "on" : i < step ? "done" : ""}>{i < step ? <Tick size={13} /> : <span class="num">{i + 1}</span>}{n}</li>)}</ol>
      {step === 0 && <div class="setup-body"><p>Pick the microphone you speak into, then say something. The bar should move.</p>
        <Select wide label="Microphone" value={a.input} options={[{ value: "", label: "Windows default microphone" }, ...s.devices.inputs.filter((d) => !d.isVirtual).map((d) => ({ value: d.id, label: d.name }))]} onChange={(input) => setAudio({ input })} />
        <Meter of={(m) => m.in} />
        {s.mic.health !== "ok" && <><p class="bad">{s.mic.message}</p><button class="link" onClick={() => run("open.url", { url: "ms-settings:privacy-microphone" })}>Open Windows microphone privacy settings</button></>}
      </div>}
      {step === 1 && <div class="setup-body">
        {ok ? <><p class="good">The virtual microphone is ready.</p><p>In Discord, Roblox, Minecraft voice chat or any other app, choose this as the microphone:</p><p class="micname">{s.micName}</p></>
          : <><p>Other apps can only see a new microphone if Windows has a driver for it. Vanta Voice uses VB-CABLE, a free signed driver by VB-Audio.</p>
            <p class="soft">It is downloaded from vb-audio.com and its signature is checked. Windows asks for permission, then you press Install Driver. Your default speakers and microphone are kept.</p>
            <div class="btns"><button class="btn main" disabled={!!busy} onClick={install}>{busy || "Install VB-CABLE"}</button><button class="link" onClick={() => run("open.url", { url: info.value.driverPage })}>About VB-CABLE</button></div></>}
      </div>}
      {err && <p class="bad">{err}</p>}
      <footer><button class="btn" onClick={() => (step ? setStep(step - 1) : done())} disabled={!!busy}>{step ? "Back" : "Skip setup"}</button>
        <button class="btn main" disabled={!!busy} onClick={() => (step < 1 ? setStep(1) : done())}>{step < 1 ? "Continue" : ok ? "Finish" : "Finish without it"}</button></footer>
    </Dialog>
  );
}
