/** Everything the voice editor can change */
export type Params = {
  pitch: number; formant: number; targetHz: number; intonation: number; pitchSnap: number; breath: number; roughness: number; tremor: number;
  layer1: number; layer1Pitch: number; layer1Formant: number; layer2: number; layer2Pitch: number; layer2Formant: number;
  robot: number; robotHz: number; ring: number; ringHz: number;
  bass: number; warmth: number; tone: number; brightness: number; treble: number; resonance: number; resonanceHz: number; eq: number[];
  compression: number; deEss: number; distortion: number; radio: number; radioNoise: number; squelch: boolean;
  kid: number; kidHz: number; kidSize: number; kidLively: number; kidBoyish: number;
  feminine: number; feminineHz: number; feminineSize: number; feminineMelody: number; feminineSoft: number; feminineChest: number;
  whisper: number; tremorHz: number; nasal: number; crush: number; crushRate: number; wobble: number; wobbleHz: number; wah: number; wahHz: number;
  flanger: number; underwater: number; dropout: number; stutter: number; stutterMs: number; echoRepeats: number;
  chorus: number; echo: number; echoMs: number; reverb: number; reverbSize: number; intensity: number; output: number;
};
export type Saved = { id: number; name: string; params: Params };
export type Audio = {
  input: string; virtualOut: string; monitor: string; micVolume: number; outputVolume: number; monitorVolume: number; monitorVoice: boolean;
  gate: boolean; gateDb: number; noiseReduction: number; clarity: boolean; echoCancel: boolean; muted: boolean; pushToTalk: boolean;
  /** Whether the voice of the editor is used */
  voiceOn: boolean; voice: Params;
  soundVolume: number; soundMonitorVolume: number; soundsToMic: boolean; latency: "low" | "balanced" | "safe";
};
export type Sources = { mic: boolean; voice: boolean; sounds: boolean; system: boolean };
export type Format = "wav" | "flac" | "mp3" | "m4a";
export type Replay = { on: boolean; seconds: number; sources: Sources; format: Format };
export type RecordCfg = { sources: Sources; format: Format; kbps: number; folder: string; pattern: string; clip: Sources };
export type Combo = { mods: number; vk: number };
export type Sound = { id: number; name: string; file: string; category: string; volume: number; level: number; looped: boolean; favourite: boolean; seconds: number; peaks: number[]; plays: number };
export type Board = { id: number; name: string; categories: string[]; sounds: Sound[] };
export type Boards = { active: number; boards: Board[] };
export type Take = { id: number; path: string; name: string; kind: string; seconds: number; created: number; bytes: number; peaks: number[] };
export type Device = { id: string; name: string; adapter: string; isDefault: boolean; isVirtual: boolean };
export type Port = { health: "off" | "ok" | "missing" | "error"; name: string; id: string; message: string };
export type Status = { mic: Port; cable: Port; micName: string; driver: string; monitor: Port; devices: { inputs: Device[]; outputs: Device[] } };
export type AppPrefs = { closeToTray: boolean; startHidden: boolean; lowPower: boolean; popups: boolean; setupDone: boolean; background: string; text: string; accent: string; zoom: number };
export type Theme = { id: string; name: string; bg: string; surface: string; text: string; accent: string; button: string };
export type UiPrefs = { theme: string; mode: "dark" | "light"; accent: string; custom: Theme[]; motion: "full" | "less" | "none"; sidebar: "full" | "slim"; pads: "large" | "compact"; soundMode: "restart" | "overlap" | "toggle" };
export type Meters = {
  in: number; heard: number; voice: number; out: number; sounds: number; reduction: number; load: number; loadMax: number; gate: boolean; talking: boolean;
  clipped: number; delay: number; underruns: number; replay: number; rec: number; recording: boolean; clip: boolean; paused: boolean; playing: [number, number, boolean][];
};
