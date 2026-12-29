import { Channel, invoke } from "@tauri-apps/api/core";
import { applyCachedBurgerTheme } from "../shared/theme";
import type { AppEvent, AppSnapshot, UpdateStatusDto } from "../shared/types";

applyCachedBurgerTheme();

const verEl = document.getElementById("upd-ver") as HTMLElement;
const notesEl = document.getElementById("upd-notes") as HTMLElement;
const statusEl = document.getElementById("upd-status") as HTMLElement;
const bytesEl = document.getElementById("upd-bytes") as HTMLElement;
const fillEl = document.getElementById("upd-fill") as HTMLElement;
const actionsEl = document.getElementById("upd-actions") as HTMLElement;
const btnRetry = document.getElementById("btn-retry") as HTMLButtonElement;
const btnQuit = document.getElementById("btn-quit") as HTMLButtonElement;

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function renderUpdate(upd?: UpdateStatusDto) {
  if (!upd) return;
  const cur = upd.current_version || "";
  const latest = upd.latest_version || "";
  verEl.textContent = latest ? `v${cur} → v${latest}` : `v${cur}`;
  notesEl.textContent = upd.release_notes?.trim() || "本次更新包含体验优化与问题修复。";

  statusEl.classList.remove("is-error");
  actionsEl.classList.remove("is-visible");
  fillEl.classList.remove("is-indeterminate");

  if (upd.status === "available" || upd.status === "checking") {
    statusEl.textContent = "发现新版本，即将开始自动下载…";
    bytesEl.textContent = upd.asset_size ? formatBytes(upd.asset_size) : "";
    fillEl.classList.add("is-indeterminate");
    btnRetry.disabled = false;
  } else if (upd.status === "downloading") {
    const total = upd.total_bytes || upd.asset_size || 0;
    const dl = upd.downloaded_bytes || 0;
    const pct = total > 0 ? Math.min(100, Math.round((dl / total) * 100)) : 0;
    statusEl.textContent = total > 0 ? `正在下载更新包 (${pct}%)…` : "正在下载更新包…";
    bytesEl.textContent =
      total > 0 ? `${formatBytes(dl)} / ${formatBytes(total)}` : formatBytes(dl);
    if (total > 0) {
      fillEl.style.width = `${pct}%`;
    } else {
      fillEl.classList.add("is-indeterminate");
    }
    btnRetry.disabled = true;
  } else if (upd.status === "installing") {
    statusEl.textContent = "下载完成，正在安装并自动重启…";
    const total = upd.total_bytes || upd.downloaded_bytes || 0;
    bytesEl.textContent = total > 0 ? formatBytes(total) : "";
    fillEl.style.width = "100%";
    btnRetry.disabled = true;
  } else if (upd.status === "error") {
    statusEl.textContent = upd.error ? `更新失败：${upd.error}` : "更新失败，请检查网络后重试。";
    statusEl.classList.add("is-error");
    bytesEl.textContent = "";
    fillEl.style.width = "0%";
    actionsEl.classList.add("is-visible");
    btnRetry.disabled = false;
  }
}

btnRetry.addEventListener("click", () => {
  btnRetry.disabled = true;
  statusEl.classList.remove("is-error");
  statusEl.textContent = "正在重试下载更新包…";
  fillEl.classList.add("is-indeterminate");
  void invoke("download_and_install_update").catch((err) => {
    statusEl.textContent = `重试失败：${String(err)}`;
    statusEl.classList.add("is-error");
    btnRetry.disabled = false;
  });
});

btnQuit.addEventListener("click", () => {
  void invoke("quit_app");
});

async function main() {
  const ch = new Channel<AppEvent>();
  ch.onmessage = (ev) => {
    if (ev.type === "update_status_changed") {
      renderUpdate(ev.payload);
    }
  };
  const snap = await invoke<AppSnapshot>("subscribe_events", { onEvent: ch });
  renderUpdate(snap.update);
}

main().catch((err) => {
  statusEl.textContent = `初始化失败：${String(err)}`;
  statusEl.classList.add("is-error");
  actionsEl.classList.add("is-visible");
});
