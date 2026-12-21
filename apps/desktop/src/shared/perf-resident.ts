import type { PerfBarStyle, PerfMetricId, SysinfoPayload } from "./types";

export interface PerfMetricMeta {
  id: PerfMetricId;
  label: string;
  shortLabel: string;
  rateSymbol?: string;
  color: string;
  rateGroup?: "net" | "disk";
}

export const PERF_METRICS: PerfMetricMeta[] = [
  { id: "cpu", label: "CPU", shortLabel: "CPU", color: "#5CA0F0" },
  { id: "gpu", label: "GPU", shortLabel: "GPU", color: "#9E8DF0" },
  { id: "ram", label: "内存", shortLabel: "MEM", color: "#D9A441" },
  { id: "vram", label: "显存", shortLabel: "VRAM", color: "#C084FC" },
  { id: "gpu_temp", label: "显卡温度", shortLabel: "GPU", color: "#F97316" },
  {
    id: "upload",
    label: "上传",
    shortLabel: "↑",
    rateSymbol: "↑",
    color: "#38BDF8",
    rateGroup: "net",
  },
  {
    id: "download",
    label: "下载",
    shortLabel: "↓",
    rateSymbol: "↓",
    color: "#34D399",
    rateGroup: "net",
  },
  {
    id: "read",
    label: "磁盘读",
    shortLabel: "读",
    rateSymbol: "读",
    color: "#60A5FA",
    rateGroup: "disk",
  },
  {
    id: "write",
    label: "磁盘写",
    shortLabel: "写",
    rateSymbol: "写",
    color: "#FB7185",
    rateGroup: "disk",
  },
];

export const DEFAULT_PERF_CUSTOM_METRICS: PerfMetricId[] = ["cpu", "gpu", "ram"];
export const DEFAULT_PERF_METRIC_ORDER: PerfMetricId[] = PERF_METRICS.map((m) => m.id);

export interface PerfBarStyleMeta {
  id: PerfBarStyle;
  label: string;
  summary: string;
  hint: string;
}

export const PERF_BAR_STYLES: PerfBarStyleMeta[] = [
  {
    id: "custom",
    label: "自由搭配",
    summary: "自选指标和顺序",
    hint: "",
  },
  {
    id: "gauges",
    label: "三联环",
    summary: "CPU、显卡、内存",
    hint: "依次显示 CPU、显卡和内存占用率。",
  },
  {
    id: "cores",
    label: "核心点阵",
    summary: "每个逻辑处理器一列灯",
    hint: "显示处理器占用率，每个逻辑处理器一根柱，按负载升高；核心较多时相邻的合成一根。",
  },
  {
    id: "pulse",
    label: "CPU 脉冲",
    summary: "占用率与负载曲线",
    hint: "显示 CPU 占用率和最近 16 秒的负载曲线。",
  },
  {
    id: "network",
    label: "上下行",
    summary: "上传与下载速度",
    hint: "分别显示物理网卡的上传与下载速度。",
  },
  {
    id: "dashboard",
    label: "综合监测",
    summary: "负载、网速与磁盘",
    hint: "横向并排显示负载曲线、三项占用率、网速和磁盘读写；侧边停靠时同样的内容竖着排。",
  },
];

const METRIC_BY_ID = new Map<PerfMetricId, PerfMetricMeta>(PERF_METRICS.map((m) => [m.id, m]));

const SAMPLE_PREVIEW_DATA: SysinfoPayload = {
  cpu_percent: 34,
  memory_used_mb: 18432,
  memory_total_mb: 32768,
  memory_percent: 56,
  timestamp_ms: 0,
  cpu_cores: [24, 48, 30, 66, 18, 42, 54, 28, 36, 60, 22, 40, 50, 32, 44, 26],
  cpu_history: [22, 26, 24, 30, 38, 32, 28, 36, 44, 40, 35, 31, 37, 42, 36, 34],
  gpu_percent: 28,
  gpu_temp_c: 52,
  gpu_vram_used_mb: 3276,
  gpu_vram_total_mb: 8192,
  disk_read_kbps: 1480,
  disk_write_kbps: 420,
  net_rx_kbps: 2450,
  net_tx_kbps: 380,
};

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function formatRateCompact(kbps: number | undefined, compactUnit = false): string {
  const v = Math.max(0, kbps ?? 0);
  const unitSuffix = compactUnit ? "" : "/s";
  if (v >= 1024 * 1024) {
    const gbps = v / (1024 * 1024);
    return `${gbps >= 10 ? gbps.toFixed(0) : gbps.toFixed(1)}G${unitSuffix}`;
  }
  if (v >= 1024) {
    const mbps = v / 1024;
    return `${mbps >= 10 ? mbps.toFixed(0) : mbps.toFixed(1)}M${unitSuffix}`;
  }
  return `${Math.round(v)}K${unitSuffix}`;
}

function formatMetricValue(id: PerfMetricId, data: SysinfoPayload, compact: boolean): string {
  switch (id) {
    case "cpu":
      return `${Math.round(data.cpu_percent)}%`;
    case "gpu":
      return data.gpu_percent != null ? `${Math.round(data.gpu_percent)}%` : "—";
    case "ram":
      return `${Math.round(data.memory_percent)}%`;
    case "vram": {
      const used = data.gpu_vram_used_mb;
      const total = data.gpu_vram_total_mb;
      if (used != null && total != null && total > 0) {
        return `${Math.round((used / total) * 100)}%`;
      }
      if (used != null) {
        return used >= 1024 ? `${(used / 1024).toFixed(1)}G` : `${Math.round(used)}M`;
      }
      return "—";
    }
    case "gpu_temp":
      return data.gpu_temp_c != null ? `${Math.round(data.gpu_temp_c)}°C` : "—";
    case "upload":
      return formatRateCompact(data.net_tx_kbps, compact);
    case "download":
      return formatRateCompact(data.net_rx_kbps, compact);
    case "read":
      return formatRateCompact(data.disk_read_kbps, compact);
    case "write":
      return formatRateCompact(data.disk_write_kbps, compact);
  }
}

export function normalizePerfMetricOrder(order?: string[]): PerfMetricId[] {
  const valid = new Set<string>(DEFAULT_PERF_METRIC_ORDER);
  const next: PerfMetricId[] = [];
  for (const id of order ?? []) {
    if (valid.has(id) && !next.includes(id as PerfMetricId)) {
      next.push(id as PerfMetricId);
    }
  }
  for (const id of DEFAULT_PERF_METRIC_ORDER) {
    if (!next.includes(id)) next.push(id);
  }
  return next;
}

export function groupCustomMetrics(
  selectedIds: string[],
  order: string[] | undefined,
  pairAll: boolean
): [PerfMetricMeta, PerfMetricMeta | null][] {
  const selected = new Set(selectedIds);
  const ordered = normalizePerfMetricOrder(order)
    .filter((id) => selected.has(id))
    .map((id) => METRIC_BY_ID.get(id)!)
    .filter(Boolean);

  const cols: [PerfMetricMeta, PerfMetricMeta | null][] = [];
  let i = 0;
  while (i < ordered.length) {
    const first = ordered[i];
    const next = ordered[i + 1];
    if (pairAll && next) {
      cols.push([first, next]);
      i += 2;
    } else if (next && first.rateGroup && first.rateGroup === next.rateGroup) {
      cols.push([first, next]);
      i += 2;
    } else {
      cols.push([first, null]);
      i += 1;
    }
  }
  return cols;
}

function buildMiniGaugeHtml(
  letter: string,
  pct: number | null | undefined,
  color: string,
  isSide: boolean
): string {
  const valid = pct != null && Number.isFinite(pct);
  const v = valid ? clamp(pct!, 0, 100) : 0;
  const r = 6.2;
  const circ = 2 * Math.PI * r;
  const offset = circ * (1 - v / 100);
  const txt = valid ? `${Math.round(v)}%` : "—";
  const ring = `<span class="perf-cap-ring-wrap" title="${letter} ${txt}">
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="8" cy="8" r="${r}" fill="none" stroke="rgba(128,128,128,0.28)" stroke-width="2"></circle>
      <circle cx="8" cy="8" r="${r}" fill="none" stroke="${color}" stroke-width="2" stroke-linecap="round"
        stroke-dasharray="${circ.toFixed(2)}" stroke-dashoffset="${offset.toFixed(2)}"
        transform="rotate(-90 8 8)"></circle>
    </svg>
    <span class="perf-cap-ring-letter" style="color:${color}">${letter}</span>
  </span>`;
  return `<span class="perf-cap-gauge${isSide ? " is-side" : ""}">${ring}<span class="perf-cap-gauge-val">${txt}</span></span>`;
}

function buildPulseSvg(history: number[] | undefined, width: number, height: number): string {
  const pts = (history && history.length > 0 ? history : [15, 22, 18, 28, 24, 32]).slice(-16);
  const n = pts.length;
  const padY = 2;
  const innerH = Math.max(4, height - padY * 2);
  const coords = pts.map((val, idx) => {
    const x = n <= 1 ? width : (idx / (n - 1)) * (width - 3);
    const y = padY + innerH * (1 - clamp(val, 0, 100) / 100);
    return { x, y };
  });
  const poly = coords.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
  const last = coords[coords.length - 1];
  const area = `0,${height} ${poly} ${last.x.toFixed(1)},${height}`;
  return `<svg class="perf-cap-pulse-svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" aria-hidden="true">
    <line x1="0" y1="${height - 1}" x2="${width}" y2="${height - 1}" stroke="rgba(128,128,128,0.25)" stroke-width="1"></line>
    <polygon points="${area}" fill="rgba(92,160,240,0.22)"></polygon>
    <polyline points="${poly}" fill="none" stroke="#5CA0F0" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"></polyline>
    <circle cx="${last.x.toFixed(1)}" cy="${last.y.toFixed(1)}" r="1.8" fill="#5CA0F0"></circle>
  </svg>`;
}

function groupCoreValues(cores: number[] | undefined, maxBars: number): number[] {
  const list = cores && cores.length > 0 ? cores : [25, 42, 34, 58, 22, 46, 38, 30];
  if (list.length <= maxBars) return list;
  const out: number[] = [];
  const step = list.length / maxBars;
  for (let i = 0; i < maxBars; i++) {
    const start = Math.floor(i * step);
    const end = Math.max(start + 1, Math.floor((i + 1) * step));
    let peak = 0;
    for (let j = start; j < end && j < list.length; j++) {
      if (list[j] > peak) peak = list[j];
    }
    out.push(peak);
  }
  return out;
}

function buildCoresSvg(cores: number[] | undefined, maxBars: number, width: number, height: number): string {
  const bars = groupCoreValues(cores, maxBars);
  const count = Math.max(1, bars.length);
  const gap = 1.5;
  const barW = Math.max(1.8, (width - gap * (count - 1)) / count);
  const rects = bars
    .map((val, idx) => {
      const pct = clamp(val, 0, 100);
      const h = Math.max(2.2, (pct / 100) * (height - 2));
      const x = idx * (barW + gap);
      const y = height - h;
      const color = pct >= 85 ? "#F87171" : pct >= 55 ? "#FBBF24" : "#5CA0F0";
      return `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${h.toFixed(1)}" rx="0.8" fill="${color}"></rect>`;
    })
    .join("");
  return `<svg class="perf-cap-cores-svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" aria-hidden="true">${rects}</svg>`;
}

function buildRatePairHtml(
  first: PerfMetricMeta,
  second: PerfMetricMeta,
  data: SysinfoPayload,
  isSide: boolean
): string {
  const row = (m: PerfMetricMeta) => {
    const sym = escapeHtml(m.rateSymbol ?? m.shortLabel);
    const val = escapeHtml(formatMetricValue(m.id, data, isSide));
    return `<span class="perf-cap-pair-row">
      <span class="perf-cap-pair-lbl" style="color:${m.color}">${sym}</span>
      <span class="perf-cap-pair-val">${val}</span>
    </span>`;
  };
  return `<span class="perf-cap-pair${isSide ? " is-side" : ""}">${row(first)}${row(second)}</span>`;
}

export function renderPerfBarHtml(
  style: PerfBarStyle,
  rawData: SysinfoPayload | undefined,
  opts: {
    customMetrics?: string[];
    metricOrder?: string[];
    ringMetrics?: string[];
    isSide: boolean;
    preview?: boolean;
  }
): string {
  const data = rawData ?? (opts.preview ? SAMPLE_PREVIEW_DATA : undefined);
  if (!data) return "";

  const isSide = opts.isSide;
  const customMetrics = opts.customMetrics ?? DEFAULT_PERF_CUSTOM_METRICS;
  const metricOrder = opts.metricOrder ?? DEFAULT_PERF_METRIC_ORDER;
  const ringSet = new Set(opts.ringMetrics ?? []);

  const metricPct = (id: PerfMetricId): number | null | undefined => {
    if (id === "cpu") return data.cpu_percent;
    if (id === "gpu") return data.gpu_percent;
    if (id === "ram") return data.memory_percent;
    if (id === "vram") {
      if (data.gpu_vram_used_mb != null && data.gpu_vram_total_mb && data.gpu_vram_total_mb > 0) {
        return (data.gpu_vram_used_mb / data.gpu_vram_total_mb) * 100;
      }
      return null;
    }
    return undefined;
  };

  switch (style) {
    case "custom": {
      if (customMetrics.length === 0) {
        return opts.preview ? `<span class="perf-cap-empty-dot"></span>` : "";
      }
      const pairAll = !isSide && customMetrics.length > 3;
      const cols = groupCustomMetrics(customMetrics, metricOrder, pairAll);
      const inner = cols
        .map(([first, second]) => {
          if (second) {
            return buildRatePairHtml(first, second, data, isSide);
          }
          if (ringSet.has(first.id)) {
            const pct = metricPct(first.id);
            if (pct !== undefined) {
              const letter = first.id === "vram" ? "V" : first.shortLabel.charAt(0);
              return buildMiniGaugeHtml(letter, pct, first.color, isSide);
            }
          }
          const lbl = escapeHtml(first.shortLabel);
          const val = escapeHtml(formatMetricValue(first.id, data, isSide));
          return `<span class="perf-cap-col${isSide ? " is-side" : ""}${first.rateGroup ? " is-rate" : ""}">
            <span class="perf-cap-col-lbl" style="color:${first.color}">${lbl}</span>
            <span class="perf-cap-col-val">${val}</span>
          </span>`;
        })
        .join("");
      return `<span class="perf-cap-bar is-custom${isSide ? " is-side" : ""}">${inner}</span>`;
    }

    case "gauges": {
      const g1 = buildMiniGaugeHtml("C", data.cpu_percent, "#5CA0F0", isSide);
      const g2 = buildMiniGaugeHtml("G", data.gpu_percent, "#9E8DF0", isSide);
      const g3 = buildMiniGaugeHtml("M", data.memory_percent, "#D9A441", isSide);
      return `<span class="perf-cap-bar is-gauges${isSide ? " is-side" : ""}">${g1}${g2}${g3}</span>`;
    }

    case "cores": {
      const cpuVal = `${Math.round(data.cpu_percent)}%`;
      const svg = buildCoresSvg(data.cpu_cores, isSide ? 6 : 16, isSide ? 26 : 56, isSide ? 14 : 18);
      return `<span class="perf-cap-bar is-cores${isSide ? " is-side" : ""}">
        <span class="perf-cap-col${isSide ? " is-side" : ""}">
          <span class="perf-cap-col-lbl" style="color:#5CA0F0">CPU</span>
          <span class="perf-cap-col-val">${cpuVal}</span>
        </span>
        ${svg}
      </span>`;
    }

    case "pulse": {
      const cpuVal = `${Math.round(data.cpu_percent)}%`;
      const svg = buildPulseSvg(data.cpu_history, isSide ? 28 : 40, isSide ? 14 : 16);
      return `<span class="perf-cap-bar is-pulse${isSide ? " is-side" : ""}">
        <span class="perf-cap-col${isSide ? " is-side" : ""}">
          <span class="perf-cap-col-lbl" style="color:#5CA0F0">CPU</span>
          <span class="perf-cap-col-val">${cpuVal}</span>
        </span>
        ${svg}
      </span>`;
    }

    case "network": {
      const up = METRIC_BY_ID.get("upload")!;
      const dn = METRIC_BY_ID.get("download")!;
      return `<span class="perf-cap-bar is-network${isSide ? " is-side" : ""}">${buildRatePairHtml(up, dn, data, isSide)}</span>`;
    }

    case "dashboard": {
      const spark = buildPulseSvg(data.cpu_history, isSide ? 28 : 26, isSide ? 12 : 15);
      const g1 = buildMiniGaugeHtml("C", data.cpu_percent, "#5CA0F0", isSide);
      const g2 = buildMiniGaugeHtml("G", data.gpu_percent, "#9E8DF0", isSide);
      const g3 = buildMiniGaugeHtml("M", data.memory_percent, "#D9A441", isSide);
      const netPair = buildRatePairHtml(METRIC_BY_ID.get("upload")!, METRIC_BY_ID.get("download")!, data, isSide);
      const diskPair = buildRatePairHtml(METRIC_BY_ID.get("read")!, METRIC_BY_ID.get("write")!, data, isSide);
      const sep = isSide ? `<span class="perf-cap-sep-h"></span>` : "";
      return `<span class="perf-cap-bar is-dashboard${isSide ? " is-side" : ""}">${spark}${sep}${g1}${g2}${g3}${sep}${netPair}${diskPair}</span>`;
    }
  }
}
