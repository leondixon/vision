import { getApiBase } from './api';

export interface ExtractedTeachStep {
  instruction: string;
  requires_approval: boolean;
  approval_reason?: string | null;
  accessibility_target?: string | null;
}

export interface AnalyzeTeachMediaReq {
  filename: string;
  mime_type: string;
  base64_data: string;
  hint?: string | null;
  api_key?: string | null;
  model?: string | null;
  enforce_accessibility?: boolean;
}

export interface AnalyzeTeachMediaResponse {
  name: string;
  description: string;
  steps: ExtractedTeachStep[];
  suggested_schedule_label?: string | null;
  suggested_interval_minutes?: number | null;
  enforce_accessibility: boolean;
  model_used: string;
  summary: string;
}

export type TeachRecordingMode = 'screen' | 'audio';

export interface RecordedMediaResult {
  blob: Blob;
  filename: string;
  mimeType: string;
  durationSeconds: number;
  mode: TeachRecordingMode;
}

export interface TeachRecorderController {
  mode: TeachRecordingMode;
  micIncluded: boolean;
  stop: () => Promise<RecordedMediaResult>;
  cancel: () => void;
}

export const SUPPORTED_MEDIA_ACCEPT =
  'video/mp4,video/quicktime,video/webm,audio/mp4,audio/x-m4a,audio/mpeg,audio/wav,audio/ogg,.mp4,.mov,.webm,.m4a,.mp3,.wav,.ogg';

export const MAX_TEACH_MEDIA_BYTES = 100 * 1024 * 1024; // 100 MB

export const ACCESSIBILITY_FIRST_DIRECTIVE =
  'Accessibility-First UI Rule: Prefer semantic accessibility tree roles/labels, ARIA attributes, macOS Accessibility API, or Playwright getByRole/getByLabel; avoid raw x/y pixel clicking; pause for approval if a target lacks accessible labels.';

const MIME_MAP: Record<string, string> = {
  'video/mp4': 'video/mp4',
  'video/quicktime': 'video/quicktime',
  'video/webm': 'video/webm',
  'audio/webm': 'audio/webm',
  'audio/mp4': 'audio/mp4',
  'audio/x-m4a': 'audio/mp4',
  'audio/m4a': 'audio/mp4',
  'audio/mpeg': 'audio/mpeg',
  'audio/mp3': 'audio/mpeg',
  'audio/wav': 'audio/wav',
  'audio/x-wav': 'audio/wav',
  'audio/wave': 'audio/wav',
  'audio/ogg': 'audio/ogg',
  'video/ogg': 'video/ogg'
};

const EXT_TO_MIME: Record<string, string> = {
  mp4: 'video/mp4',
  mov: 'video/quicktime',
  webm: 'video/webm',
  m4a: 'audio/mp4',
  mp3: 'audio/mpeg',
  wav: 'audio/wav',
  ogg: 'audio/ogg'
};

export function validateTeachMediaFile(file: {
  name: string;
  type: string;
  size: number;
}): { ok: true; mimeType: string } | { ok: false; error: string } {
  if (!file || file.size <= 0) {
    return { ok: false, error: 'Selected media file is empty.' };
  }
  if (file.size > MAX_TEACH_MEDIA_BYTES) {
    return {
      ok: false,
      error: `File is too large (${formatMediaSize(file.size)}). Maximum supported size is ${formatMediaSize(MAX_TEACH_MEDIA_BYTES)}.`
    };
  }

  const baseMime = (file.type || '').split(';')[0].trim().toLowerCase();
  if (baseMime && MIME_MAP[baseMime]) {
    return { ok: true, mimeType: MIME_MAP[baseMime] };
  }

  const ext = (file.name.split('.').pop() || '').trim().toLowerCase();
  if (ext && EXT_TO_MIME[ext]) {
    return { ok: true, mimeType: EXT_TO_MIME[ext] };
  }

  return {
    ok: false,
    error: `Unsupported file format${file.name ? ` (${file.name})` : ''}. Supported formats: .mp4, .mov, .webm, .m4a, .mp3, .wav, .ogg.`
  };
}

export function isVideoMime(mimeType: string): boolean {
  return mimeType.toLowerCase().startsWith('video/');
}

export function formatMediaSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function formatDuration(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const mins = Math.floor(safe / 60);
  const secs = safe % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

export function blobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error('Failed to read media data.'));
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : '';
      const commaIdx = result.indexOf(',');
      if (commaIdx === -1) {
        reject(new Error('Failed to encode media file as base64.'));
        return;
      }
      resolve(result.slice(commaIdx + 1));
    };
    reader.readAsDataURL(blob);
  });
}

/**
 * Serialize editable steps (including per-step approval checkpoints, semantic targets,
 * and optional accessibility-first directive) into string instructions for `/api/bots/{id}/teach`.
 */
export function formatTeachStepsForSubmission(
  steps: ExtractedTeachStep[],
  enforceAccessibility: boolean
): string[] {
  const formatted: string[] = [];

  for (const step of steps) {
    const instruction = step.instruction.trim();
    if (!instruction) continue;

    let line = instruction;
    const target = step.accessibility_target?.trim();
    if (target && !line.includes(target)) {
      line = `${line} [Target: ${target}]`;
    }

    if (step.requires_approval) {
      const reason = step.approval_reason?.trim();
      const marker = reason ? `[APPROVAL REQUIRED: ${reason}]` : '[APPROVAL REQUIRED]';
      if (!line.includes('[APPROVAL REQUIRED')) {
        line = `${marker} ${line}`;
      }
    }

    formatted.push(line);
  }

  if (enforceAccessibility) {
    const alreadyPresent = formatted.some((s) =>
      s.toLowerCase().includes('accessibility-first ui rule')
    );
    if (!alreadyPresent) {
      formatted.push(ACCESSIBILITY_FIRST_DIRECTIVE);
    }
  }

  return formatted;
}

export function isMissingGeminiKeyError(message: string): boolean {
  const lower = message.toLowerCase();
  return (
    lower.includes('gemini_api_key') ||
    lower.includes('gemini api key is not configured') ||
    (lower.includes('api key') &&
      (lower.includes('not configured') ||
        lower.includes('missing') ||
        lower.includes('not valid') ||
        lower.includes('authentication failed')))
  );
}

function pickSupportedRecorderMime(candidates: string[]): string {
  if (typeof MediaRecorder === 'undefined' || typeof MediaRecorder.isTypeSupported !== 'function') {
    return candidates[0] || 'video/webm';
  }
  for (const mime of candidates) {
    if (MediaRecorder.isTypeSupported(mime)) {
      return mime;
    }
  }
  return '';
}

function describeMediaError(err: unknown, mode: TeachRecordingMode): string {
  const e = err as { name?: string; message?: string } | null;
  const name = e?.name || '';
  if (name === 'NotAllowedError' || name === 'PermissionDeniedError') {
    return mode === 'screen'
      ? 'Screen recording permission was denied or cancelled. Allow screen capture in system/browser settings and try again.'
      : 'Microphone permission was denied. Allow microphone access in system/browser settings and try again.';
  }
  if (name === 'NotFoundError' || name === 'DevicesNotFoundError') {
    return mode === 'screen'
      ? 'No display capture source was found.'
      : 'No microphone was found on this device.';
  }
  if (name === 'NotSupportedError') {
    return `In-app ${mode} recording is not supported in this runtime. You can still upload a recorded file.`;
  }
  return e?.message || `Unable to start ${mode} recording.`;
}

function buildRecorderController(params: {
  mode: TeachRecordingMode;
  stream: MediaStream;
  cleanupStreams: MediaStream[];
  audioCtx?: AudioContext | null;
  micIncluded: boolean;
  preferredMimes: string[];
  defaultMime: string;
  onDuration?: (seconds: number) => void;
  onAutoStop?: (result: RecordedMediaResult) => void;
  onError?: (err: string) => void;
}): TeachRecorderController {
  const {
    mode,
    stream,
    cleanupStreams,
    audioCtx,
    micIncluded,
    preferredMimes,
    defaultMime,
    onDuration,
    onAutoStop,
    onError
  } = params;

  const chosenMime = pickSupportedRecorderMime(preferredMimes);
  const recorder = chosenMime
    ? new MediaRecorder(stream, { mimeType: chosenMime })
    : new MediaRecorder(stream);

  const chunks: BlobPart[] = [];
  const startedAt = Date.now();
  let stopped = false;
  let cancelled = false;
  let durationSeconds = 0;

  let resolveStop: ((res: RecordedMediaResult) => void) | null = null;
  let rejectStop: ((err: Error) => void) | null = null;
  let stopPromise: Promise<RecordedMediaResult> | null = null;

  const timer = window.setInterval(() => {
    durationSeconds = Math.max(0, Math.floor((Date.now() - startedAt) / 1000));
    onDuration?.(durationSeconds);
  }, 500);

  function cleanupResources() {
    window.clearInterval(timer);
    for (const s of cleanupStreams) {
      for (const track of s.getTracks()) {
        try {
          track.stop();
        } catch {
          // ignore
        }
      }
    }
    if (audioCtx) {
      void audioCtx.close().catch(() => {});
    }
  }

  recorder.ondataavailable = (ev: BlobEvent) => {
    if (ev.data && ev.data.size > 0) {
      chunks.push(ev.data);
    }
  };

  recorder.onerror = (ev: Event) => {
    const errObj = (ev as unknown as { error?: Error })?.error;
    const msg = errObj?.message || 'Recording failed unexpectedly.';
    cleanupResources();
    onError?.(msg);
    if (rejectStop) {
      rejectStop(new Error(msg));
      resolveStop = null;
      rejectStop = null;
    }
  };

  recorder.onstop = () => {
    durationSeconds = Math.max(1, Math.round((Date.now() - startedAt) / 1000));
    onDuration?.(durationSeconds);
    cleanupResources();

    if (cancelled) {
      return;
    }

    const rawMime = recorder.mimeType || chosenMime || defaultMime;
    const cleanMime = rawMime.split(';')[0].trim() || defaultMime;
    const ext =
      cleanMime === 'video/mp4'
        ? 'mp4'
        : cleanMime === 'audio/mp4'
          ? 'm4a'
          : cleanMime === 'audio/ogg'
            ? 'ogg'
            : 'webm';
    const stamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19);
    const filename = `${mode === 'screen' ? 'screen-walkthrough' : 'voice-walkthrough'}-${stamp}.${ext}`;
    const blob = new Blob(chunks, { type: rawMime || cleanMime });

    const result: RecordedMediaResult = {
      blob,
      filename,
      mimeType: cleanMime,
      durationSeconds,
      mode
    };

    if (resolveStop) {
      resolveStop(result);
      resolveStop = null;
      rejectStop = null;
    } else {
      // Browser/OS stopped the stream externally (e.g., user clicked "Stop sharing")
      onAutoStop?.(result);
    }
  };

  // Stop gracefully if user ends screen sharing from the OS/browser control bar.
  for (const track of stream.getVideoTracks()) {
    track.addEventListener('ended', () => {
      if (!stopped && recorder.state !== 'inactive') {
        stopped = true;
        try {
          recorder.stop();
        } catch {
          cleanupResources();
        }
      }
    });
  }

  recorder.start(500);

  return {
    mode,
    micIncluded,
    stop: () => {
      if (stopPromise) return stopPromise;
      stopPromise = new Promise<RecordedMediaResult>((resolve, reject) => {
        if (recorder.state === 'inactive') {
          reject(new Error('Recording has already stopped.'));
          return;
        }
        stopped = true;
        resolveStop = resolve;
        rejectStop = reject;
        try {
          recorder.stop();
        } catch (err) {
          cleanupResources();
          reject(err instanceof Error ? err : new Error('Failed to stop recording.'));
        }
      });
      return stopPromise;
    },
    cancel: () => {
      cancelled = true;
      stopped = true;
      if (recorder.state !== 'inactive') {
        try {
          recorder.stop();
        } catch {
          // ignore
        }
      }
      cleanupResources();
    }
  };
}

export async function startScreenRecording(options?: {
  includeMic?: boolean;
  onDuration?: (seconds: number) => void;
  onAutoStop?: (result: RecordedMediaResult) => void;
  onError?: (err: string) => void;
}): Promise<TeachRecorderController> {
  if (
    typeof navigator === 'undefined' ||
    !navigator.mediaDevices ||
    typeof navigator.mediaDevices.getDisplayMedia !== 'function'
  ) {
    throw new Error(
      'Screen recording is not available in this environment. Upload a .mp4, .mov, or .webm recording instead.'
    );
  }
  if (typeof MediaRecorder === 'undefined') {
    throw new Error(
      'MediaRecorder is not supported in this browser. Upload a video or audio file instead.'
    );
  }

  let displayStream: MediaStream;
  try {
    displayStream = await navigator.mediaDevices.getDisplayMedia({
      video: true,
      audio: true
    });
  } catch (err) {
    throw new Error(describeMediaError(err, 'screen'));
  }

  const cleanupStreams: MediaStream[] = [displayStream];
  let micStream: MediaStream | null = null;
  let micIncluded = false;
  let audioCtx: AudioContext | null = null;

  if (options?.includeMic !== false && typeof navigator.mediaDevices.getUserMedia === 'function') {
    try {
      micStream = await navigator.mediaDevices.getUserMedia({ audio: true });
      cleanupStreams.push(micStream);
      micIncluded = micStream.getAudioTracks().length > 0;
    } catch {
      // Graceful fallback: continue recording the screen even if mic is unavailable or denied.
      micStream = null;
      micIncluded = false;
    }
  }

  const combinedStream = new MediaStream();
  for (const vTrack of displayStream.getVideoTracks()) {
    combinedStream.addTrack(vTrack);
  }

  const displayAudio = displayStream.getAudioTracks();
  const micAudio = micStream ? micStream.getAudioTracks() : [];

  if (displayAudio.length > 0 && micAudio.length > 0 && typeof AudioContext !== 'undefined') {
    try {
      audioCtx = new AudioContext();
      const dest = audioCtx.createMediaStreamDestination();
      audioCtx.createMediaStreamSource(new MediaStream(displayAudio)).connect(dest);
      audioCtx.createMediaStreamSource(new MediaStream(micAudio)).connect(dest);
      for (const mixedTrack of dest.stream.getAudioTracks()) {
        combinedStream.addTrack(mixedTrack);
      }
    } catch {
      // Fallback: prefer microphone narration track if mixing fails.
      combinedStream.addTrack(micAudio[0]);
    }
  } else if (micAudio.length > 0) {
    combinedStream.addTrack(micAudio[0]);
  } else if (displayAudio.length > 0) {
    combinedStream.addTrack(displayAudio[0]);
  }

  return buildRecorderController({
    mode: 'screen',
    stream: combinedStream,
    cleanupStreams,
    audioCtx,
    micIncluded,
    preferredMimes: ['video/webm;codecs=vp9,opus', 'video/webm;codecs=vp8,opus', 'video/webm', 'video/mp4'],
    defaultMime: 'video/webm',
    onDuration: options?.onDuration,
    onAutoStop: options?.onAutoStop,
    onError: options?.onError
  });
}

export async function startAudioRecording(options?: {
  onDuration?: (seconds: number) => void;
  onAutoStop?: (result: RecordedMediaResult) => void;
  onError?: (err: string) => void;
}): Promise<TeachRecorderController> {
  if (
    typeof navigator === 'undefined' ||
    !navigator.mediaDevices ||
    typeof navigator.mediaDevices.getUserMedia !== 'function'
  ) {
    throw new Error(
      'Audio recording is not available in this environment. Upload an .m4a, .mp3, .wav, or .ogg file instead.'
    );
  }
  if (typeof MediaRecorder === 'undefined') {
    throw new Error(
      'MediaRecorder is not supported in this browser. Upload an audio file instead.'
    );
  }

  let audioStream: MediaStream;
  try {
    audioStream = await navigator.mediaDevices.getUserMedia({ audio: true });
  } catch (err) {
    throw new Error(describeMediaError(err, 'audio'));
  }

  return buildRecorderController({
    mode: 'audio',
    stream: audioStream,
    cleanupStreams: [audioStream],
    micIncluded: true,
    preferredMimes: ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4', 'audio/ogg;codecs=opus'],
    defaultMime: 'audio/webm',
    onDuration: options?.onDuration,
    onAutoStop: options?.onAutoStop,
    onError: options?.onError
  });
}

async function resolveOptionalAuthHeader(): Promise<Record<string, string>> {
  const headers: Record<string, string> = {
    'Content-Type': 'application/json'
  };
  try {
    if (typeof window !== 'undefined' && window.clankers?.getAuthToken) {
      const token = (await window.clankers.getAuthToken()) || '';
      if (token.trim()) {
        headers['Authorization'] = `Bearer ${token.trim()}`;
      }
    }
  } catch {
    // ignore if auth token bridge is unavailable
  }
  return headers;
}

export async function analyzeTeachMedia(
  botId: string,
  payload: AnalyzeTeachMediaReq,
  signal?: AbortSignal
): Promise<AnalyzeTeachMediaResponse> {
  const headers = await resolveOptionalAuthHeader();
  const res = await fetch(`${getApiBase()}/api/bots/${encodeURIComponent(botId)}/teach/analyze`, {
    method: 'POST',
    headers,
    body: JSON.stringify(payload),
    signal
  });

  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const text = (await res.text()).trim();
      if (text) {
        try {
          const parsed = JSON.parse(text);
          if (parsed && typeof parsed === 'object') {
            if (typeof parsed.error === 'string' && parsed.error.trim()) {
              msg = parsed.error.trim();
            } else if (typeof parsed.message === 'string' && parsed.message.trim()) {
              msg = parsed.message.trim();
            } else {
              msg = text;
            }
          } else {
            msg = text;
          }
        } catch {
          msg = text;
        }
      }
    } catch {
      // keep HTTP status fallback
    }
    throw new Error(msg);
  }

  return (await res.json()) as AnalyzeTeachMediaResponse;
}
