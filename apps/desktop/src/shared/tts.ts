/**
 * Dual-channel pronunciation engine for English (US/UK) and Japanese.
 * - English: Youdao online voice (high clarity) with Web Speech API fallback.
 * - Japanese: Local ja-JP Web Speech voice (Haruka/Nanami/Ayumi) with Youdao fallback.
 */

let activeAudio: HTMLAudioElement | null = null;

function stopPlayback() {
  if (activeAudio) {
    try {
      activeAudio.pause();
      activeAudio.src = "";
    } catch {
      // ignore
    }
    activeAudio = null;
  }
  if (typeof window !== "undefined" && "speechSynthesis" in window) {
    try {
      window.speechSynthesis.cancel();
    } catch {
      // ignore
    }
  }
}

function speakLocalWebSpeech(text: string, langTag: "en-US" | "en-GB" | "ja-JP"): boolean {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) {
    return false;
  }
  try {
    const utter = new SpeechSynthesisUtterance(text);
    utter.lang = langTag;
    utter.rate = langTag === "ja-JP" ? 0.92 : 0.94;
    const voices = window.speechSynthesis.getVoices();
    const prefix = langTag.split("-")[0].toLowerCase();
    const preferred =
      voices.find((v) => v.lang.toLowerCase() === langTag.toLowerCase()) ||
      voices.find((v) => v.lang.toLowerCase().startsWith(prefix));
    if (preferred) {
      utter.voice = preferred;
    }
    window.speechSynthesis.speak(utter);
    return true;
  } catch {
    return false;
  }
}

function playYoudaoAudio(url: string, fallbackLangTag: "en-US" | "en-GB" | "ja-JP", text: string) {
  try {
    const audio = new Audio(url);
    activeAudio = audio;
    audio.onerror = () => {
      if (activeAudio === audio) {
        activeAudio = null;
        speakLocalWebSpeech(text, fallbackLangTag);
      }
    };
    const p = audio.play();
    if (p && typeof p.catch === "function") {
      p.catch(() => {
        if (activeAudio === audio) {
          activeAudio = null;
          speakLocalWebSpeech(text, fallbackLangTag);
        }
      });
    }
  } catch {
    speakLocalWebSpeech(text, fallbackLangTag);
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

  if (lang === "en") {
    const type = accent === "uk" ? 1 : 2;
    const langTag = accent === "uk" ? "en-GB" : "en-US";
    const url = `https://dict.youdao.com/dictvoice?audio=${encodeURIComponent(clean)}&type=${type}`;
    playYoudaoAudio(url, langTag, clean);
    return;
  }

  // Japanese: prefer local high-quality ja-JP voice if installed, otherwise Youdao jap audio
  const voices =
    typeof window !== "undefined" && "speechSynthesis" in window
      ? window.speechSynthesis.getVoices()
      : [];
  const jaVoices = voices.filter((v) => v.lang.toLowerCase().startsWith("ja"));
  if (jaVoices.length > 0) {
    const preferred =
      jaVoices.find((v) => /nanami|haruka|ayumi|kyoko|otoya/i.test(v.name)) || jaVoices[0];
    try {
      const utter = new SpeechSynthesisUtterance(clean);
      utter.lang = "ja-JP";
      utter.voice = preferred;
      utter.rate = 0.92;
      window.speechSynthesis.speak(utter);
      return;
    } catch {
      // fall through to Youdao
    }
  }

  const url = `https://dict.youdao.com/dictvoice?audio=${encodeURIComponent(clean)}&le=jap`;
  playYoudaoAudio(url, "ja-JP", clean);
}
