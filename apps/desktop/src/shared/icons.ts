export type IconName =
  | "cpu"
  | "battery"
  | "bolt"
  | "music"
  | "sun"
  | "moon"
  | "cloud"
  | "cloudRain"
  | "snow"
  | "storm"
  | "mist"
  | "timer"
  | "clipboard"
  | "folder"
  | "file"
  | "fileText"
  | "image"
  | "pin"
  | "settings"
  | "collapse"
  | "burger"
  | "refresh"
  | "prev"
  | "play"
  | "pause"
  | "next"
  | "check"
  | "close"
  | "droplet"
  | "activity"
  | "alert"
  | "spark"
  | "headphones"
  | "mouse"
  | "keyboard"
  | "gamepad"
  | "watch"
  | "speaker"
  | "laptop"
  | "themeLight"
  | "themeDark"
  | "chevronLeft"
  | "chevronRight"
  | "sunrise"
  | "sunset"
  | "chair"
  | "lyrics"
  | "copy"
  | "trash"
  | "externalLink"
  | "sliders"
  | "info"
  | "layout"
  | "eye"
  | "undo"
  | "volume"
  | "expand"
  | "mapPin"
  | "arrowUp"
  | "arrowDown"
  | "grip"
  | "hardDrive"
  | "network"
  | "wallet"
  | "flag"
  | "book"
  | "terminal";

const ICON_PATHS: Record<IconName, string> = {
  cpu: `<rect x="6" y="6" width="12" height="12" rx="1"/><rect x="9.5" y="9.5" width="5" height="5"/><path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"/>`,
  battery: `<rect x="2" y="7" width="17" height="10" rx="1"/><path d="M21 10v4"/><path d="M6 10.5v3M10 10.5v3"/>`,
  bolt: `<polygon points="13 2 4 14 11 14 10 22 20 10 13 10 13 2"/>`,
  music: `<path d="M9 18V5l11-2v13"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>`,
  sun: `<circle cx="12" cy="12" r="4"/><path d="M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1L7 17M17 7l2.1-2.1"/>`,
  moon: `<path d="M20 14.5A8.5 8.5 0 0 1 9.5 4 7.5 7.5 0 1 0 20 14.5z"/>`,
  cloud: `<path d="M17.5 19H7a4.5 4.5 0 0 1-.4-9A5.5 5.5 0 0 1 17.2 8.8 3.8 3.8 0 0 1 17.5 19z"/>`,
  cloudRain: `<path d="M17.5 16H7a4 4 0 0 1-.4-8A5 5 0 0 1 16.5 7a3.5 3.5 0 0 1 1 9z"/><path d="M8.5 19l-1 3M12.5 19l-1 3M16.5 19l-1 3"/>`,
  snow: `<path d="M17.5 15.5H7a4 4 0 0 1-.4-8A5 5 0 0 1 16.5 6.5a3.5 3.5 0 0 1 1 9z"/><path d="M8 19h.01M12 20h.01M16 19h.01"/>`,
  storm: `<path d="M17.5 15.5H7a4 4 0 0 1-.4-8A5 5 0 0 1 16.5 6.5a3.5 3.5 0 0 1 1 9z"/><polyline points="13 15.5 10 19.5 13.5 19.5 11.5 22.5"/>`,
  mist: `<path d="M3 9h14M5 13h16M3 17h12"/>`,
  timer: `<circle cx="12" cy="13" r="8"/><path d="M12 9v4l2.5 2M9.5 2h5M12 2v3"/>`,
  clipboard: `<rect x="5" y="4" width="14" height="17" rx="1"/><path d="M9 4V2.5h6V4"/><path d="M8.5 10h7M8.5 14h5"/>`,
  folder: `<path d="M3 6.5h6l2 2H21v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-12z"/>`,
  file: `<path d="M6 2.5h8l5 5V21a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3.5a1 1 0 0 1 1-1z"/><path d="M14 2.5v5h5"/>`,
  fileText: `<path d="M6 2.5h8l5 5V21a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3.5a1 1 0 0 1 1-1z"/><path d="M14 2.5v5h5M9 12h6M9 16h4"/>`,
  image: `<rect x="3" y="4" width="18" height="16" rx="1"/><circle cx="8.5" cy="9.5" r="1.5"/><polyline points="21 16 15.5 11 5 20"/>`,
  pin: `<path d="M12 16v6M8 3h8l-1.5 6 2.5 3v2H7v-2l2.5-3L8 3z"/>`,
  settings: `<line x1="4" y1="6" x2="20" y2="6"/><circle cx="9" cy="6" r="2"/><line x1="4" y1="12" x2="20" y2="12"/><circle cx="15" cy="12" r="2"/><line x1="4" y1="18" x2="20" y2="18"/><circle cx="10" cy="18" r="2"/>`,
  collapse: `<polyline points="6 14 12 8 18 14"/><line x1="5" y1="18" x2="19" y2="18"/>`,
  burger: `<path d="M4 10a8 6 0 0 1 16 0H4z"/><path d="M3 13.5c1.5-.9 3 .9 4.5 0s3 .9 4.5 0 3 .9 4.5 0 3 .9 4.5 0"/><rect x="4" y="16" width="16" height="3" rx="1"/>`,
  refresh: `<polyline points="20 4 20 9 15 9"/><path d="M19.5 14a8 8 0 1 1-2.1-7.8L20 9"/>`,
  prev: `<line x1="6" y1="5" x2="6" y2="19"/><polygon points="18 5 9 12 18 19 18 5"/>`,
  play: `<polygon points="7 4 19 12 7 20 7 4"/>`,
  pause: `<rect x="6" y="4" width="4" height="16"/><rect x="14" y="4" width="4" height="16"/>`,
  next: `<line x1="18" y1="5" x2="18" y2="19"/><polygon points="6 5 15 12 6 19 6 5"/>`,
  check: `<polyline points="5 12.5 10 17 19 7"/>`,
  close: `<line x1="6" y1="6" x2="18" y2="18"/><line x1="18" y1="6" x2="6" y2="18"/>`,
  droplet: `<path d="M12 2.5C12 2.5 6 10 6 14.5a6 6 0 0 0 12 0C18 10 12 2.5 12 2.5z"/>`,
  activity: `<polyline points="2 12 6 12 9 5 14 19 17 12 22 12"/>`,
  alert: `<polygon points="12 3 22 20 2 20 12 3"/><line x1="12" y1="9" x2="12" y2="14"/><line x1="12" y1="17" x2="12.01" y2="17"/>`,
  spark: `<path d="M12 2l2.2 7.8L22 12l-7.8 2.2L12 22l-2.2-7.8L2 12l7.8-2.2L12 2z"/>`,
  headphones: `<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="4" height="6" rx="1"/><rect x="17" y="14" width="4" height="6" rx="1"/>`,
  mouse: `<rect x="6.5" y="3" width="11" height="18" rx="5.5"/><line x1="12" y1="7" x2="12" y2="11"/>`,
  keyboard: `<rect x="2" y="6" width="20" height="12" rx="1"/><path d="M6 10h1M10 10h1M14 10h1M18 10h1M7 14h10"/>`,
  gamepad: `<rect x="2.5" y="7" width="19" height="10" rx="3"/><path d="M7.5 10v4M5.5 12h4M15.5 11h.01M17.5 13h.01"/>`,
  watch: `<circle cx="12" cy="12" r="5"/><path d="M9 3h6l.5 4M9 21h6l.5-4M12 10v2l1.5 1"/>`,
  speaker: `<rect x="5" y="3" width="14" height="18" rx="1"/><circle cx="12" cy="14" r="3.5"/><line x1="12" y1="7" x2="12.01" y2="7"/>`,
  laptop: `<rect x="4" y="5" width="16" height="11" rx="1"/><path d="M2 18h20"/>`,
  themeLight: `<circle cx="12" cy="12" r="4"/><path d="M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6l1.4 1.4M17 17l1.4 1.4M5.6 18.4L7 17M17 7l1.4-1.4"/>`,
  themeDark: `<path d="M19.5 14A8 8 0 0 1 10 4.5a7 7 0 1 0 9.5 9.5z"/><path d="M17 4l.8 2.2L20 7l-2.2.8L17 10l-.8-2.2L14 7l2.2-.8L17 4z"/>`,
  chevronLeft: `<polyline points="15 18 9 12 15 6"/>`,
  chevronRight: `<polyline points="9 6 15 12 9 18"/>`,
  sunrise: `<path d="M12 3v5M5.2 10.2l2.1 2.1M18.8 10.2l-2.1 2.1M3 17h18M7 17a5 5 0 0 1 10 0"/>`,
  sunset: `<path d="M12 8V3M9.5 5.5L12 8l2.5-2.5M3 17h18M7 17a5 5 0 0 1 10 0"/>`,
  chair: `<path d="M7 4v8"/><path d="M6.5 12h10.5v2.5H6.5z"/><path d="M7.5 14.5v5.5M16.5 14.5v5.5"/>`,
  lyrics: `<path d="M4 6h10M4 10h8M4 14h6"/><circle cx="17.5" cy="15.5" r="2.5"/><path d="M20 15.5V7l-4 1"/>`,
  copy: `<rect x="9" y="9" width="11" height="11" rx="1.5"/><path d="M5 15H4a1.5 1.5 0 0 1-1.5-1.5V4A1.5 1.5 0 0 1 4 2.5h9.5A1.5 1.5 0 0 1 15 4v1"/>`,
  trash: `<polyline points="3 6 5 6 21 6"/><path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2"/><path d="M19 6l-1 14a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 6 20L5 6"/>`,
  externalLink: `<path d="M14 4h6v6"/><path d="M10 14L20 4"/><path d="M18 13v6a1.5 1.5 0 0 1-1.5 1.5H5.5A1.5 1.5 0 0 1 4 19V8A1.5 1.5 0 0 1 5.5 6.5H11"/>`,
  sliders: `<line x1="4" y1="21" x2="4" y2="14"/><line x1="4" y1="10" x2="4" y2="3"/><line x1="12" y1="21" x2="12" y2="12"/><line x1="12" y1="8" x2="12" y2="3"/><line x1="20" y1="21" x2="20" y2="16"/><line x1="20" y1="12" x2="20" y2="3"/><line x1="2" y1="14" x2="6" y2="14"/><line x1="10" y1="8" x2="14" y2="8"/><line x1="18" y1="16" x2="22" y2="16"/>`,
  info: `<circle cx="12" cy="12" r="9"/><line x1="12" y1="11" x2="12" y2="16"/><circle cx="12" cy="8" r="0.6" fill="currentColor"/>`,
  layout: `<rect x="3" y="4" width="18" height="16" rx="1.5"/><line x1="9" y1="4" x2="9" y2="20"/><line x1="9" y1="11" x2="21" y2="11"/>`,
  eye: `<path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6-10-6-10-6z"/><circle cx="12" cy="12" r="2.5"/>`,
  undo: `<polyline points="9 14 4 9 9 4"/><path d="M20 20v-7a4 4 0 0 0-4-4H4"/>`,
  volume: `<polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/>`,
  expand: `<polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" y1="3" x2="14" y2="10"/><line x1="3" y1="21" x2="10" y2="14"/>`,
  mapPin: `<path d="M12 21s-6-5.2-6-10a6 6 0 1 1 12 0c0 4.8-6 10-6 10z"/><circle cx="12" cy="11" r="2.2"/>`,
  arrowUp: `<polyline points="18 15 12 9 6 15"/>`,
  arrowDown: `<polyline points="6 9 12 15 18 9"/>`,
  grip: `<circle cx="9" cy="6" r="1.3" fill="currentColor" stroke="none"/><circle cx="15" cy="6" r="1.3" fill="currentColor" stroke="none"/><circle cx="9" cy="12" r="1.3" fill="currentColor" stroke="none"/><circle cx="15" cy="12" r="1.3" fill="currentColor" stroke="none"/><circle cx="9" cy="18" r="1.3" fill="currentColor" stroke="none"/><circle cx="15" cy="18" r="1.3" fill="currentColor" stroke="none"/>`,
  hardDrive: `<line x1="22" y1="12" x2="2" y2="12"/><path d="M5.45 5.11L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><line x1="6" y1="16" x2="6.01" y2="16"/><line x1="10" y1="16" x2="10.01" y2="16"/>`,
  network: `<circle cx="12" cy="12" r="9"/><path d="M2.5 12h19M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>`,
  wallet: `<rect x="2.5" y="5.5" width="19" height="13" rx="2"/><path d="M16 12h5.5M17.5 12h.01M6 5.5l9-2.5 2 2.5"/>`,
  flag: `<path d="M5 21V4"/><path d="M5 4h11l-2 4 2 4H5"/>`,
  book: `<path d="M4 5.5A2.5 2.5 0 0 1 6.5 3H20v16H6.5A2.5 2.5 0 0 0 4 21.5z"/><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/>`,
  terminal: `<rect x="3" y="4" width="18" height="16" rx="2"/><polyline points="7.5 10 10.5 12.5 7.5 15"/><line x1="12.5" y1="15" x2="16.5" y2="15"/>`,
};

export function icon(name: IconName, size = 14, className = ""): string {
  const cls = className ? ` class="np-icon ${className}"` : ` class="np-icon"`;
  return `<svg${cls} width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICON_PATHS[name]}</svg>`;
}
