pub mod common;
pub mod crypto;
pub mod providers_api;
pub mod providers_local;
pub mod providers_web;

use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use common::{atomic_write_bytes, now_ms, service_group, FetchError, StoredAccount};
use crypto::{random_hex, sha256_hex, vault_delete, vault_write};
use hanbao_core::{
    AiQuotaAccountDto, AiQuotaDiscoveredDto, AiQuotaPayload, AiQuotaSnapshotDto, ModuleCategory,
    ModuleManifest,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct QuotaConfigFile {
    selected_id: String,
    colors: HashMap<String, String>,
    relay_icons: HashMap<String, String>,
    balance_decimals: Option<u8>,
    accounts: Vec<StoredAccount>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct QuotaCacheFile {
    snapshots: HashMap<String, AiQuotaSnapshotDto>,
}

#[derive(Debug, Clone, Default)]
struct RuntimeAccountState {
    status: String,
    error: Option<String>,
    refreshing: bool,
    cooldown_until: Option<Instant>,
    snapshot: Option<AiQuotaSnapshotDto>,
}

struct InnerState {
    base_dir: PathBuf,
    config: QuotaConfigFile,
    runtime: HashMap<String, RuntimeAccountState>,
    force_refresh_ids: HashSet<String>,
    force_refresh_all: bool,
}

pub struct AiQuotaModule {
    inner: Arc<Mutex<InnerState>>,
    wake: Arc<Notify>,
}

fn default_base_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|ad| PathBuf::from(ad).join("hanbao"))
        .unwrap_or_else(|| std::env::temp_dir().join("hanbao"))
}

impl AiQuotaModule {
    pub fn new(storage_dir: Option<PathBuf>) -> Self {
        let base_dir = storage_dir.unwrap_or_else(default_base_dir);
        let mut inner = InnerState {
            base_dir: base_dir.clone(),
            config: QuotaConfigFile::default(),
            runtime: HashMap::new(),
            force_refresh_ids: HashSet::new(),
            force_refresh_all: false,
        };
        inner.load_from_disk();
        Self {
            inner: Arc::new(Mutex::new(inner)),
            wake: Arc::new(Notify::new()),
        }
    }

    pub fn current_payload(&self) -> AiQuotaPayload {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.build_payload()
    }

    fn emit_current(&self, ctx: &ModuleContext) {
        let payload = self.current_payload();
        if let Ok(val) = serde_json::to_value(&payload) {
            ctx.emit_data("ai-quota", val);
        }
    }

    pub fn discover_local(&self) -> Vec<AiQuotaDiscoveredDto> {
        let existing_slots: HashSet<String> = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .config
                .accounts
                .iter()
                .filter_map(|a| a.slot.clone())
                .collect()
        };
        let mut items = Vec::new();
        items.extend(providers_local::discover_codex(&existing_slots));
        items.extend(providers_local::discover_claude(&existing_slots));
        items.extend(providers_local::discover_kimi(&existing_slots));
        items.extend(providers_local::discover_kiro(&existing_slots));
        items.extend(providers_local::discover_antigravity(&existing_slots));
        items.extend(providers_web::discover_workbuddy(&existing_slots));
        items.extend(providers_web::discover_grok_bot(&existing_slots));
        items.extend(providers_web::discover_doubao(&existing_slots));
        items
    }

    pub fn install_claude_hook(&self, config_dir: Option<&str>) -> Result<String, String> {
        providers_local::install_claude_statusline(config_dir)
    }

    pub fn add_account(
        &self,
        ctx: &ModuleContext,
        input: serde_json::Value,
    ) -> Result<AiQuotaAccountDto, String> {
        let base_dir = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.base_dir.clone()
        };

        let raw_provider = input
            .get("provider")
            .and_then(|v| v.as_str())
            .ok_or("缺少 provider")?
            .trim()
            .to_string();
        let req_alias = input
            .get("alias")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut provider = raw_provider.clone();
        let mut source = input
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let mut slot = input
            .get("slot")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut default_alias = provider_default_alias(&provider).to_string();
        let mut initial_snapshot: Option<AiQuotaSnapshotDto> = None;

        match provider.as_str() {
            "codex" | "claude" | "kimi" | "kiro" | "antigravity" => {
                if source.is_empty() {
                    let existing: HashSet<String> = HashSet::new();
                    let found = match provider.as_str() {
                        "codex" => providers_local::discover_codex(&existing),
                        "claude" => providers_local::discover_claude(&existing),
                        "kimi" => providers_local::discover_kimi(&existing),
                        "kiro" => providers_local::discover_kiro(&existing),
                        "antigravity" => providers_local::discover_antigravity(&existing),
                        _ => Vec::new(),
                    };
                    let first = found
                        .into_iter()
                        .next()
                        .ok_or_else(|| format!("本机未检测到 {} 凭证或程序", default_alias))?;
                    source = first.source;
                    if slot.is_none() {
                        slot = Some(first.slot);
                    }
                    default_alias = first.alias;
                }
                if slot.is_none() {
                    slot = Some(format!(
                        "{}-{}",
                        provider,
                        &sha256_hex(source.as_bytes())[..20]
                    ));
                }
            }
            "deepseek" | "opencode_go" | "minimax" | "glm" => {
                let api_key = input
                    .get("api_key")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("请输入 API Key")?;
                if matches!(provider.as_str(), "minimax" | "glm") {
                    let region = input
                        .get("region")
                        .and_then(|v| v.as_str())
                        .unwrap_or("cn");
                    source = if region.eq_ignore_ascii_case("global") {
                        "global".to_string()
                    } else {
                        "cn".to_string()
                    };
                }
                let s = format!("{}-{}", provider, &sha256_hex(api_key.as_bytes())[..22]);
                let payload = serde_json::json!({ "api_key": api_key });
                vault_write(&base_dir, &s, &serde_json::to_vec(&payload).unwrap())?;
                slot = Some(s);
            }
            "relay_auto" | "relay_general" | "new_api" | "sub2api" | "one_api" => {
                let base_url = input
                    .get("base_url")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("请输入中转站地址 (https://...)")?
                    .trim_end_matches('/')
                    .to_string();
                source = base_url.clone();

                let access_token = input
                    .get("access_token")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let user_id = input
                    .get("user_id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let api_key = input
                    .get("api_key")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                if provider == "new_api" && access_token.is_some() && user_id.is_some() {
                    let s = format!("relay-{}", random_hex(12));
                    let payload = serde_json::json!({
                        "access_token": access_token.unwrap(),
                        "user_id": user_id.unwrap(),
                    });
                    vault_write(&base_dir, &s, &serde_json::to_vec(&payload).unwrap())?;
                    slot = Some(s);
                } else {
                    let key = api_key.ok_or("请输入 API Key")?;
                    if provider == "relay_auto" {
                        let (detected, snap) =
                            providers_api::detect_relay_protocol(&base_url, key)?;
                        provider = detected;
                        initial_snapshot = Some(snap);
                    }
                    let s = format!("relay-{}", random_hex(12));
                    let payload = serde_json::json!({ "api_key": key });
                    vault_write(&base_dir, &s, &serde_json::to_vec(&payload).unwrap())?;
                    slot = Some(s);
                }
                default_alias = extract_host_alias(&base_url);
            }
            "relay_custom" => {
                let base_url = input
                    .get("base_url")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("请输入站点地址")?
                    .trim_end_matches('/')
                    .to_string();
                source = base_url.clone();
                let s = format!("relay-{}", random_hex(12));
                let payload = serde_json::json!({
                    "api_key": input.get("api_key").and_then(|v| v.as_str()).unwrap_or("").trim(),
                    "url": input.get("url").and_then(|v| v.as_str()).unwrap_or(""),
                    "method": input.get("method").and_then(|v| v.as_str()).unwrap_or("GET"),
                    "headers": input.get("headers").cloned().unwrap_or_else(|| serde_json::json!({})),
                    "body": input.get("body").and_then(|v| v.as_str()).unwrap_or(""),
                    "remaining_path": input.get("remaining_path").and_then(|v| v.as_str()).unwrap_or(""),
                    "total_path": input.get("total_path").and_then(|v| v.as_str()).unwrap_or(""),
                    "used_path": input.get("used_path").and_then(|v| v.as_str()).unwrap_or(""),
                    "unit": input.get("unit").and_then(|v| v.as_str()).unwrap_or("USD"),
                    "plan_path": input.get("plan_path").and_then(|v| v.as_str()).unwrap_or(""),
                });
                vault_write(&base_dir, &s, &serde_json::to_vec(&payload).unwrap())?;
                slot = Some(s);
                default_alias = extract_host_alias(&base_url);
            }
            "gemini" => {
                let email = input
                    .get("email")
                    .and_then(|v| v.as_str())
                    .ok_or("请输入 Google 邮箱")?;
                let cookie = input
                    .get("cookie")
                    .and_then(|v| v.as_str())
                    .ok_or("请粘贴 Gemini Cookie")?;
                let (clean_email, s) =
                    providers_web::save_gemini_cookie(&base_dir, email, cookie)?;
                source = clean_email.clone();
                slot = Some(s);
                default_alias = clean_email;
            }
            "doubao" => {
                let import_local = input
                    .get("import_local")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let cookie_str = if import_local {
                    providers_web::import_doubao_local_cookie()?.0
                } else {
                    input
                        .get("cookie")
                        .and_then(|v| v.as_str())
                        .ok_or("请粘贴豆包 Cookie 或点击从客户端导入")?
                        .to_string()
                };
                let (src, s) = providers_web::save_doubao_cookie(&base_dir, &cookie_str)?;
                source = src;
                slot = Some(s);
            }
            "workbuddy" => {
                let (alias, s) = providers_web::import_workbuddy_local(&base_dir)?;
                source = "local".to_string();
                slot = Some(s);
                default_alias = alias;
            }
            "grok_bot" => {
                if source.is_empty() {
                    let found = providers_web::discover_grok_bot(&HashSet::new());
                    let first = found
                        .into_iter()
                        .next()
                        .ok_or("未找到本地 Grok Bot 凭证，请使用浏览器 OAuth 登录")?;
                    source = first.source;
                    slot = Some(first.slot);
                    default_alias = first.alias;
                }
            }
            other => return Err(format!("不支持的 AI 服务商: {}", other)),
        }

        let acc_id = format!("{}-{}", provider, random_hex(6));
        let account = StoredAccount {
            id: acc_id.clone(),
            provider: provider.clone(),
            alias: req_alias.unwrap_or(default_alias),
            source,
            slot,
            enabled: true,
            pinned: true,
        };

        let dto = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref acc_slot) = account.slot {
                if let Some(dup) = guard
                    .config
                    .accounts
                    .iter()
                    .find(|a| a.provider == account.provider && a.slot.as_deref() == Some(acc_slot))
                {
                    let dup_id = dup.id.clone();
                    guard.config.selected_id = dup_id.clone();
                    guard.force_refresh_ids.insert(dup_id.clone());
                    guard.save_config();
                    self.wake.notify_one();
                    return guard
                        .build_account_dto(&dup_id)
                        .ok_or_else(|| "账号查找失败".to_string());
                }
            }
            guard.config.accounts.push(account);
            guard.config.selected_id = acc_id.clone();
            if let Some(snap) = initial_snapshot {
                guard.runtime.insert(
                    acc_id.clone(),
                    RuntimeAccountState {
                        status: "ok".to_string(),
                        error: None,
                        refreshing: false,
                        cooldown_until: None,
                        snapshot: Some(snap),
                    },
                );
                guard.save_cache();
            } else {
                guard.force_refresh_ids.insert(acc_id.clone());
            }
            guard.save_config();
            guard
                .build_account_dto(&acc_id)
                .ok_or_else(|| "创建账号失败".to_string())?
        };

        self.emit_current(ctx);
        self.wake.notify_one();
        Ok(dto)
    }

    pub fn start_oauth_blocking(
        &self,
        ctx: &ModuleContext,
        provider: &str,
        alias: Option<String>,
    ) -> Result<AiQuotaAccountDto, String> {
        let base_dir = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.base_dir.clone()
        };
        let (default_alias, slot) = match provider {
            "workbuddy" => providers_web::start_workbuddy_oauth_blocking(&base_dir)?,
            "grok_bot" => providers_web::start_grok_oauth_blocking(&base_dir)?,
            other => return Err(format!("{} 不支持 OAuth 登录", other)),
        };

        let acc_id = format!("{}-{}", provider, random_hex(6));
        let account = StoredAccount {
            id: acc_id.clone(),
            provider: provider.to_string(),
            alias: alias.filter(|s| !s.trim().is_empty()).unwrap_or(default_alias),
            source: String::new(),
            slot: Some(slot),
            enabled: true,
            pinned: true,
        };

        let dto = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.config.accounts.push(account);
            guard.config.selected_id = acc_id.clone();
            guard.force_refresh_ids.insert(acc_id.clone());
            guard.save_config();
            guard
                .build_account_dto(&acc_id)
                .ok_or_else(|| "OAuth 创建账号失败".to_string())?
        };
        self.emit_current(ctx);
        self.wake.notify_one();
        Ok(dto)
    }

    pub fn update_account(
        &self,
        ctx: &ModuleContext,
        id: &str,
        patch: serde_json::Value,
    ) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let acc = guard
                .config
                .accounts
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or_else(|| format!("未找到账号 {}", id))?;
            if let Some(alias) = patch.get("alias").and_then(|v| v.as_str()) {
                let clean = alias.trim();
                if !clean.is_empty() {
                    acc.alias = clean.to_string();
                }
            }
            let mut enabled_turned_on = false;
            if let Some(en) = patch.get("enabled").and_then(|v| v.as_bool()) {
                if !acc.enabled && en {
                    enabled_turned_on = true;
                }
                acc.enabled = en;
            }
            if let Some(pin) = patch.get("pinned").and_then(|v| v.as_bool()) {
                acc.pinned = pin;
            }
            if let Some(accent) = patch.get("accent").and_then(|v| v.as_str()) {
                guard
                    .config
                    .colors
                    .insert(id.to_string(), accent.to_string());
            }
            if let Some(ricon) = patch.get("relay_icon").and_then(|v| v.as_str()) {
                guard
                    .config
                    .relay_icons
                    .insert(id.to_string(), ricon.to_string());
            }
            if enabled_turned_on {
                if let Some(rt) = guard.runtime.get_mut(id) {
                    rt.cooldown_until = None;
                }
                guard.force_refresh_ids.insert(id.to_string());
            }
            guard.save_config();
        }
        self.emit_current(ctx);
        self.wake.notify_one();
        Ok(())
    }

    pub fn remove_account(&self, ctx: &ModuleContext, id: &str) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let idx = guard
                .config
                .accounts
                .iter()
                .position(|a| a.id == id)
                .ok_or_else(|| format!("未找到账号 {}", id))?;
            let removed = guard.config.accounts.remove(idx);
            guard.config.colors.remove(id);
            guard.config.relay_icons.remove(id);
            guard.runtime.remove(id);
            guard.force_refresh_ids.remove(id);

            if guard.config.selected_id == id {
                guard.config.selected_id = guard
                    .config
                    .accounts
                    .first()
                    .map(|a| a.id.clone())
                    .unwrap_or_default();
            }

            if let Some(ref slot) = removed.slot {
                let still_used = guard
                    .config
                    .accounts
                    .iter()
                    .any(|a| a.slot.as_deref() == Some(slot));
                if !still_used {
                    vault_delete(&guard.base_dir, slot);
                }
            }
            guard.save_config();
            guard.save_cache();
        }
        self.emit_current(ctx);
        Ok(())
    }

    pub fn set_balance_decimals(
        &self,
        ctx: &ModuleContext,
        decimals: Option<u8>,
    ) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.config.balance_decimals = decimals.map(|d| d.min(4));
            guard.save_config();
        }
        self.emit_current(ctx);
        Ok(())
    }

    pub fn reorder_accounts(&self, ctx: &ModuleContext, ids: &[String]) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let rank: HashMap<&str, usize> = ids
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), i))
                .collect();
            guard
                .config
                .accounts
                .sort_by_key(|a| rank.get(a.id.as_str()).copied().unwrap_or(usize::MAX));
            guard.save_config();
        }
        self.emit_current(ctx);
        Ok(())
    }

    pub fn select_account(&self, ctx: &ModuleContext, id: &str) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.config.accounts.iter().any(|a| a.id == id) {
                return Err("账号不存在".to_string());
            }
            guard.config.selected_id = id.to_string();
            guard.save_config();
        }
        self.emit_current(ctx);
        Ok(())
    }

    pub fn trigger_refresh(&self, ctx: &ModuleContext, account_id: Option<String>) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(id) = account_id {
                if let Some(rt) = guard.runtime.get_mut(&id) {
                    rt.cooldown_until = None;
                }
                guard.force_refresh_ids.insert(id);
            } else {
                for rt in guard.runtime.values_mut() {
                    rt.cooldown_until = None;
                }
                guard.force_refresh_all = true;
            }
        }
        self.emit_current(ctx);
        self.wake.notify_one();
    }
}

impl InnerState {
    fn config_path(&self) -> PathBuf {
        self.base_dir.join("ai-quota.json")
    }

    fn cache_path(&self) -> PathBuf {
        self.base_dir.join("ai-quota-cache.json")
    }

    fn load_from_disk(&mut self) {
        if let Ok(raw) = fs::read_to_string(self.config_path()) {
            if let Ok(cfg) = serde_json::from_str::<QuotaConfigFile>(&raw) {
                self.config = cfg;
            }
        }
        if self.config.selected_id.is_empty() {
            if let Some(first) = self.config.accounts.first() {
                self.config.selected_id = first.id.clone();
            }
        }
        if let Ok(raw) = fs::read_to_string(self.cache_path()) {
            if let Ok(cache) = serde_json::from_str::<QuotaCacheFile>(&raw) {
                for (id, mut snap) in cache.snapshots {
                    snap.stale = true;
                    self.runtime.insert(
                        id,
                        RuntimeAccountState {
                            status: "stale".to_string(),
                            error: None,
                            refreshing: false,
                            cooldown_until: None,
                            snapshot: Some(snap),
                        },
                    );
                }
            }
        }
    }

    fn save_config(&self) {
        if let Ok(bytes) = serde_json::to_vec_pretty(&self.config) {
            let _ = atomic_write_bytes(&self.config_path(), &bytes);
        }
    }

    fn save_cache(&self) {
        let mut snapshots = HashMap::new();
        for acc in &self.config.accounts {
            if acc.provider == "antigravity" {
                continue;
            }
            if let Some(rt) = self.runtime.get(&acc.id) {
                if let Some(snap) = &rt.snapshot {
                    snapshots.insert(acc.id.clone(), snap.clone());
                }
            }
        }
        let cache = QuotaCacheFile { snapshots };
        if let Ok(bytes) = serde_json::to_vec_pretty(&cache) {
            let _ = atomic_write_bytes(&self.cache_path(), &bytes);
        }
    }

    fn build_account_dto(&self, id: &str) -> Option<AiQuotaAccountDto> {
        let acc = self.config.accounts.iter().find(|a| a.id == id)?;
        let rt = self.runtime.get(&acc.id);
        let status = if !acc.enabled {
            "paused".to_string()
        } else if let Some(r) = rt {
            if !r.status.is_empty() {
                r.status.clone()
            } else if r.snapshot.is_some() {
                "ok".to_string()
            } else {
                "pending".to_string()
            }
        } else {
            "pending".to_string()
        };
        Some(AiQuotaAccountDto {
            id: acc.id.clone(),
            provider: acc.provider.clone(),
            alias: acc.alias.clone(),
            source: acc.source.clone(),
            enabled: acc.enabled,
            pinned: acc.pinned,
            accent: self
                .config
                .colors
                .get(&acc.id)
                .cloned()
                .unwrap_or_else(|| "brand".to_string()),
            relay_icon: self
                .config
                .relay_icons
                .get(&acc.id)
                .cloned()
                .unwrap_or_else(|| "layers".to_string()),
            status,
            error: rt.and_then(|r| r.error.clone()),
            refreshing: rt.map(|r| r.refreshing).unwrap_or(false),
            snapshot: rt.and_then(|r| r.snapshot.clone()),
        })
    }

    fn build_payload(&self) -> AiQuotaPayload {
        let accounts: Vec<AiQuotaAccountDto> = self
            .config
            .accounts
            .iter()
            .filter_map(|a| self.build_account_dto(&a.id))
            .collect();
        let selected_id = if accounts.iter().any(|a| a.id == self.config.selected_id) {
            self.config.selected_id.clone()
        } else {
            accounts.first().map(|a| a.id.clone()).unwrap_or_default()
        };
        AiQuotaPayload {
            selected_id,
            accounts,
            balance_decimals: self.config.balance_decimals.map(|d| d.min(4)),
            updated_at_ms: now_ms(),
        }
    }
}

fn provider_default_alias(provider: &str) -> &'static str {
    match provider {
        "codex" => "Codex",
        "claude" => "Claude",
        "kimi" => "Kimi Code",
        "kiro" => "Kiro",
        "antigravity" => "Antigravity",
        "deepseek" => "DeepSeek",
        "opencode_go" => "OpenCode Go",
        "minimax" => "MiniMax",
        "glm" => "GLM",
        "gemini" => "Gemini",
        "doubao" => "豆包",
        "workbuddy" => "WorkBuddy",
        "grok_bot" => "Grok Bot",
        "new_api" => "New API",
        "one_api" => "One API",
        "sub2api" => "Sub2API",
        "relay_general" => "通用中转",
        "relay_custom" => "自定义中转",
        _ => "AI 额度",
    }
}

fn extract_host_alias(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    rest.split('/').next().unwrap_or("中转站").to_string()
}

fn fetch_single_account(base_dir: &Path, acc: &StoredAccount) -> Result<AiQuotaSnapshotDto, FetchError> {
    match acc.provider.as_str() {
        "codex" => providers_local::fetch_codex(acc),
        "claude" => providers_local::fetch_claude(acc),
        "kimi" => providers_local::fetch_kimi(acc),
        "kiro" => providers_local::fetch_kiro(acc),
        "antigravity" => providers_local::fetch_antigravity(acc),
        "deepseek" => providers_api::fetch_deepseek(base_dir, acc),
        "opencode_go" => providers_api::fetch_opencode_go(base_dir, acc),
        "minimax" => providers_api::fetch_minimax(base_dir, acc),
        "glm" => providers_api::fetch_glm(base_dir, acc),
        "relay_general" => providers_api::fetch_relay_general(base_dir, acc),
        "new_api" => providers_api::fetch_new_api(base_dir, acc),
        "sub2api" => providers_api::fetch_sub2api(base_dir, acc),
        "one_api" => providers_api::fetch_one_api(base_dir, acc),
        "relay_custom" => providers_api::fetch_relay_custom(base_dir, acc),
        "gemini" => providers_web::fetch_gemini(base_dir, acc),
        "doubao" => providers_web::fetch_doubao(base_dir, acc),
        "workbuddy" => providers_web::fetch_workbuddy(base_dir, acc),
        "grok_bot" => providers_web::fetch_grok_bot(base_dir, acc),
        other => Err(FetchError::cooldown(format!("未知服务商: {}", other), 600)),
    }
}

async fn run_refresh_cycle(
    inner: &Arc<Mutex<InnerState>>,
    ctx: &Arc<ModuleContext>,
    cancel: &CancellationToken,
) {
    let (base_dir, grouped_work) = {
        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
        let force_all = std::mem::take(&mut guard.force_refresh_all);
        let force_ids = std::mem::take(&mut guard.force_refresh_ids);
        let now = Instant::now();

        let mut groups: HashMap<usize, Vec<StoredAccount>> = HashMap::new();
        let enabled_accounts: Vec<StoredAccount> = guard
            .config
            .accounts
            .iter()
            .filter(|a| a.enabled)
            .cloned()
            .collect();

        for acc in enabled_accounts {
            let is_forced = force_all || force_ids.contains(&acc.id);
            let in_cooldown = guard
                .runtime
                .get(&acc.id)
                .and_then(|r| r.cooldown_until)
                .is_some_and(|until| until > now);
            if in_cooldown && !is_forced {
                continue;
            }
            let rt = guard.runtime.entry(acc.id.clone()).or_default();
            rt.refreshing = true;
            groups
                .entry(service_group(&acc.provider))
                .or_default()
                .push(acc);
        }
        (guard.base_dir.clone(), groups)
    };

    if grouped_work.is_empty() {
        return;
    }

    // Emit refreshing=true state immediately
    if let Ok(val) = serde_json::to_value(&inner.lock().unwrap_or_else(|e| e.into_inner()).build_payload()) {
        ctx.emit_data("ai-quota", val);
    }

    let mut handles = Vec::new();
    for (_grp_id, accs) in grouped_work {
        let bdir = base_dir.clone();
        let h = tokio::task::spawn_blocking(move || {
            let mut results = Vec::with_capacity(accs.len());
            for acc in accs {
                let res = fetch_single_account(&bdir, &acc);
                results.push((acc.id, acc.provider, res));
            }
            results
        });
        handles.push(h);
    }

    let mut all_results = Vec::new();
    for h in handles {
        if cancel.is_cancelled() {
            return;
        }
        if let Ok(group_res) = h.await {
            all_results.extend(group_res);
        }
    }

    if cancel.is_cancelled() {
        return;
    }

    let payload = {
        let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        for (id, _provider, res) in all_results {
            if !guard.config.accounts.iter().any(|a| a.id == id) {
                continue;
            }
            let rt = guard.runtime.entry(id).or_default();
            rt.refreshing = false;
            match res {
                Ok(mut snap) => {
                    snap.stale = false;
                    rt.status = "ok".to_string();
                    rt.error = None;
                    rt.cooldown_until = None;
                    rt.snapshot = Some(snap);
                }
                Err(err) => {
                    rt.status = if err.needs_reauth {
                        "needs_auth".to_string()
                    } else {
                        "error".to_string()
                    };
                    rt.error = Some(err.message);
                    rt.cooldown_until = Some(now + Duration::from_secs(err.cooldown_secs));
                    if let Some(ref mut snap) = rt.snapshot {
                        snap.stale = true;
                    }
                }
            }
        }
        guard.save_cache();
        guard.build_payload()
    };

    if let Ok(val) = serde_json::to_value(&payload) {
        ctx.emit_data("ai-quota", val);
    }
}

impl Module for AiQuotaModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "ai-quota".to_string(),
            name: "AI 额度监控".to_string(),
            description: "一站式追踪 Codex / Claude / Kimi / Gemini / DeepSeek / 中转站等 14+ AI 额度与余额".to_string(),
            category: ModuleCategory::Ai,
            icon: "spark".to_string(),
            default_enabled: false,
            requires_permissions: vec!["local-files".to_string(), "network".to_string()],
            phase: "Phase 2".to_string(),
            coming_soon: false,
            overhead_hint: "180s 轮询 · 停用零开销".to_string(),
        }
    }

    fn start(
        &self,
        _settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let inner = self.inner.clone();
        let wake = self.wake.clone();
        Box::pin(async move {
            // Sync base_dir from Storage if available
            if let Some(ref storage) = ctx.storage {
                let dir = storage.dir().to_path_buf();
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.base_dir != dir {
                    guard.base_dir = dir;
                    guard.load_from_disk();
                }
            }

            // Emit initial cached snapshot immediately
            let init_payload = {
                let guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.build_payload()
            };
            if let Ok(val) = serde_json::to_value(&init_payload) {
                ctx.emit_data("ai-quota", val);
            }

            let mut ticker = tokio::time::interval(Duration::from_secs(180));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {}
                    _ = wake.notified() => {}
                }
                if cancel.is_cancelled() {
                    break;
                }
                run_refresh_cycle(&inner, &ctx, &cancel).await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_codex_and_kimi_and_kiro_schemas() {
        let codex = r#"{
            "plan_type": "plus",
            "rate_limit": {
                "primary_window": { "used_percent": 25.0, "limit_window_seconds": 18000, "reset_at": 1760000000 },
                "secondary_window": { "used_percent": 40.0, "limit_window_seconds": 604800, "reset_at": 1760500000 }
            }
        }"#;
        let snap = providers_local::parse_codex_usage(codex).unwrap();
        assert_eq!(snap.plan, "plus");
        assert_eq!(snap.windows.len(), 2);
        assert!((snap.windows[0].remaining - 75.0).abs() < 0.1);
        assert!((snap.windows[1].remaining - 60.0).abs() < 0.1);

        let kimi = r#"{
            "usages": {
                "limit_5h": { "used_ratio": 0.2, "reset_time": "2026-12-08T12:00:00Z" },
                "limit_7d": { "used_ratio": 0.5, "reset_time": "2026-12-14T00:00:00Z" }
            }
        }"#;
        let ksnap = providers_local::parse_kimi_usage(kimi).unwrap();
        assert_eq!(ksnap.windows.len(), 2);
        assert!((ksnap.windows[0].remaining - 80.0).abs() < 0.1);

        let kiro = r#"{
            "subscriptionInfo": { "subscriptionTitle": "KIRO PRO" },
            "usageBreakdownList": [{
                "resourceType": "CREDIT",
                "usageLimitWithPrecision": 500.0,
                "currentUsageWithPrecision": 120.0,
                "freeTrialInfo": {
                    "freeTrialStatus": "ACTIVE",
                    "usageLimitWithPrecision": 100.0,
                    "currentUsageWithPrecision": 20.0
                }
            }]
        }"#;
        let kisnap = providers_local::parse_kiro_usage(kiro).unwrap();
        assert_eq!(kisnap.plan, "KIRO PRO");
        assert_eq!(kisnap.windows.len(), 1);
        let amt = kisnap.windows[0].amount.as_ref().unwrap();
        assert!((amt.remaining - 460.0).abs() < 0.01);
        assert!((amt.limit - 600.0).abs() < 0.01);
    }

    #[test]
    fn parse_deepseek_minimax_glm_gemini_doubao() {
        let ds = r#"{
            "is_available": true,
            "balance_infos": [
                { "currency": "USD", "total_balance": "1.50", "granted_balance": "0.00", "topped_up_balance": "1.50" },
                { "currency": "CNY", "total_balance": "28.60", "granted_balance": "10.00", "topped_up_balance": "18.60" }
            ]
        }"#;
        let dsnap = providers_api::parse_deepseek_balance(ds).unwrap();
        let w = dsnap.wallet.unwrap();
        assert_eq!(w.balances[0].currency, "CNY");
        assert!((w.balances[0].total - 28.6).abs() < 0.01);

        let mm = r#"{
            "base_resp": { "status_code": 0 },
            "model_remains": [{
                "model_name": "general",
                "status": 1,
                "current_interval_remaining_percent": 88.5,
                "end_time": 1760000000000,
                "current_weekly_usage_count": 300,
                "current_weekly_total_count": 1000,
                "weekly_end_time": 1760500000000
            }]
        }"#;
        let msnap = providers_api::parse_minimax_remains(mm, "cn").unwrap();
        assert_eq!(msnap.windows.len(), 2);
        assert!((msnap.windows[0].remaining - 88.5).abs() < 0.1);
        assert!((msnap.windows[1].remaining - 30.0).abs() < 0.1);

        let glm = r#"{
            "code": 200,
            "success": true,
            "data": {
                "level": "Pro",
                "limits": [
                    { "type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 15.0, "nextResetTime": 1760000000000 },
                    { "type": "TIME_LIMIT", "unit": 6, "number": 1, "percentage": 40.0 }
                ]
            }
        }"#;
        let gsnap = providers_api::parse_glm_limit(glm, "cn").unwrap();
        assert_eq!(gsnap.plan, "Pro");
        assert_eq!(gsnap.windows.len(), 1);
        assert!((gsnap.windows[0].remaining - 85.0).abs() < 0.1);
        assert_eq!(gsnap.extra.len(), 1);

        let gem = ")]}'\n[{\"data\":{\"viewer\":{\"rpcs\":{\"getUsageInfo\":{\"subscriptionTier\":\"TIER1\",\"pools\":[{\"poolType\":\"GXU_FIVE_HOURLY\",\"percentageUsed\":0.25,\"gxu\":{\"windowRefreshesAt\":\"2026-12-08T12:00:00Z\"}}]}}}}}]";
        let gemsnap = providers_web::parse_gemini_usage(gem).unwrap();
        assert_eq!(gemsnap.plan, "AI Pro");
        assert!((gemsnap.windows[0].remaining - 75.0).abs() < 0.1);

        let db = r#"{
            "code": 0,
            "data": {
                "current_subscription": { "display": { "short_name": "豆包 Pro" } },
                "window_limit_section": {
                    "window_limit_groups": [{
                        "name": "基础",
                        "window_limits": [{ "window_type": 1, "usage_exhausted": false, "used_percent": 32.0, "end_time": 1760000000 }]
                    }]
                }
            }
        }"#;
        let dbsnap = providers_web::parse_doubao_summary(db).unwrap();
        assert_eq!(dbsnap.plan, "豆包 Pro");
        assert!((dbsnap.windows[0].remaining - 68.0).abs() < 0.1);
    }
}
