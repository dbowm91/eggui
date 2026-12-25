import { describe, expect, it, vi } from 'vitest';
import { ApiRequestError } from './api';
import {
  createReadAloudController,
  type ReadAloudAudio,
  type ReadAloudDeps
} from './read-aloud.svelte';

function audioBlob(size = 8): Blob {
  return new Blob([new Uint8Array(size)], { type: 'audio/wav' });
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

class FakeAudio implements ReadAloudAudio {
  src: string;
  playCalls = 0;
  pauseCalls = 0;
  playResult: Promise<void> = Promise.resolve();
  private listeners = new Map<string, Set<() => void>>();

  constructor(url: string) {
    this.src = url;
  }

  play(): Promise<void> {
    this.playCalls += 1;
    return this.playResult;
  }

  pause(): void {
    this.pauseCalls += 1;
  }

  addEventListener(type: 'ended' | 'error', listener: () => void): void {
    const set = this.listeners.get(type) ?? new Set();
    set.add(listener);
    this.listeners.set(type, set);
  }

  removeEventListener(type: 'ended' | 'error', listener: () => void): void {
    this.listeners.get(type)?.delete(listener);
  }

  emit(type: 'ended' | 'error'): void {
    for (const listener of [...(this.listeners.get(type) ?? [])]) listener();
  }

  listenerCount(type: 'ended' | 'error'): number {
    return this.listeners.get(type)?.size ?? 0;
  }
}

function setup(overrides: Partial<ReadAloudDeps> = {}) {
  const fetchSpeech = overrides.fetchSpeech
    ?? vi.fn(async (_text: string, _signal: AbortSignal) => audioBlob());
  let urlCount = 0;
  const createObjectURL = overrides.createObjectURL
    ?? vi.fn((_blob: Blob) => `blob:read-aloud-${++urlCount}`);
  const revokeObjectURL = overrides.revokeObjectURL ?? vi.fn();
  const audios: FakeAudio[] = [];
  const createAudio = overrides.createAudio ?? vi.fn((url: string) => {
    const audio = new FakeAudio(url);
    audios.push(audio);
    return audio;
  });
  const controller = createReadAloudController({
    fetchSpeech,
    createAudio,
    createObjectURL,
    revokeObjectURL
  });
  return { controller, fetchSpeech, createAudio, createObjectURL, revokeObjectURL, audios };
}

describe('ReadAloudController', () => {
  it('does not fetch or play anything until manually activated', async () => {
    const { controller, fetchSpeech, createAudio, createObjectURL } = setup();
    await Promise.resolve();
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(fetchSpeech).not.toHaveBeenCalled();
    expect(createObjectURL).not.toHaveBeenCalled();
    expect(createAudio).not.toHaveBeenCalled();
    expect(controller.owner).toBeNull();
    expect(controller.status).toBe('idle');
    expect(controller.error).toBe('');
  });

  it('loads, plays, and toggles the same owner off, then retriggers', async () => {
    const pending = deferred<Blob>();
    const { controller, fetchSpeech, revokeObjectURL, audios } = setup({
      fetchSpeech: vi.fn(() => pending.promise)
    });

    const first = controller.play('message:1', '  Hello there.  ');
    expect(controller.owner).toBe('message:1');
    expect(controller.status).toBe('loading');
    expect(controller.isActive('message:1')).toBe(true);
    expect(fetchSpeech).toHaveBeenCalledWith('Hello there.', expect.any(AbortSignal));

    pending.resolve(audioBlob());
    await first;
    expect(controller.status).toBe('playing');
    expect(controller.isActive('message:1')).toBe(true);
    expect(audios).toHaveLength(1);
    expect(audios[0].src).toBe('blob:read-aloud-1');
    expect(audios[0].playCalls).toBe(1);

    await controller.toggle('message:1', 'Hello there.');
    expect(controller.owner).toBeNull();
    expect(controller.status).toBe('idle');
    expect(audios[0].pauseCalls).toBe(1);
    expect(revokeObjectURL).toHaveBeenCalledTimes(1);
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:read-aloud-1');

    await controller.play('message:1', 'Hello again.');
    expect(controller.status).toBe('playing');
    expect(fetchSpeech).toHaveBeenCalledTimes(2);
    expect(audios).toHaveLength(2);
  });

  it('aborts an in-flight fetch and replaces the owner when a different owner starts', async () => {
    let firstSignal: AbortSignal | undefined;
    const firstPending = deferred<Blob>();
    const { controller, createAudio, createObjectURL } = setup({
      fetchSpeech: vi.fn((text: string, signal: AbortSignal) => {
        if (text === 'first') {
          firstSignal = signal;
          return firstPending.promise;
        }
        return Promise.resolve(audioBlob());
      })
    });

    const first = controller.play('message:1', 'first');
    expect(firstSignal?.aborted).toBe(false);

    await controller.play('message:2', 'second');
    expect(firstSignal?.aborted).toBe(true);
    expect(controller.owner).toBe('message:2');
    expect(controller.status).toBe('playing');
    expect(createAudio).toHaveBeenCalledTimes(1);
    expect(createObjectURL).toHaveBeenCalledTimes(1);

    firstPending.resolve(audioBlob());
    await first;
    expect(controller.owner).toBe('message:2');
    expect(controller.status).toBe('playing');
    expect(createAudio).toHaveBeenCalledTimes(1);
  });

  it('stops and revokes the previous owner before starting a different one', async () => {
    const { controller, revokeObjectURL, audios } = setup();
    await controller.play('message:1', 'first');
    expect(audios).toHaveLength(1);

    await controller.play('page:2', 'second');
    expect(audios[0].pauseCalls).toBe(1);
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:read-aloud-1');
    expect(controller.owner).toBe('page:2');
    expect(controller.status).toBe('playing');
    expect(audios).toHaveLength(2);
  });

  it('stop aborts an in-flight fetch and ignores a stale result', async () => {
    let signal: AbortSignal | undefined;
    const pending = deferred<Blob>();
    const { controller, createObjectURL, createAudio, revokeObjectURL } = setup({
      fetchSpeech: vi.fn((_text: string, next: AbortSignal) => {
        signal = next;
        return pending.promise;
      })
    });

    const playing = controller.play('message:1', 'pending');
    controller.stop();
    expect(signal?.aborted).toBe(true);
    expect(controller.owner).toBeNull();
    expect(controller.status).toBe('idle');

    pending.resolve(audioBlob());
    await playing;
    expect(controller.status).toBe('idle');
    expect(createObjectURL).not.toHaveBeenCalled();
    expect(createAudio).not.toHaveBeenCalled();
    expect(revokeObjectURL).not.toHaveBeenCalled();
  });

  it('revokes the Blob URL and resets on natural end', async () => {
    const { controller, revokeObjectURL, audios } = setup();
    await controller.play('message:1', 'Hello');
    const audio = audios[0];

    audio.emit('ended');
    expect(controller.owner).toBeNull();
    expect(controller.status).toBe('idle');
    expect(controller.error).toBe('');
    expect(audio.pauseCalls).toBe(1);
    expect(audio.listenerCount('ended')).toBe(0);
    expect(audio.listenerCount('error')).toBe(0);
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:read-aloud-1');
  });

  it('maps an audio error event to a safe inline error and revokes the URL', async () => {
    const { controller, revokeObjectURL, audios } = setup();
    await controller.play('message:1', 'Hello');

    audios[0].emit('error');
    expect(controller.status).toBe('error');
    expect(controller.owner).toBe('message:1');
    expect(controller.error).toBe('The read-aloud audio could not be played.');
    expect(controller.errorFor('message:1')).toBe('The read-aloud audio could not be played.');
    expect(controller.errorFor('message:2')).toBe('');
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:read-aloud-1');
  });

  it('maps a rejected play() promise to a safe error and revokes the URL', async () => {
    const { controller, revokeObjectURL, audios } = setup({
      createAudio: vi.fn((url: string) => {
        const audio = new FakeAudio(url);
        audio.playResult = Promise.reject(new Error('autoplay blocked'));
        audios.push(audio);
        return audio;
      })
    });
    await controller.play('message:1', 'Hello');
    expect(controller.status).toBe('error');
    expect(controller.error).toBe('The read-aloud audio could not be played.');
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:read-aloud-1');
    expect(audios[0].pauseCalls).toBe(1);
  });

  it('surfaces server JSON error messages with their safe text', async () => {
    const serverMessage = 'Read-aloud is not configured. Choose a connection and model in Settings → General.';
    const { controller, createObjectURL } = setup({
      fetchSpeech: vi.fn(async () => {
        throw new ApiRequestError(409, 'tts_not_configured', serverMessage);
      })
    });
    await controller.play('message:1', 'Hello');
    expect(controller.status).toBe('error');
    expect(controller.owner).toBe('message:1');
    expect(controller.error).toBe(serverMessage);
    expect(controller.errorFor('message:1')).toBe(serverMessage);
    expect(createObjectURL).not.toHaveBeenCalled();
  });

  it('uses a safe fallback when the failure is not a server JSON error', async () => {
    const { controller } = setup({
      fetchSpeech: vi.fn(async () => {
        throw new TypeError('Failed to fetch internal detail');
      })
    });
    await controller.play('message:1', 'Hello');
    expect(controller.status).toBe('error');
    expect(controller.error).toBe('Read-aloud is unavailable right now. Try again.');
    expect(controller.error).not.toContain('internal detail');
  });

  it('returns a safe error for empty text without calling the provider', async () => {
    const { controller, fetchSpeech } = setup();
    await controller.play('message:1', '   ');
    expect(fetchSpeech).not.toHaveBeenCalled();
    expect(controller.status).toBe('error');
    expect(controller.owner).toBe('message:1');
    expect(controller.error).toBe('Nothing readable to read aloud.');
  });

  it('returns a safe error when the provider sends an empty blob', async () => {
    const { controller, createObjectURL } = setup({
      fetchSpeech: vi.fn(async () => audioBlob(0))
    });
    await controller.play('page:1', 'Hello');
    expect(controller.status).toBe('error');
    expect(controller.error).toBe('The read-aloud provider returned no audio.');
    expect(createObjectURL).not.toHaveBeenCalled();
  });

  it('stopOwner only stops the matching owner', async () => {
    const { controller } = setup();
    await controller.play('message:1', 'Hello');
    controller.stopOwner('message:2');
    expect(controller.owner).toBe('message:1');
    expect(controller.status).toBe('playing');
    controller.stopOwner('message:1');
    expect(controller.owner).toBeNull();
    expect(controller.status).toBe('idle');
  });
});
