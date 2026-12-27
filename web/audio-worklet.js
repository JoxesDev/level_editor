// The browser's version of `Renderer` in crates/editor_audio/src/engine.rs.
// Both must mix, loop and click the same way.
const CLICK_SECONDS = 0.04;
const REPORT_SECONDS = 0.02;

class Renderer extends AudioWorkletProcessor {
  constructor() {
    super();
    this.stems = new Map();
    this.mix = [];
    this.clickGain = 0;
    this.speed = 1;
    this.loopStart = 0;
    this.loopEnd = 0;
    this.clicks = new Float64Array(0);
    this.accents = new Uint8Array(0);
    this.nextClick = 0;
    this.clickAge = -1;
    this.clickAccent = false;
    this.playing = false;
    this.position = 0;
    this.anchor = 0;
    this.epoch = 0;
    this.wrapped = false;
    this.reported = -1;
    this.port.onmessage = ({ data }) => this.receive(data);
  }

  receive(message) {
    switch (message.type) {
      case "stem": {
        const { samples, channels, rate } = message;
        const frames = samples.length / channels;
        this.stems.set(message.id, { samples, channels, rate, frames });
        this.connectMix();
        break;
      }
      case "release":
        this.stems.delete(message.id);
        this.connectMix();
        break;
      case "mix":
        this.wanted = message.stems;
        this.clickGain = message.clickGain;
        this.speed = message.speed;
        this.loopStart = message.loopStart;
        this.loopEnd = message.loopEnd;
        this.connectMix();
        break;
      case "clicks":
        this.clicks = message.seconds;
        this.accents = message.accents;
        this.findNextClick();
        break;
      case "transport":
        this.playing = message.playing;
        this.position = message.position;
        this.anchor = message.position;
        this.epoch = message.epoch;
        this.wrapped = false;
        this.clickAge = -1;
        this.reported = -1;
        this.findNextClick();
        break;
    }
  }

  connectMix() {
    const mix = [];
    const wanted = this.wanted ?? [];
    for (let index = 0; index < wanted.length; index += 2) {
      const stem = this.stems.get(wanted[index]);
      if (stem && wanted[index + 1] > 0) mix.push({ ...stem, gain: wanted[index + 1] });
    }
    this.mix = mix;
  }

  findNextClick() {
    let low = 0;
    let high = this.clicks.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (this.clicks[middle] < this.position) low = middle + 1;
      else high = middle;
    }
    this.nextClick = low;
  }

  wrap(step) {
    if (this.loopEnd <= this.loopStart || this.position < this.loopEnd) return;
    const overshoot = this.position - this.loopEnd;
    // Keep the sub-sample remainder so repeated loops do not drift.
    this.position = this.loopStart + (overshoot < step ? overshoot : 0);
    this.wrapped = true;
    this.findNextClick();
  }

  clickSample() {
    while (
      this.nextClick < this.clicks.length &&
      this.clicks[this.nextClick] <= this.position
    ) {
      this.clickAge = 0;
      this.clickAccent = this.accents[this.nextClick] !== 0;
      this.nextClick += 1;
    }
    if (this.clickAge < 0) return 0;
    const age = this.clickAge;
    if (age >= CLICK_SECONDS) {
      this.clickAge = -1;
      return 0;
    }
    this.clickAge = age + 1 / sampleRate;
    const frequency = this.clickAccent ? 1320 : 880;
    const envelope = 1 - age / CLICK_SECONDS;
    return Math.sin(age * frequency * 2 * Math.PI) * envelope * this.clickGain;
  }

  process(_inputs, [output]) {
    if (!this.playing) return true;
    const left = output[0];
    const right = output[1];
    const step = this.speed / sampleRate;
    this.wrap(step);
    const start = this.position;
    for (let frame = 0; frame < left.length; frame += 1) {
      this.wrap(step);
      let l = 0;
      let r = 0;
      for (let index = 0; index < this.mix.length; index += 1) {
        const { samples, channels, rate, frames, gain } = this.mix[index];
        const exact = this.position * rate;
        if (exact < 0 || exact >= frames) continue;
        const first = Math.floor(exact);
        const part = exact - first;
        const a = first * channels;
        const b = first + 1 < frames ? a + channels : -1;
        const scale = gain / 32768;
        const l1 = b < 0 ? 0 : samples[b];
        l += (samples[a] + (l1 - samples[a]) * part) * scale;
        const r0 = samples[a + channels - 1];
        const r1 = b < 0 ? 0 : samples[b + channels - 1];
        r += (r0 + (r1 - r0) * part) * scale;
      }
      const click = this.clickSample();
      l = Math.min(1, Math.max(-1, l + click));
      r = Math.min(1, Math.max(-1, r + click));
      if (right) {
        left[frame] = l;
        right[frame] = r;
      } else {
        left[frame] = (l + r) / 2;
      }
      this.position += step;
    }
    if (this.reported < 0 || currentTime - this.reported >= REPORT_SECONDS) {
      this.reported = currentTime;
      this.port.postMessage({
        epoch: this.epoch,
        anchor: this.anchor,
        start,
        time: currentTime,
        speed: this.speed,
        loopStart: this.loopStart,
        loopEnd: this.loopEnd,
        wrapped: this.wrapped,
      });
    }
    return true;
  }
}

registerProcessor("editor-renderer", Renderer);
