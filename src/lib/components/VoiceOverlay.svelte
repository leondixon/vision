<script lang="ts">
  import { onMount, onDestroy, untrack } from 'svelte';
  import { Mic, MicOff, Volume2, VolumeX, X, ArrowUp } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import { renderMarkdown } from '../markdown';

  let micMuted = $state(false);
  let audioMuted = $state(false);
  let listening = $state(false);
  let speaking = $state(false);
  let speechSupported = $state(false);
  let liveTranscript = $state('');
  let lastUserUtterance = $state('');
  let typedInput = $state('');
  let eqLevels = $state<[number, number, number, number]>([10, 10, 10, 10]);
  let hasLiveAudio = $state(false);

  let destroyed = false;
  let recognition: any = null;
  let restartTimer: ReturnType<typeof setTimeout> | null = null;
  let lastSpokenMessageId: string | null = null;
  let initializedSpokenId = false;
  let availableVoices: SpeechSynthesisVoice[] = [];
  let voicesChangedHandler: (() => void) | null = null;

  // Web Audio AnalyserNode state
  let audioCtx: AudioContext | null = null;
  let analyser: AnalyserNode | null = null;
  let mediaStream: MediaStream | null = null;
  let eqRafId: number | null = null;

  const bot = $derived(store.activeBot);
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#fc2c3e', store.settings.accent));
  const isThinking = $derived(bot ? store.thinkingBotId === bot.id : false);

  const latestAssistantMessage = $derived.by(() => {
    if (!bot) return null;
    for (let i = store.messages.length - 1; i >= 0; i--) {
      const msg = store.messages[i];
      if (msg.bot_id === bot.id && msg.role === 'assistant') {
        return msg;
      }
    }
    return null;
  });

  const botDisplayText = $derived(
    store.streamingText || latestAssistantMessage?.content || ''
  );

  const statusText = $derived.by(() => {
    if (isThinking) return `${bot?.name || 'Bot'} is thinking…`;
    if (speaking) return `${bot?.name || 'Bot'} is speaking…`;
    if (micMuted) return 'Microphone muted';
    if (!speechSupported) return 'Type below to chat with voice readout';
    if (listening) {
      return `Listening (${bot?.voice || 'Default'} ${bot?.voice_speed || '1.0x'} · ${bot?.language || 'Auto'})`;
    }
    return `Ready (${bot?.voice || 'Default'} ${bot?.voice_speed || '1.0x'})`;
  });

  function resolveSpeechLang(lang?: string | null): string {
    const raw = (lang || '').trim();
    if (!raw || raw.toLowerCase() === 'follow system' || raw.toLowerCase() === 'auto') {
      return typeof navigator !== 'undefined' && navigator.language ? navigator.language : 'en-US';
    }
    const map: Record<string, string> = {
      english: 'en-US',
      'english (us)': 'en-US',
      'english (uk)': 'en-GB',
      spanish: 'es-ES',
      french: 'fr-FR',
      german: 'de-DE',
      italian: 'it-IT',
      portuguese: 'pt-BR',
      japanese: 'ja-JP',
      chinese: 'zh-CN',
      korean: 'ko-KR'
    };
    return map[raw.toLowerCase()] || raw;
  }

  function parseVoiceSpeed(speed?: string | null): number {
    if (!speed) return 1.0;
    const parsed = parseFloat(String(speed).replace(/x$/i, '').trim());
    if (!Number.isFinite(parsed) || parsed <= 0) return 1.0;
    return Math.min(2.0, Math.max(0.5, parsed));
  }

  function refreshVoices() {
    if (typeof window === 'undefined' || !('speechSynthesis' in window)) return;
    try {
      const list = window.speechSynthesis.getVoices();
      if (list && list.length > 0) {
        availableVoices = list;
      }
    } catch {
      // ignore voice enumeration errors
    }
  }

  function selectBestVoice(
    preferredName?: string | null,
    targetLang?: string
  ): SpeechSynthesisVoice | null {
    refreshVoices();
    const voices = availableVoices;
    if (voices.length === 0) return null;

    const pref = (preferredName || '').trim().toLowerCase();
    if (pref && pref !== 'default' && pref !== 'system default') {
      // 1. Exact name match
      const exact = voices.find((v) => v.name.toLowerCase() === pref);
      if (exact) return exact;

      // 2. Name starts with or includes preferred voice name
      const partial = voices.find(
        (v) => v.name.toLowerCase().includes(pref) || pref.includes(v.name.toLowerCase())
      );
      if (partial) return partial;

      // 3. Heuristic match for named personas (female/male voice hints)
      const femaleHints = ['ara', 'eve', 'cora', 'nova', 'samantha', 'victoria', 'karen', 'moira', 'tessa'];
      const maleHints = ['rex', 'sal', 'leo', 'daniel', 'alex', 'fred', 'oliver', 'aaron'];
      const langBase = (targetLang || 'en').split('-')[0].toLowerCase();
      const langVoices = voices.filter((v) => v.lang.toLowerCase().startsWith(langBase));
      const pool = langVoices.length > 0 ? langVoices : voices;

      if (femaleHints.some((h) => pref.includes(h))) {
        const match = pool.find((v) =>
          /samantha|karen|victoria|ava|allison|susan|moira|zira|aria|jenny|female/i.test(v.name)
        );
        if (match) return match;
      } else if (maleHints.some((h) => pref.includes(h))) {
        const match = pool.find((v) =>
          /daniel|alex|tom|aaron|oliver|david|guy|mark|male/i.test(v.name)
        );
        if (match) return match;
      }
    }

    // 4. Language match fallback
    if (targetLang) {
      const lowerLang = targetLang.toLowerCase();
      const exactLang = voices.find((v) => v.lang.toLowerCase() === lowerLang);
      if (exactLang) return exactLang;
      const prefix = lowerLang.split('-')[0];
      const prefixLang = voices.find((v) => v.lang.toLowerCase().startsWith(prefix));
      if (prefixLang) return prefixLang;
    }

    return voices.find((v) => v.default) ?? voices[0] ?? null;
  }

  function stopAudioAnalyser() {
    if (eqRafId !== null) {
      cancelAnimationFrame(eqRafId);
      eqRafId = null;
    }
    if (mediaStream) {
      for (const track of mediaStream.getTracks()) {
        try {
          track.stop();
        } catch {
          // ignore track stop errors
        }
      }
      mediaStream = null;
    }
    if (audioCtx) {
      audioCtx.close().catch(() => {});
      audioCtx = null;
    }
    analyser = null;
    hasLiveAudio = false;
    eqLevels = [10, 10, 10, 10];
  }

  async function startAudioAnalyser() {
    if (destroyed || micMuted) return;
    if (typeof navigator === 'undefined' || !navigator.mediaDevices?.getUserMedia) return;
    if (audioCtx && analyser) return;

    try {
      let audioConstraint: boolean | MediaTrackConstraints = true;
      const configuredMic = (store.settings.microphone || '').trim();
      if (
        configuredMic &&
        configuredMic.toLowerCase() !== 'system default' &&
        configuredMic.toLowerCase() !== 'default'
      ) {
        let resolvedDeviceId = configuredMic;
        if (navigator.mediaDevices.enumerateDevices) {
          try {
            const devices = await navigator.mediaDevices.enumerateDevices();
            const audioInputs = devices.filter((d) => d.kind === 'audioinput');
            const byId = audioInputs.find((d) => d.deviceId === configuredMic);
            const byLabel = audioInputs.find(
              (d) => d.label && d.label.toLowerCase() === configuredMic.toLowerCase()
            );
            if (byId) resolvedDeviceId = byId.deviceId;
            else if (byLabel) resolvedDeviceId = byLabel.deviceId;
          } catch {
            // fall back to configuredMic as deviceId
          }
        }
        audioConstraint = { deviceId: { ideal: resolvedDeviceId } };
      }

      const stream = await navigator.mediaDevices.getUserMedia({ audio: audioConstraint });
      if (destroyed || micMuted) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }

      const AudioCtxCtor =
        window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!AudioCtxCtor) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }

      const ctx = new AudioCtxCtor();
      const source = ctx.createMediaStreamSource(stream);
      const node = ctx.createAnalyser();
      node.fftSize = 64;
      node.smoothingTimeConstant = 0.72;
      source.connect(node);

      mediaStream = stream;
      audioCtx = ctx;
      analyser = node;
      hasLiveAudio = true;

      const freqData = new Uint8Array(node.frequencyBinCount);
      let wasIdle = true;
      const tick = () => {
        if (destroyed || !analyser) return;
        if (listening && !micMuted) {
          wasIdle = false;
          analyser.getByteFrequencyData(freqData);
          const binCount = freqData.length;
          const step = Math.max(1, Math.floor(binCount / 4));
          const b0 = Math.round(10 + (avgBin(freqData, 0, step, binCount) / 255) * 44);
          const b1 = Math.round(10 + (avgBin(freqData, step, step * 2, binCount) / 255) * 44);
          const b2 = Math.round(10 + (avgBin(freqData, step * 2, step * 3, binCount) / 255) * 44);
          const b3 = Math.round(10 + (avgBin(freqData, step * 3, binCount, binCount) / 255) * 44);
          if (b0 !== eqLevels[0] || b1 !== eqLevels[1] || b2 !== eqLevels[2] || b3 !== eqLevels[3]) {
            eqLevels = [b0, b1, b2, b3];
          }
        } else if (!wasIdle) {
          wasIdle = true;
          eqLevels = [10, 10, 10, 10];
        }
        eqRafId = requestAnimationFrame(tick);
      };
      eqRafId = requestAnimationFrame(tick);
    } catch {
      // Graceful fallback to CSS animation if mic access is denied or unavailable
      hasLiveAudio = false;
    }
  }

  function avgBin(data: Uint8Array, start: number, end: number, len: number): number {
    const hi = Math.min(len, end);
    if (hi <= start) return 0;
    let sum = 0;
    for (let i = start; i < hi; i++) sum += data[i];
    return sum / (hi - start);
  }

  function stripMarkdown(input: string): string {
    return input
      .replace(/```[\s\S]*?```/g, ' ')
      .replace(/`([^`]+)`/g, '$1')
      .replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1')
      .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
      .replace(/^#{1,6}\s+/gm, '')
      .replace(/^>\s?/gm, '')
      .replace(/^[\s]*[-*+]\s+/gm, '')
      .replace(/^[\s]*\d+\.\s+/gm, '')
      .replace(/(\*\*|__)(.*?)\1/g, '$2')
      .replace(/(\*|_)(.*?)\1/g, '$2')
      .replace(/~~(.*?)~~/g, '$1')
      .replace(/<[^>]+>/g, ' ')
      .replace(/\s+/g, ' ')
      .trim();
  }

  function clearRestartTimer() {
    if (restartTimer) {
      clearTimeout(restartTimer);
      restartTimer = null;
    }
  }

  function stopListening() {
    clearRestartTimer();
    if (recognition) {
      const rec = recognition;
      recognition = null;
      try {
        rec.onresult = null;
        rec.onerror = null;
        rec.onend = null;
        rec.stop();
      } catch {
        // ignore stop errors
      }
    }
    listening = false;
  }

  function stopSpeaking() {
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // ignore cancel errors
      }
    }
    speaking = false;
  }

  function scheduleResumeListening(delay = 350) {
    clearRestartTimer();
    if (destroyed || micMuted || !speechSupported || isThinking || speaking) return;
    restartTimer = setTimeout(() => {
      restartTimer = null;
      if (!destroyed && !micMuted && speechSupported && !isThinking && !speaking) {
        startListening();
      }
    }, delay);
  }

  function startListening() {
    if (destroyed || micMuted || isThinking || speaking) return;
    const SpeechRec =
      (window as any).SpeechRecognition || (window as any).webkitSpeechRecognition;
    if (!SpeechRec) {
      speechSupported = false;
      return;
    }

    stopListening();

    const rec = new SpeechRec();
    rec.continuous = false;
    rec.interimResults = true;
    const preferredLang =
      bot?.language && bot.language.toLowerCase() !== 'follow system'
        ? bot.language
        : store.settings.language;
    rec.lang = resolveSpeechLang(preferredLang);

    let finalizedText = '';

    rec.onresult = (event: any) => {
      let interim = '';
      let finalChunk = '';
      for (let i = 0; i < event.results.length; i++) {
        const res = event.results[i];
        if (!res || !res[0]) continue;
        if (res.isFinal) {
          finalChunk += res[0].transcript;
        } else {
          interim += res[0].transcript;
        }
      }
      if (finalChunk.trim()) {
        finalizedText = finalChunk.trim();
        liveTranscript = finalizedText;
      } else {
        liveTranscript = interim.trim();
      }
    };

    rec.onerror = (event: any) => {
      const code = event?.error;
      listening = false;
      recognition = null;
      if (code === 'not-allowed' || code === 'service-not-allowed' || code === 'audio-capture') {
        micMuted = true;
        store.showToast('Microphone access unavailable — type below to speak');
      }
    };

    rec.onend = () => {
      listening = false;
      recognition = null;
      if (destroyed) return;
      if (finalizedText) {
        const utterance = finalizedText;
        finalizedText = '';
        liveTranscript = '';
        sendUtterance(utterance);
      } else {
        liveTranscript = '';
        scheduleResumeListening(400);
      }
    };

    try {
      recognition = rec;
      listening = true;
      rec.start();
    } catch {
      listening = false;
      recognition = null;
    }
  }

  function speakText(rawText: string) {
    if (destroyed || audioMuted) return;
    if (typeof window === 'undefined' || !('speechSynthesis' in window)) return;
    const clean = stripMarkdown(rawText);
    if (!clean) return;

    stopListening();
    stopSpeaking();

    const utterance = new SpeechSynthesisUtterance(clean);
    utterance.rate = parseVoiceSpeed(bot?.voice_speed);
    const preferredLang =
      bot?.language && bot.language.toLowerCase() !== 'follow system'
        ? bot.language
        : store.settings.language;
    const resolvedLang = resolveSpeechLang(preferredLang);
    utterance.lang = resolvedLang;
    const matchedVoice = selectBestVoice(bot?.voice, resolvedLang);
    if (matchedVoice) {
      utterance.voice = matchedVoice;
    }

    utterance.onstart = () => {
      if (!destroyed) speaking = true;
    };
    utterance.onend = () => {
      speaking = false;
      scheduleResumeListening(300);
    };
    utterance.onerror = () => {
      speaking = false;
      scheduleResumeListening(300);
    };

    try {
      speaking = true;
      window.speechSynthesis.speak(utterance);
    } catch {
      speaking = false;
    }
  }

  async function sendUtterance(raw: string) {
    const trimmed = raw.trim();
    if (!trimmed || !bot || isThinking) return;
    const prevLatestId = latestAssistantMessage?.id ?? null;
    stopListening();
    stopSpeaking();
    lastUserUtterance = trimmed;
    liveTranscript = '';
    try {
      await store.sendMessage(trimmed);
    } catch {
      // store.sendMessage shows toast; auto-recover listening below
    } finally {
      if (
        !destroyed &&
        !speaking &&
        !isThinking &&
        (latestAssistantMessage?.id ?? null) === prevLatestId
      ) {
        scheduleResumeListening(450);
      }
    }
  }

  function handleTypedSubmit(e: SubmitEvent) {
    e.preventDefault();
    const payload = typedInput.trim();
    if (!payload || isThinking) return;
    typedInput = '';
    sendUtterance(payload);
  }

  function toggleMic() {
    if (!speechSupported) {
      store.showToast('Voice dictation requires SpeechRecognition support');
      return;
    }
    micMuted = !micMuted;
    if (micMuted) {
      stopListening();
      stopAudioAnalyser();
      liveTranscript = '';
    } else {
      startListening();
      startAudioAnalyser();
    }
  }

  function toggleAudio() {
    if (speaking) {
      stopSpeaking();
      audioMuted = true;
      scheduleResumeListening(300);
      return;
    }
    audioMuted = !audioMuted;
    if (audioMuted) {
      stopSpeaking();
    }
  }

  function endCall() {
    stopListening();
    stopSpeaking();
    stopAudioAnalyser();
    store.voiceOverlayOpen = false;
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      endCall();
    }
  }

  onMount(() => {
    const SpeechRec =
      (window as any).SpeechRecognition || (window as any).webkitSpeechRecognition;
    speechSupported = Boolean(SpeechRec);
    refreshVoices();
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      voicesChangedHandler = () => refreshVoices();
      window.speechSynthesis.addEventListener?.('voiceschanged', voicesChangedHandler);
    }
    lastSpokenMessageId = latestAssistantMessage?.id ?? null;
    initializedSpokenId = true;
    if (speechSupported && !micMuted) {
      startListening();
      startAudioAnalyser();
    }
  });

  $effect(() => {
    const currentBot = bot;
    const thinking = isThinking;
    const latest = latestAssistantMessage;
    if (!initializedSpokenId || !currentBot || thinking || !latest) return;
    if (latest.id !== lastSpokenMessageId) {
      lastSpokenMessageId = latest.id;
      untrack(() => {
        if (!audioMuted) {
          speakText(latest.content);
        } else {
          scheduleResumeListening(300);
        }
      });
    }
  });

  onDestroy(() => {
    destroyed = true;
    if (voicesChangedHandler && typeof window !== 'undefined' && 'speechSynthesis' in window) {
      window.speechSynthesis.removeEventListener?.('voiceschanged', voicesChangedHandler);
    }
    stopListening();
    stopSpeaking();
    stopAudioAnalyser();
  });
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#if bot}
  {@const liveEqActive = hasLiveAudio && listening && !micMuted}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="voice-backdrop" onclick={endCall}>
    <div
      class="voice-card"
      role="dialog"
      aria-modal="true"
      aria-label="Voice chat with {bot.name}"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="orb-stage">
        <div
          class="eq-bars"
          class:active={!liveEqActive && (listening || speaking || isThinking)}
          class:live-audio={liveEqActive}
          style:--eq-color={swatch.hex}
          aria-hidden="true"
        >
          <span class="eq-bar b1" style:height={liveEqActive ? `${eqLevels[0]}px` : undefined}></span>
          <span class="eq-bar b2" style:height={liveEqActive ? `${eqLevels[1]}px` : undefined}></span>
          <span class="eq-bar b3" style:height={liveEqActive ? `${eqLevels[2]}px` : undefined}></span>
          <span class="eq-bar b4" style:height={liveEqActive ? `${eqLevels[3]}px` : undefined}></span>
        </div>

        <div
          class="orb-ring"
          class:listening
          class:speaking
          style:box-shadow="0 0 80px {swatch.hex}44"
          style:border-color="{swatch.hex}55"
        >
          <BotAvatar
            shape={bot.shape}
            color={bot.color}
            size={112}
            animate={isThinking ? 'think' : 'idle'}
            expression={speaking ? 'happy' : 'neutral'}
            pulsing={listening || speaking}
          />
        </div>

        <div
          class="eq-bars"
          class:active={!liveEqActive && (listening || speaking || isThinking)}
          class:live-audio={liveEqActive}
          style:--eq-color={swatch.hex}
          aria-hidden="true"
        >
          <span class="eq-bar b4" style:height={liveEqActive ? `${eqLevels[3]}px` : undefined}></span>
          <span class="eq-bar b3" style:height={liveEqActive ? `${eqLevels[2]}px` : undefined}></span>
          <span class="eq-bar b2" style:height={liveEqActive ? `${eqLevels[1]}px` : undefined}></span>
          <span class="eq-bar b1" style:height={liveEqActive ? `${eqLevels[0]}px` : undefined}></span>
        </div>
      </div>

      <div class="v-header">
        <div class="v-name">{bot.name}</div>
        <div class="v-sub">{statusText}</div>
      </div>

      <div class="transcript-panel">
        {#if liveTranscript || lastUserUtterance}
          <div class="user-line" class:interim={Boolean(liveTranscript)}>
            <span class="line-tag">You</span>
            <span class="line-text">{liveTranscript || lastUserUtterance}</span>
          </div>
        {/if}

        {#if botDisplayText}
          <div class="bot-line">
            <span class="line-tag" style:color={swatch.hex}>{bot.name}</span>
            <div class="bot-reply md-content selectable">{@html renderMarkdown(botDisplayText)}</div>
          </div>
        {:else if !liveTranscript && !lastUserUtterance}
          <div class="empty-hint">
            {speechSupported
              ? 'Speak naturally or type a message below'
              : 'Speech recognition unavailable — type below to converse'}
          </div>
        {/if}
      </div>

      <form class="fallback-form" onsubmit={handleTypedSubmit}>
        <input
          type="text"
          class="fallback-input selectable"
          placeholder="Type to speak…"
          bind:value={typedInput}
          disabled={isThinking}
        />
        <button
          type="submit"
          class="fallback-send"
          style:background={typedInput.trim() && !isThinking ? swatch.btnBg : '#2a2a2e'}
          style:color={typedInput.trim() && !isThinking ? swatch.textOnAccent : '#787880'}
          disabled={!typedInput.trim() || isThinking}
          title="Send message"
          aria-label="Send message"
        >
          <ArrowUp size={16} strokeWidth={2.3} />
        </button>
      </form>

      <div class="v-controls">
        <button
          type="button"
          class="v-btn"
          class:muted={micMuted || !speechSupported}
          title={micMuted ? 'Unmute microphone' : 'Mute microphone'}
          aria-label={micMuted ? 'Unmute microphone' : 'Mute microphone'}
          onclick={toggleMic}
        >
          {#if micMuted || !speechSupported}
            <MicOff size={20} />
          {:else}
            <Mic size={20} />
          {/if}
        </button>

        <button
          type="button"
          class="v-btn"
          class:muted={audioMuted}
          class:speaking
          title={speaking ? 'Stop speaking' : audioMuted ? 'Unmute voice audio' : 'Mute voice audio'}
          aria-label={speaking ? 'Stop speaking' : audioMuted ? 'Unmute voice audio' : 'Mute voice audio'}
          onclick={toggleAudio}
        >
          {#if audioMuted}
            <VolumeX size={20} />
          {:else}
            <Volume2 size={20} />
          {/if}
        </button>

        <button
          type="button"
          class="v-btn end"
          title="End voice chat"
          aria-label="End voice chat"
          onclick={endCall}
        >
          <X size={20} />
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .voice-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(10, 10, 12, 0.88);
    backdrop-filter: blur(20px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    z-index: 320;
    animation: fade-in 0.15s ease-out;
  }

  .voice-card {
    width: min(500px, 100%);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 16px;
  }

  .orb-stage {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 20px;
  }

  .eq-bars {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 64px;
  }

  .eq-bar {
    width: 4px;
    height: 10px;
    border-radius: 999px;
    background: var(--eq-color, #fc2c3e);
    opacity: 0.3;
    transition: height 0.2s ease, opacity 0.2s ease;
  }

  .eq-bars.active .eq-bar {
    opacity: 0.88;
    animation: eq-bounce 0.9s ease-in-out infinite;
  }

  .eq-bars.live-audio .eq-bar {
    opacity: 0.92;
    transition: height 0.06s linear, opacity 0.15s ease;
  }

  .eq-bars.active .b1 {
    animation-delay: 0s;
    animation-duration: 0.78s;
  }

  .eq-bars.active .b2 {
    animation-delay: 0.14s;
    animation-duration: 0.92s;
  }

  .eq-bars.active .b3 {
    animation-delay: 0.26s;
    animation-duration: 0.72s;
  }

  .eq-bars.active .b4 {
    animation-delay: 0.08s;
    animation-duration: 1.04s;
  }

  @keyframes eq-bounce {
    0%, 100% {
      height: 10px;
    }
    50% {
      height: 46px;
    }
  }

  .orb-ring {
    width: 164px;
    height: 164px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.12);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: transform 0.25s ease, box-shadow 0.25s ease;
  }

  .orb-ring.listening,
  .orb-ring.speaking {
    transform: scale(1.03);
  }

  .v-header {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    text-align: center;
  }

  .v-name {
    font-size: 20px;
    font-weight: 600;
    color: #f5f5f5;
  }

  .v-sub {
    font-size: 13px;
    color: var(--text-secondary);
  }

  .transcript-panel {
    width: 100%;
    min-height: 88px;
    max-height: 200px;
    overflow-y: auto;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 16px;
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .user-line,
  .bot-line {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .line-tag {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .line-text {
    font-size: 13.5px;
    color: #e4e4e7;
    line-height: 1.45;
  }

  .user-line.interim .line-text {
    color: #a1a1aa;
    font-style: italic;
  }

  .bot-reply {
    margin: 0;
    font-size: 14px;
    color: #f4f4f5;
    line-height: 1.5;
  }

  .bot-reply :global(strong) {
    color: #ffffff !important;
  }

  .bot-reply :global(code) {
    background: rgba(255, 255, 255, 0.1) !important;
    color: #f4f4f5 !important;
  }

  .bot-reply :global(pre) {
    background: rgba(0, 0, 0, 0.35) !important;
    border-color: rgba(255, 255, 255, 0.12) !important;
  }

  .empty-hint {
    margin: auto 0;
    text-align: center;
    font-size: 13px;
    color: var(--text-muted);
  }

  .fallback-form {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 999px;
    padding: 5px 6px 5px 16px;
    transition: border-color 0.15s ease;
  }

  .fallback-form:focus-within {
    border-color: rgba(255, 255, 255, 0.24);
  }

  .fallback-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: #f5f5f5;
    font-size: 13.5px;
    line-height: 1.4;
  }

  .fallback-input::placeholder {
    color: var(--text-muted);
  }

  .fallback-send {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: transform 0.12s ease, filter 0.12s ease;
  }

  .fallback-send:not(:disabled):hover {
    filter: brightness(1.08);
  }

  .fallback-send:not(:disabled):active {
    transform: scale(0.94);
  }

  .fallback-send:disabled {
    cursor: default;
  }

  .v-controls {
    display: flex;
    gap: 16px;
    margin-top: 4px;
  }

  .v-btn {
    width: 52px;
    height: 52px;
    border-radius: 50%;
    background: #262629;
    color: #ffffff;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.15s ease, transform 0.12s ease;
  }

  .v-btn:hover {
    background: #323236;
  }

  .v-btn:active {
    transform: scale(0.94);
  }

  .v-btn.muted {
    background: #3a3a3f;
    color: #a1a1aa;
  }

  .v-btn.speaking {
    background: rgba(255, 255, 255, 0.16);
    box-shadow: 0 0 0 3px rgba(255, 255, 255, 0.08);
  }

  .v-btn.end {
    background: #e53945;
  }

  .v-btn.end:hover {
    background: #f04652;
  }
</style>
