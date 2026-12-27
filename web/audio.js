// Owns the audio context: starting it, surviving interruptions and telling
// the editor when each rendered block reaches the speaker.
const SAMPLES = 41;

/**
 * Seconds between the audio clock and the page clock at the speaker. Every
 * reading is noisy, so the middle one of the recent readings is used.
 */
export class ClockOffset {
  #recent = [];

  add(offset) {
    const current = this.value();
    // The audio clock stopped meanwhile, for example during a call.
    if (current !== undefined && Math.abs(offset - current) > 0.08) this.#recent = [];
    this.#recent.push(offset);
    if (this.#recent.length > SAMPLES) this.#recent.shift();
  }

  value() {
    const sorted = [...this.#recent].sort((a, b) => a - b);
    return sorted[sorted.length >> 1];
  }

  reset() {
    this.#recent = [];
  }
}

/** Offset from one reading of the context, both clocks in seconds. */
export function readOffset(context, now) {
  const latency = context.outputLatency || context.baseLatency || 0;
  const estimate = now - context.currentTime + latency;
  const stamp = context.getOutputTimestamp?.();
  if (stamp?.contextTime > 0 && stamp.performanceTime > 0) {
    const exact = stamp.performanceTime / 1000 - stamp.contextTime;
    // Some versions report zeros or another clock.
    if (Math.abs(exact - estimate) < 0.5) return exact;
  }
  return estimate;
}

let context;
let node;
let waiting = [];
let report;
const offset = new ClockOffset();

function send(message, transfer = []) {
  if (node) node.port.postMessage(message, transfer);
  else waiting.push([message, transfer]);
}

/** Only works inside a tap, so it is tried on each of them. */
export function wake() {
  if (context && context.state !== "running") context.resume().catch(() => {});
}

export function open() {
  if (context) return true;
  const Context = globalThis.AudioContext ?? globalThis.webkitAudioContext;
  if (!Context || !globalThis.AudioWorkletNode) return false;
  // Music editing should be heard with the ring switch on silent.
  if (navigator.audioSession) navigator.audioSession.type = "playback";
  context = new Context({ latencyHint: "interactive" });
  context.onstatechange = () => offset.reset();
  context.audioWorklet
    .addModule(new URL("audio-worklet.js", import.meta.url))
    .then(() => {
      node = new AudioWorkletNode(context, "editor-renderer", {
        numberOfInputs: 0,
        outputChannelCount: [2],
      });
      node.port.onmessage = ({ data }) => {
        report = data;
        offset.add(readOffset(context, performance.now() / 1000));
      };
      node.connect(context.destination);
      waiting.forEach(([message, transfer]) => node.port.postMessage(message, transfer));
      waiting = [];
    })
    .catch((error) => console.error("audio", error));
  wake();
  return true;
}

export function stem(id, samples, channels, rate) {
  send({ type: "stem", id, samples, channels, rate }, [samples.buffer]);
}

export function release(id) {
  send({ type: "release", id });
}

export function mix(stems, clickGain, speed, loopStart, loopEnd) {
  send({ type: "mix", stems, clickGain, speed, loopStart, loopEnd });
}

export function clicks(seconds, accents) {
  send({ type: "clicks", seconds, accents });
}

export function transport(playing, position, epoch) {
  if (playing) wake();
  send({ type: "transport", playing, position, epoch });
}

export function clock() {
  const shift = offset.value();
  if (!report || shift === undefined) return undefined;
  const delay = report.time + shift - performance.now() / 1000;
  return Float64Array.of(
    report.epoch,
    report.anchor,
    report.start,
    delay,
    report.speed,
    report.loopStart,
    report.loopEnd,
    report.wrapped ? 1 : 0,
  );
}
