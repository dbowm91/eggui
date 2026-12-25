import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    updateAppSettings: vi.fn()
  };
});

import * as api from '../../api';
import type { AppSettings, Connection } from '../../api';
import { app } from '../../app-state.svelte';
import ImageGenerationSettings from './ImageGenerationSettings.svelte';
import ReadAloudSettings from './ReadAloudSettings.svelte';

afterEach(() => cleanup());

function mediaSettings(overrides: Partial<AppSettings> = {}): AppSettings {
  return {
    web_search_enabled: true,
    memory_enabled: true,
    memory_auto_capture: true,
    memory_sensitive_auto_capture: false,
    web_search_max_tier: 'standard',
    web_search_standard_deadline_seconds: 180,
    web_search_thorough_deadline_seconds: 600,
    deep_research_deadline_seconds: 1200,
    web_search_subagent_enabled: true,
    web_search_subagent_model: '',
    web_search_subagent_max_global: 3,
    web_search_subagent_max_per_run: 2,
    image_generation_enabled: false,
    image_generation_connection_id: null,
    image_generation_model: null,
    tts_connection_id: null,
    tts_model: null,
    tts_voice: null,
    ...overrides
  } as AppSettings;
}

function connection(id: string, name: string): Connection {
  return {
    id,
    name,
    base_url: 'http://127.0.0.1:4174/v1',
    models_url: null,
    authentication_configured: false,
    send_opencode_session: false
  };
}

const updateAppSettings = vi.mocked(api.updateAppSettings);
let serverSettings: AppSettings;

beforeEach(() => {
  vi.clearAllMocks();
  app.connections = [];
  serverSettings = mediaSettings();
  app.applyAppSettings(serverSettings);
  updateAppSettings.mockImplementation(async (input) => {
    serverSettings = { ...serverSettings, ...input };
    return serverSettings;
  });
});

describe('ImageGenerationSettings', () => {
  it('defaults off and unconfigured with no hard-coded model', () => {
    app.connections = [connection('conn_1', 'Fixture provider')];
    const { getByLabelText, getByText, container } = render(ImageGenerationSettings);

    const toggle = getByLabelText('Enable image generation') as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    const model = getByLabelText('Image-generation model') as HTMLInputElement;
    expect(model.value).toBe('');
    expect(model.getAttribute('placeholder')).toBeTruthy();
    expect(getByText('Not configured', { exact: true })).toBeTruthy();
    const select = getByLabelText('Image-generation connection') as HTMLSelectElement;
    expect(select.options.length).toBe(2);
    expect(container.textContent).toContain('prompts are sent to the configured provider connection');
    expect(container.textContent).toContain('Generated images are stored as attachments');
    expect(container.textContent).toContain('Provider-returned URLs are never fetched');
  });

  it('shows disabled empty-state guidance when there are no connections', () => {
    const { getByLabelText, getByText } = render(ImageGenerationSettings);
    expect((getByLabelText('Image-generation connection') as HTMLSelectElement).disabled).toBe(true);
    expect(getByText(/No provider connections yet/)).toBeTruthy();
  });

  it('toggles, selects a connection, and saves a trimmed model through updateAppSettings', async () => {
    app.connections = [connection('conn_1', 'Fixture provider')];
    const { getByLabelText } = render(ImageGenerationSettings);

    await fireEvent.click(getByLabelText('Enable image generation'));
    await waitFor(() => expect(updateAppSettings).toHaveBeenCalledWith({ image_generation_enabled: true }));
    expect(app.imageGenerationEnabled).toBe(true);

    await fireEvent.change(getByLabelText('Image-generation connection'), { target: { value: 'conn_1' } });
    await waitFor(() => expect(updateAppSettings).toHaveBeenCalledWith({ image_generation_connection_id: 'conn_1' }));
    expect(app.imageGenerationConnectionId).toBe('conn_1');

    const model = getByLabelText('Image-generation model') as HTMLInputElement;
    await fireEvent.change(model, { target: { value: '  fixture-image-model  ' } });
    await waitFor(() => expect(updateAppSettings).toHaveBeenCalledWith({ image_generation_model: 'fixture-image-model' }));
    expect(app.imageGenerationModel).toBe('fixture-image-model');
    expect(model.value).toBe('fixture-image-model');
  });

  it('reports Configured only when enabled, connection and model are all present', () => {
    app.connections = [connection('conn_1', 'Fixture provider')];
    app.applyAppSettings(mediaSettings({
      image_generation_enabled: true,
      image_generation_connection_id: 'conn_1'
    }));
    const partial = render(ImageGenerationSettings);
    expect(partial.getByText('Not configured', { exact: true })).toBeTruthy();
    expect(partial.getByText(/Enter the image-generation model name/)).toBeTruthy();
    cleanup();

    app.applyAppSettings(mediaSettings({
      image_generation_enabled: true,
      image_generation_connection_id: 'conn_1',
      image_generation_model: 'fixture-image-model'
    }));
    const configured = render(ImageGenerationSettings);
    expect(configured.getByText('Configured', { exact: true })).toBeTruthy();
    expect(configured.getByText(/Ready: owner chats can call generate_image/)).toBeTruthy();
  });
});

describe('ReadAloudSettings', () => {
  const privacyCopy = 'text is sent to the configured provider only when you press Read aloud';

  function normalize(value: string): string {
    return value.replace(/\s+/g, ' ');
  }

  it('has no default model or voice and requires connection, model and voice for Configured', () => {
    app.connections = [connection('conn_1', 'Fixture provider')];
    app.applyAppSettings(mediaSettings({
      tts_connection_id: 'conn_1',
      tts_model: 'fixture-tts-model',
      tts_voice: null
    }));
    const view = render(ReadAloudSettings);
    const model = view.getByLabelText('Read-aloud model') as HTMLInputElement;
    const voice = view.getByLabelText('Read-aloud voice') as HTMLInputElement;
    expect(model.value).toBe('fixture-tts-model');
    expect(model.getAttribute('placeholder')).toBeTruthy();
    expect(voice.value).toBe('');
    expect(voice.getAttribute('placeholder')).toBeTruthy();
    expect(view.getByText('Not configured', { exact: true })).toBeTruthy();
    expect(view.getByText(/Enter a voice name/)).toBeTruthy();
    expect(normalize(view.container.textContent ?? '')).toContain(privacyCopy);
    expect(normalize(view.container.textContent ?? '')).toContain('Audio is transient and is not saved');
    expect(normalize(view.container.textContent ?? '')).toContain('Nothing plays automatically, including bot replies');
  });

  it('saves connection, model and voice through updateAppSettings field names', async () => {
    app.connections = [connection('conn_1', 'Fixture provider')];
    const { getByLabelText } = render(ReadAloudSettings);

    await fireEvent.change(getByLabelText('Read-aloud connection'), { target: { value: 'conn_1' } });
    await waitFor(() => expect(updateAppSettings).toHaveBeenCalledWith({ tts_connection_id: 'conn_1' }));
    expect(app.ttsConnectionId).toBe('conn_1');

    await fireEvent.change(getByLabelText('Read-aloud model'), { target: { value: '  fixture-tts-model  ' } });
    await waitFor(() => expect(updateAppSettings).toHaveBeenCalledWith({ tts_model: 'fixture-tts-model' }));
    expect(app.ttsModel).toBe('fixture-tts-model');

    await fireEvent.change(getByLabelText('Read-aloud voice'), { target: { value: '  fixture-voice  ' } });
    await waitFor(() => expect(updateAppSettings).toHaveBeenCalledWith({ tts_voice: 'fixture-voice' }));
    expect(app.ttsVoice).toBe('fixture-voice');
    expect(app.ttsConnectionId).toBe('conn_1');
    expect(app.ttsModel).toBe('fixture-tts-model');
  });

  it('shows Configured once connection, model and voice are all set', () => {
    app.connections = [connection('conn_1', 'Fixture provider')];
    app.applyAppSettings(mediaSettings({
      tts_connection_id: 'conn_1',
      tts_model: 'fixture-tts-model',
      tts_voice: 'fixture-voice'
    }));
    const view = render(ReadAloudSettings);
    expect(view.getByText('Configured', { exact: true })).toBeTruthy();
    expect(view.getByText(/Ready: Read aloud uses this connection, model and voice/)).toBeTruthy();
  });

  it('shows actionable empty-state guidance and disables the select without connections', () => {
    const { getByLabelText, getByText } = render(ReadAloudSettings);
    expect((getByLabelText('Read-aloud connection') as HTMLSelectElement).disabled).toBe(true);
    expect(getByText(/No provider connections yet/)).toBeTruthy();
    expect(getByText(/Add a connection/)).toBeTruthy();
  });
});

describe('app-state media settings', () => {
  it('maps all six media fields from AppSettings', () => {
    app.applyAppSettings(mediaSettings({
      image_generation_enabled: true,
      image_generation_connection_id: 'conn_image',
      image_generation_model: 'fixture-image',
      tts_connection_id: 'conn_tts',
      tts_model: 'fixture-tts',
      tts_voice: 'fixture-voice'
    }));
    expect(app.imageGenerationEnabled).toBe(true);
    expect(app.imageGenerationConnectionId).toBe('conn_image');
    expect(app.imageGenerationModel).toBe('fixture-image');
    expect(app.ttsConnectionId).toBe('conn_tts');
    expect(app.ttsModel).toBe('fixture-tts');
    expect(app.ttsVoice).toBe('fixture-voice');
  });

  it('sends trimmed empty values to clear a text setting', async () => {
    app.applyAppSettings(mediaSettings({ tts_voice: 'fixture-voice' }));
    await app.setTtsVoice('   ');
    expect(updateAppSettings).toHaveBeenCalledWith({ tts_voice: '' });
    expect(app.ttsVoice).toBe('');
  });

  it('falls back to off/empty values when media fields are absent', () => {
    app.applyAppSettings(mediaSettings({
      image_generation_enabled: true,
      image_generation_connection_id: 'conn_image',
      image_generation_model: 'fixture-image',
      tts_connection_id: 'conn_tts',
      tts_model: 'fixture-tts',
      tts_voice: 'fixture-voice'
    }));
    const absent = mediaSettings();
    delete absent.image_generation_enabled;
    delete absent.image_generation_connection_id;
    delete absent.image_generation_model;
    delete absent.tts_connection_id;
    delete absent.tts_model;
    delete absent.tts_voice;
    app.applyAppSettings(absent);
    expect(app.imageGenerationEnabled).toBe(false);
    expect(app.imageGenerationConnectionId).toBe('');
    expect(app.imageGenerationModel).toBe('');
    expect(app.ttsConnectionId).toBe('');
    expect(app.ttsModel).toBe('');
    expect(app.ttsVoice).toBe('');
  });
});
