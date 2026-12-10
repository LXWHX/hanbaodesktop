/**
 * Lightweight Romaji <-> Hiragana conversion and Japanese furigana (<ruby>) helpers.
 * Handles Seion, Dakuon, Handakuon, Youon, Sokuon (っ), Hatsuon (ん), and Chouonpu (ー)
 * while preserving trailing incomplete romaji sequences during live typing.
 */

const ROMAJI_TABLE: Record<string, string> = {
  // 4-char / 3-char combinations
  ltsu: "っ",
  xtsu: "っ",
  kya: "きゃ", kyu: "きゅ", kyo: "きょ",
  sha: "しゃ", shu: "しゅ", sho: "しょ",
  sya: "しゃ", syu: "しゅ", syo: "しょ",
  cha: "ちゃ", chu: "ちゅ", cho: "ちょ",
  tya: "ちゃ", tyu: "ちゅ", tyo: "ちょ",
  cya: "ちゃ", cyu: "ちゅ", cyo: "ちょ",
  nya: "にゃ", nyu: "にゅ", nyo: "にょ",
  hya: "ひゃ", hyu: "ひゅ", hyo: "ひょ",
  mya: "みゃ", myu: "みゅ", myo: "みょ",
  rya: "りゃ", ryu: "りゅ", ryo: "りょ",
  gya: "ぎゃ", gyu: "ぎゅ", gyo: "ぎょ",
  jya: "じゃ", jyu: "じゅ", jyo: "じょ",
  zya: "じゃ", zyu: "じゅ", zyo: "じょ",
  bya: "びゃ", byu: "びゅ", byo: "びょ",
  pya: "ぴゃ", pyu: "ぴゅ", pyo: "ぴょ",
  shi: "し",
  chi: "ち",
  tsu: "つ",
  xtu: "っ",
  ltu: "っ",
  xya: "ゃ",
  xyu: "ゅ",
  xyo: "ょ",
  // 2-char combinations
  ka: "か", ki: "き", ku: "く", ke: "け", ko: "こ",
  sa: "さ", si: "し", su: "す", se: "せ", so: "そ",
  ta: "た", ti: "ち", tu: "つ", te: "て", to: "と",
  na: "な", ni: "に", nu: "ぬ", ne: "ね", no: "の",
  ha: "は", hi: "ひ", hu: "ふ", fu: "ふ", he: "へ", ho: "ほ",
  ma: "ま", mi: "み", mu: "む", me: "め", mo: "も",
  ya: "や", yu: "ゆ", yo: "よ",
  ra: "ら", ri: "り", ru: "る", re: "れ", ro: "ろ",
  wa: "わ", wi: "うぃ", we: "うぇ", wo: "を",
  ga: "が", gi: "ぎ", gu: "ぐ", ge: "げ", go: "ご",
  za: "ざ", zi: "じ", ji: "じ", zu: "ず", ze: "ぜ", zo: "ぞ",
  da: "だ", di: "ぢ", du: "づ", de: "で", do: "ど",
  ba: "ば", bi: "び", bu: "ぶ", be: "べ", bo: "ぼ",
  pa: "ぱ", pi: "ぴ", pu: "ぷ", pe: "ぺ", po: "ぽ",
  ja: "じゃ", ju: "じゅ", jo: "じょ",
  fa: "ふぁ", fi: "ふぃ", fe: "ふぇ", fo: "ふぉ",
  xa: "ぁ", xi: "ぃ", xu: "ぅ", xe: "ぇ", xo: "ぉ",
  nn: "ん",
  "n'": "ん",
  // 1-char vowels & chouonpu
  a: "あ", i: "い", u: "う", e: "え", o: "お",
  "-": "ー",
};

const CONSONANTS = new Set("bcdfghjklmpqrstvwxyz".split(""));

export function romajiToHiragana(input: string): string {
  const lower = input.toLowerCase();
  let out = "";
  let i = 0;

  while (i < lower.length) {
    const ch = lower[i];

    // Pass through non-ASCII / non-romaji characters directly
    if (!((ch >= "a" && ch <= "z") || ch === "-" || ch === "'")) {
      out += input[i];
      i++;
      continue;
    }

    // Match longest table entry (4 down to 2)
    let matched = false;
    for (let len = 4; len >= 2; len--) {
      const slice = lower.slice(i, i + len);
      if (slice.length === len && ROMAJI_TABLE[slice]) {
        out += ROMAJI_TABLE[slice];
        i += len;
        matched = true;
        break;
      }
    }
    if (matched) continue;

    // Handle 'n' followed by consonant (not 'n' or 'y') -> 'ん'
    if (ch === "n" && i + 1 < lower.length) {
      const next = lower[i + 1];
      if (next >= "a" && next <= "z" && !"aeiouyn".includes(next)) {
        out += "ん";
        i++;
        continue;
      }
    }

    // Handle doubled consonant (sokuon っ), e.g., kk -> っk, tch -> っch
    if (i + 1 < lower.length && CONSONANTS.has(ch)) {
      const next = lower[i + 1];
      if (ch === next || (ch === "t" && lower.slice(i + 1, i + 3) === "ch")) {
        out += "っ";
        i++;
        continue;
      }
    }

    // 1-char vowels & '-'
    if (ROMAJI_TABLE[ch]) {
      out += ROMAJI_TABLE[ch];
      i++;
      continue;
    }

    // Incomplete trailing romaji prefix (e.g. 'k', 'sh', 'n') kept as-is for live typing
    out += input[i];
    i++;
  }

  return out;
}

export function hasKanji(text: string): boolean {
  return /[\u4E00-\u9FFF\u3400-\u4DBF\u3005]/.test(text);
}

export function renderJapaneseWordHtml(
  word: string,
  kana: string,
  hideFurigana: boolean,
  escapeFn: (s: string) => string
): string {
  const safeWord = escapeFn(word);
  if (!hideFurigana && kana && kana !== word && hasKanji(word)) {
    return `<ruby class="wc-ruby">${safeWord}<rt>${escapeFn(kana)}</rt></ruby>`;
  }
  return safeWord;
}
