// Single-owner read-aloud playback controller. Audio is transient: one fetch
// per manual activation, one active owner, Blob URLs revoked on every exit.
// Nothing in this module subscribes to runs or starts playback on its own.

import { ApiRequestError, synthesizeSpeech } from './api';

export type ReadAloudStatus = 'idle' | 'loading' | 'playing' | 'error';

/** The minimal audio surface playback needs; the browser's Audio satisfies it. */
export interface ReadAloudAudio {
  play(): Promise<void>;
  pause(): void;
  addEventListener(type: 'ended' | 'error', listener: () => void): void;
  removeEventListener(type: 'ended' | 'error', listener: () => void): void;
  src: string;
}

export type ReadAloudDeps = {
  fetchSpeech: (text: string, signal: AbortSignal) => Promise<Blob>;
  createAudio: (url: string) => ReadAloudAudio;
  createObjectURL: (blob: Blob) => string;
  revokeObjectURL: (url: string) => void;
};

function defaultDeps(): ReadAloudDeps {
  return {
    fetchSpeech: (text, signal) => synthesizeSpeech(text, signal),
    createAudio: (url) => {
      const audio = new Audio(url);
      return {
        get src() { return audio.src; },
        set src(value: string) { audio.src = value; },
        play: () => audio.play(),
        pause: () => audio.pause(),
        addEventListener: (type, listener) => audio.addEventListener(type, listener),
        removeEventListener: (type, listener) => audio.removeEventListener(type, listener)
      };
    },
    createObjectURL: (blob) => URL.createObjectURL(blob),
    revokeObjectURL: (url) => URL.revokeObjectURL(url)
  };
}

const EMPTY_TEXT_ERROR = 'Nothing readable to read aloud.';
const EMPTY_AUDIO_ERROR = 'The read-aloud provider returned no audio.';
const PLAYBACK_ERROR = 'The read-aloud audio could not be played.';
const FALLBACK_ERROR = 'Read-aloud is unavailable right now. Try again.';

function speechErrorMessage(cause: unknown): string {
  if (cause instanceof ApiRequestError) {
    const message = Array.from(cause.message.trim()).slice(0, 320).join('');
    if (message) return message;
  }
  return FALLBACK_ERROR;
}

export class ReadAloudController {
  owner = $state<string | null>(null);
  status = $state<ReadAloudStatus>('idle');
  error = $state('');

  private readonly deps: ReadAloudDeps;
  private sequence = 0;
  private abort: AbortController | null = null;
  private audio: ReadAloudAudio | null = null;
  private objectUrl = '';

  constructor(deps: Partial<ReadAloudDeps> = {}) {
    this.deps = { ...defaultDeps(), ...deps };
  }

  get active(): boolean {
    return this.status === 'loading' || this.status === 'playing';
  }

  isActive(owner: string): boolean {
    return this.owner === owner && this.active;
  }

  isLoading(owner: string): boolean {
    return this.owner === owner && this.status === 'loading';
  }

  errorFor(owner: string): string {
    return this.owner === owner && this.status === 'error' ? this.error : '';
  }

  /** Toggle the same owner or replace whatever owner is active. */
  async toggle(owner: string, text: string): Promise<void> {
    if (this.isActive(owner)) {
      this.stop();
      return;
    }
    await this.play(owner, text);
  }

  async play(owner: string, text: string): Promise<void> {
    if (this.isActive(owner)) {
      this.stop();
      return;
    }
    this.stop();
    const sequence = ++this.sequence;
    this.owner = owner;
    const clean = typeof text === 'string' ? text.trim() : '';
    if (!clean) {
      this.status = 'error';
      this.error = EMPTY_TEXT_ERROR;
      return;
    }
    this.status = 'loading';
    this.error = '';
    const abort = new AbortController();
    this.abort = abort;
    try {
      const blob = await this.deps.fetchSpeech(clean, abort.signal);
      if (sequence !== this.sequence || abort.signal.aborted) return;
      if (!blob || blob.size === 0) {
        this.abort = null;
        this.status = 'error';
        this.error = EMPTY_AUDIO_ERROR;
        return;
      }
      const url = this.deps.createObjectURL(blob);
      this.objectUrl = url;
      if (sequence !== this.sequence || abort.signal.aborted) {
        this.releaseAudio();
        return;
      }
      const audio = this.deps.createAudio(url);
      this.audio = audio;
      audio.addEventListener('ended', this.onEnded);
      audio.addEventListener('error', this.onAudioError);
      try {
        await audio.play();
      } catch {
        if (sequence !== this.sequence) return;
        this.releaseAudio();
        this.abort = null;
        this.status = 'error';
        this.error = PLAYBACK_ERROR;
        return;
      }
      if (sequence !== this.sequence || !this.audio) return;
      this.status = 'playing';
    } catch (cause) {
      if (sequence !== this.sequence || abort.signal.aborted) return;
      this.releaseAudio();
      this.abort = null;
      this.status = 'error';
      this.error = speechErrorMessage(cause);
    }
  }

  /** Stop whichever owner is active and release its request and Blob URL. */
  stop(): void {
    this.sequence += 1;
    const abort = this.abort;
    this.abort = null;
    if (abort) abort.abort();
    this.releaseAudio();
    this.owner = null;
    this.status = 'idle';
    this.error = '';
  }

  /** Stop only when the given owner is the active one (navigation/unmount). */
  stopOwner(owner: string): void {
    if (this.owner === owner) this.stop();
  }

  private releaseAudio(): void {
    const audio = this.audio;
    this.audio = null;
    if (audio) {
      audio.removeEventListener('ended', this.onEnded);
      audio.removeEventListener('error', this.onAudioError);
      try {
        audio.pause();
      } catch {
        // A stopped or detached audio element is already silent.
      }
    }
    const url = this.objectUrl;
    this.objectUrl = '';
    if (url) this.deps.revokeObjectURL(url);
  }

  private readonly onEnded = (): void => {
    this.releaseAudio();
    this.abort = null;
    this.owner = null;
    this.status = 'idle';
    this.error = '';
  };

  private readonly onAudioError = (): void => {
    this.releaseAudio();
    this.abort = null;
    this.status = 'error';
    this.error = PLAYBACK_ERROR;
  };
}

export function createReadAloudController(deps: Partial<ReadAloudDeps> = {}): ReadAloudController {
  return new ReadAloudController(deps);
}

export const readAloud = createReadAloudController();
