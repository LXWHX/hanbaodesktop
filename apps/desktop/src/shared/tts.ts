import { invoke } from "@tauri-apps/api/core";

/**
 * Multi-tier pronunciation engine for English (US/UK) and Japanese:
 * 1. Primary: Tauri backend WinHTTP audio proxy (`word_cards_tts_audio` -> data:audio/mpeg;base64)
 *    played via Web Audio API `AudioContext` (works reliably inside `WS_EX_NOACTIVATE` WebView2),
 *    falling back to `Blob` URL + `HTMLAudioElement`.
 * 2. Offline fallback: Web Speech API (`speechSynthesis`) with `voiceschanged` support.
 */

let playbackSeq = 0;
let sharedAudioCtx: AudioContext | null = null;
let activeBufferSource: AudioBufferSourceNode | null = null;
let activeAudio: HTMLAudioElement | null = null;
let activeObjectUrl: string | null = null;

function ensureAudioContext(): AudioContext | null {
  if (typeof window === "undefined") return null;
  const Ctx =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctx) return null;
  if (!sharedAudioCtx) {
    try {
      sharedAudioCtx = new Ctx();
    } catch {
      return null;
    }
  }
  if (sharedAudioCtx.state === "suspended") {
    void sharedAudioCtx.resume().catch(() => {});
  }
  return sharedAudioCtx;
}

function stopPlayback() {
  if (activeBufferSource) {
    try {
      activeBufferSource.stop();
      activeBufferSource.disconnect();
    } catch {
      // ignore
    }
    activeBufferSource = null;
  }
  if (activeAudio) {
    try {
      activeAudio.pause();
      activeAudio.src = "";
    } catch {
      // ignore
    }
    activeAudio = null;
  }
  if (activeObjectUrl) {
    try {
      URL.revokeObjectURL(activeObjectUrl);
    } catch {
      // ignore
    }
    activeObjectUrl = null;
  }
  if (typeof window !== "undefined" && "speechSynthesis" in window) {
    try {
      window.speechSynthesis.cancel();
    } catch {
      // ignore
    }
  }
}

function decodeDataUrlBytes(dataUrl: string): Uint8Array | null {
  const comma = dataUrl.indexOf(",");
  if (comma < 0) return null;
  try {
    const bin = atob(dataUrl.slice(comma + 1));
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) {
      bytes[i] = bin.charCodeAt(i);
    }
    return bytes;
  } catch {
    return null;
  }
}

function speakLocalWebSpeech(text: string, langTag: "en-US" | "en-GB" | "ja-JP"): boolean {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) {
    return false;
  }
  try {
    const synth = window.speechSynthesis;
    const doSpeak = () => {
      const utter = new SpeechSynthesisUtterance(text);
      utter.lang = langTag;
      utter.rate = langTag === "ja-JP" ? 0.92 : 0.94;
      const voices = synth.getVoices();
      const prefix = langTag.split("-")[0].toLowerCase();
      const preferred =
        voices.find((v) => v.lang.toLowerCase() === langTag.toLowerCase()) ||
        voices.find((v) => v.lang.toLowerCase().startsWith(prefix));
      if (preferred) {
        utter.voice = preferred;
      }
      synth.speak(utter);
    };

    const voices = synth.getVoices();
    if (voices.length === 0 && typeof synth.addEventListener === "function") {
      let fired = false;
      const onVoices = () => {
        if (fired) return;
        fired = true;
        synth.removeEventListener("voiceschanged", onVoices);
        doSpeak();
      };
      synth.addEventListener("voiceschanged", onVoices);
      window.setTimeout(onVoices, 180);
    } else {
      doSpeak();
    }
    return true;
  } catch {
    return false;
  }
}

async function playAudioBytes(bytes: Uint8Array, seq: number, ctx: AudioContext | null): Promise<boolean> {
  if (seq !== playbackSeq) return true;

  // Tier 1a: Web Audio API (most reliable inside WS_EX_NOACTIVATE WebView2)
  if (ctx) {
    try {
      if (ctx.state === "suspended") {
        await ctx.resume();
      }
      const copy = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
      const decoded = await ctx.decodeAudioData(copy);
      if (seq !== playbackSeq) return true;
      const src = ctx.createBufferSource();
      src.buffer = decoded;
      src.connect(ctx.destination);
      src.onended = () => {
        if (activeBufferSource === src) {
          activeBufferSource = null;
        }
      };
      activeBufferSource = src;
      src.start(0);
      return true;
    } catch {
      // fall through to Blob HTMLAudioElement
    }
  }

  if (seq !== playbackSeq) return true;

  // Tier 1b: Blob URL + HTMLAudioElement
  try {
    const blob = new Blob([bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer], {
      type: "audio/mpeg",
    });
    const url = URL.createObjectURL(blob);
    activeObjectUrl = url;
    const audio = new Audio(url);
    activeAudio = audio;
    audio.onended = () => {
      if (activeAudio === audio) {
        activeAudio = null;
      }
      if (activeObjectUrl === url) {
        URL.revokeObjectURL(url);
        activeObjectUrl = null;
      }
    };
    await audio.play();
    return true;
  } catch {
    return false;
  }
}

export function speakWordText(
  text: string,
  lang: "en" | "ja",
  accent: "us" | "uk" = "us"
): void {
  const clean = text.trim();
  if (!clean) return;

  stopPlayback();
  const seq = ++playbackSeq;
  // Unlock/resume AudioContext synchronously within the user gesture
  const ctx = ensureAudioContext();
  const langTag: "en-US" | "en-GB" | "ja-JP" =
    lang === "ja" ? "ja-JP" : accent === "uk" ? "en-GB" : "en-US";

  void (async () => {
    try {
      const dataUrl = await invoke<string>("word_cards_tts_audio", {
        text: clean,
        lang,
        accent,
      });
      if (seq !== playbackSeq) return;
      const bytes = decodeDataUrlBytes(dataUrl);
      if (bytes && bytes.length > 0) {
        const ok = await playAudioBytes(bytes, seq, ctx);
        if (ok) return;
      }
    } catch {
      // fall through to offline Web Speech
    }

    if (seq !== playbackSeq) return;
    speakLocalWebSpeech(clean, langTag);
  })();
}
