/**
 * Measures the loudness of a local audio track (e.g. the microphone) with an AnalyserNode.
 * Remote tracks do not need this: `RTCRtpReceiver.getSynchronizationSources()` reports their
 * level for free.
 */
export class AudioLevelMeter {
  private readonly context: AudioContext;
  private readonly source: MediaStreamAudioSourceNode;
  private readonly analyser: AnalyserNode;
  private readonly samples: Float32Array<ArrayBuffer>;

  constructor(track: MediaStreamTrack) {
    this.context = new AudioContext();
    this.source = this.context.createMediaStreamSource(new MediaStream([track]));
    this.analyser = this.context.createAnalyser();
    this.analyser.fftSize = 512;
    this.samples = new Float32Array(this.analyser.fftSize);
    // Not connected to the destination: measuring only, nothing is played back.
    this.source.connect(this.analyser);
    if (this.context.state === "suspended") void this.context.resume().catch(() => undefined);
  }

  /** Root mean square of the latest samples: 0 is silence, 1 is full scale. */
  level(): number {
    this.analyser.getFloatTimeDomainData(this.samples);
    let sum = 0;
    for (const sample of this.samples) sum += sample * sample;
    return Math.sqrt(sum / this.samples.length);
  }

  close(): void {
    this.source.disconnect();
    void this.context.close().catch(() => undefined);
  }
}
