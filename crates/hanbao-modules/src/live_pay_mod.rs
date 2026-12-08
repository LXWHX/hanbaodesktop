use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, Timelike};
use hanbao_core::{
    LivePayBreakDto, LivePayBreakRangeDto, LivePayPayload, ModuleCategory, ModuleManifest,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LivePaySettings {
    pub monthly_salary: f64,
    pub work_start: String,
    pub work_end: String,
    pub breaks: Vec<LivePayBreakDto>,
    pub work_days: Vec<u8>,
    pub pinned_show: String,
}

impl Default for LivePaySettings {
    fn default() -> Self {
        Self {
            monthly_salary: 0.0,
            work_start: "09:00".to_string(),
            work_end: "18:00".to_string(),
            breaks: vec![LivePayBreakDto {
                from: "12:00".to_string(),
                to: "13:30".to_string(),
                paid: false,
            }],
            work_days: vec![1, 2, 3, 4, 5],
            pinned_show: "amount".to_string(),
        }
    }
}

impl LivePaySettings {
    pub fn from_json(v: &serde_json::Value) -> Self {
        let mut s: Self = serde_json::from_value(v.clone()).unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn sanitize(&mut self) {
        if !self.monthly_salary.is_finite() || self.monthly_salary < 0.0 {
            self.monthly_salary = 0.0;
        }
        if parse_hhmm(&self.work_start).is_none() {
            self.work_start = "09:00".to_string();
        }
        if parse_hhmm(&self.work_end).is_none() {
            self.work_end = "18:00".to_string();
        }
        self.breaks.truncate(4);
        let mut clean_days: Vec<u8> = self
            .work_days
            .iter()
            .copied()
            .filter(|d| (1..=7).contains(d))
            .collect();
        clean_days.sort_unstable();
        clean_days.dedup();
        self.work_days = clean_days;
        if !matches!(
            self.pinned_show.as_str(),
            "amount" | "countdown" | "rotate"
        ) {
            self.pinned_show = "amount".to_string();
        }
    }
}

fn parse_hhmm(raw: &str) -> Option<u32> {
    let mut parts = raw.trim().split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || h > 23 || m > 59 {
        return None;
    }
    Some((h * 60 + m) * 60)
}

fn shift_offset(sec_of_day: u32, start_sec: u32, is_overnight: bool) -> Option<u32> {
    if !is_overnight {
        (sec_of_day >= start_sec).then(|| sec_of_day - start_sec)
    } else if sec_of_day >= start_sec {
        Some(sec_of_day - start_sec)
    } else {
        Some(86_400 - start_sec + sec_of_day)
    }
}

pub fn count_month_work_days(year: i32, month: u32, work_days: &[u8]) -> u32 {
    if work_days.is_empty() {
        return 0;
    }
    let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return 0;
    };
    let mut d = first;
    let mut count = 0u32;
    while d.month() == month {
        let wd = d.weekday().number_from_monday() as u8;
        if work_days.contains(&wd) {
            count += 1;
        }
        let Some(next) = d.succ_opt() else {
            break;
        };
        d = next;
    }
    count
}

#[derive(Debug, Clone, Copy)]
struct ValidBreak {
    from_off: u32,
    to_off: u32,
    paid: bool,
}

fn validate_breaks(
    breaks: &[LivePayBreakDto],
    start_sec: u32,
    span_secs: u32,
    is_overnight: bool,
) -> (Vec<ValidBreak>, Option<String>) {
    let mut out = Vec::new();
    let mut err: Option<String> = None;

    for (idx, b) in breaks.iter().enumerate() {
        let Some(f_sec) = parse_hhmm(&b.from) else {
            err.get_or_insert_with(|| format!("休息段 {} 开始时间格式无效", idx + 1));
            continue;
        };
        let Some(t_sec) = parse_hhmm(&b.to) else {
            err.get_or_insert_with(|| format!("休息段 {} 结束时间格式无效", idx + 1));
            continue;
        };
        let Some(f_off) = shift_offset(f_sec, start_sec, is_overnight) else {
            err.get_or_insert_with(|| format!("休息段 {} 早于上班时间", idx + 1));
            continue;
        };
        let Some(t_off) = shift_offset(t_sec, start_sec, is_overnight) else {
            err.get_or_insert_with(|| format!("休息段 {} 早于上班时间", idx + 1));
            continue;
        };
        if f_off >= t_off || t_off > span_secs {
            err.get_or_insert_with(|| format!("休息段 {} 超出上下班时间范围", idx + 1));
            continue;
        }
        out.push(ValidBreak {
            from_off: f_off,
            to_off: t_off,
            paid: b.paid,
        });
    }

    out.sort_by_key(|b| b.from_off);
    for w in out.windows(2) {
        if w[0].to_off > w[1].from_off {
            err.get_or_insert_with(|| "多个休息段时间存在重叠".to_string());
            break;
        }
    }
    (out, err)
}

fn paid_seconds_between(lo: u32, hi: u32, valid_breaks: &[ValidBreak]) -> u32 {
    if hi <= lo {
        return 0;
    }
    let mut unpaid = 0u32;
    for b in valid_breaks {
        if !b.paid {
            let s = lo.max(b.from_off);
            let e = hi.min(b.to_off);
            if e > s {
                unpaid += e - s;
            }
        }
    }
    (hi - lo).saturating_sub(unpaid)
}

fn next_workday_start_secs(now: NaiveDateTime, start_sec: u32, work_days: &[u8]) -> u64 {
    if work_days.is_empty() {
        return 0;
    }
    let now_sec = now.num_seconds_from_midnight();
    let today_wd = now.date().weekday().number_from_monday() as u8;
    if work_days.contains(&today_wd) && now_sec < start_sec {
        return (start_sec - now_sec) as u64;
    }
    for offset in 1..=7 {
        if let Some(d) = now.date().checked_add_days(chrono::Days::new(offset)) {
            let wd = d.weekday().number_from_monday() as u8;
            if work_days.contains(&wd) {
                return offset * 86_400 - now_sec as u64 + start_sec as u64;
            }
        }
    }
    0
}

pub fn compute_payload_at(settings: &LivePaySettings, now: NaiveDateTime) -> LivePayPayload {
    let start_sec = parse_hhmm(&settings.work_start).unwrap_or(9 * 3600);
    let end_sec = parse_hhmm(&settings.work_end).unwrap_or(18 * 3600);
    let is_overnight = end_sec <= start_sec;
    let span_secs = if !is_overnight {
        end_sec - start_sec
    } else {
        (86_400 - start_sec + end_sec).max(60)
    };

    let (valid_breaks, validation_error) =
        validate_breaks(&settings.breaks, start_sec, span_secs, is_overnight);
    let break_ranges: Vec<LivePayBreakRangeDto> = valid_breaks
        .iter()
        .map(|b| LivePayBreakRangeDto {
            start_ratio: b.from_off as f32 / span_secs as f32,
            end_ratio: b.to_off as f32 / span_secs as f32,
            paid: b.paid,
        })
        .collect();

    let month_work_days = count_month_work_days(now.year(), now.month(), &settings.work_days);
    let daily_pay = if settings.monthly_salary > 0.0 && month_work_days > 0 {
        settings.monthly_salary / month_work_days as f64
    } else {
        0.0
    };
    let paid_total_secs = paid_seconds_between(0, span_secs, &valid_breaks);
    let per_second = if paid_total_secs > 0 && daily_pay > 0.0 {
        daily_pay / paid_total_secs as f64
    } else {
        0.0
    };
    let work_hours_total = span_secs.div_ceil(3600).max(1);

    let now_sec = now.num_seconds_from_midnight();
    let today_wd = now.date().weekday().number_from_monday() as u8;
    let yesterday_wd = now
        .date()
        .pred_opt()
        .map(|d| d.weekday().number_from_monday() as u8)
        .unwrap_or(today_wd);

    let active_elapsed: Option<u32> = if is_overnight
        && now_sec < end_sec
        && settings.work_days.contains(&yesterday_wd)
    {
        Some(86_400 - start_sec + now_sec)
    } else if settings.work_days.contains(&today_wd)
        && now_sec >= start_sec
        && (is_overnight || now_sec < end_sec)
    {
        Some(now_sec - start_sec)
    } else {
        None
    };

    let (status, earned_today, earned_this_hour, current_work_hour, shift_progress, remaining_secs) =
        if settings.monthly_salary <= 0.0 {
            let rem = active_elapsed
                .map(|el| span_secs.saturating_sub(el) as u64)
                .unwrap_or_else(|| next_workday_start_secs(now, start_sec, &settings.work_days));
            ("unconfigured", 0.0, 0.0, 0, 0.0, rem)
        } else if let Some(elapsed) = active_elapsed {
            let in_break = valid_breaks
                .iter()
                .find(|b| elapsed >= b.from_off && elapsed < b.to_off);
            let status = match in_break {
                Some(b) if b.paid => "break_paid",
                Some(_) => "break_unpaid",
                None => "working",
            };
            let paid_elapsed = paid_seconds_between(0, elapsed, &valid_breaks);
            let earned = (paid_elapsed as f64 * per_second).min(daily_pay);
            let hour_idx = (elapsed / 3600) + 1;
            let hour_start = (elapsed / 3600) * 3600;
            let paid_hour = paid_seconds_between(hour_start, elapsed, &valid_breaks);
            let earned_hour = paid_hour as f64 * per_second;
            let progress = (elapsed as f32 / span_secs as f32).clamp(0.0, 1.0);
            let rem = span_secs.saturating_sub(elapsed) as u64;
            (status, earned, earned_hour, hour_idx, progress, rem)
        } else if !settings.work_days.contains(&today_wd) {
            let rem = next_workday_start_secs(now, start_sec, &settings.work_days);
            ("day_off", 0.0, 0.0, 0, 0.0, rem)
        } else if now_sec < start_sec {
            ("before_work", 0.0, 0.0, 0, 0.0, (start_sec - now_sec) as u64)
        } else {
            let last_hour_start = (work_hours_total - 1) * 3600;
            let last_hour_paid = paid_seconds_between(last_hour_start, span_secs, &valid_breaks);
            (
                "after_work",
                daily_pay,
                last_hour_paid as f64 * per_second,
                work_hours_total,
                1.0,
                0,
            )
        };

    LivePayPayload {
        monthly_salary: settings.monthly_salary,
        work_start: settings.work_start.clone(),
        work_end: settings.work_end.clone(),
        breaks: settings.breaks.clone(),
        work_days: settings.work_days.clone(),
        pinned_show: settings.pinned_show.clone(),
        status: status.to_string(),
        earned_today,
        earned_this_hour,
        daily_pay,
        per_second,
        current_work_hour,
        work_hours_total,
        month_work_days,
        shift_progress,
        remaining_secs,
        break_ranges,
        validation_error,
        updated_at_ms: now_ms(),
    }
}

struct LivePayInner {
    settings: Mutex<LivePaySettings>,
    notify: Notify,
}

pub struct LivePayModule {
    inner: Arc<LivePayInner>,
}

impl LivePayModule {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(LivePayInner {
                settings: Mutex::new(LivePaySettings::default()),
                notify: Notify::new(),
            }),
        }
    }

    pub fn apply_settings(
        &self,
        ctx: &Arc<ModuleContext>,
        patch: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let updated = {
            let mut guard = self
                .inner
                .settings
                .lock()
                .map_err(|_| "live-pay lock poisoned".to_string())?;
            if let Some(v) = patch.get("monthly_salary").and_then(|x| x.as_f64()) {
                guard.monthly_salary = v;
            }
            if let Some(v) = patch.get("work_start").and_then(|x| x.as_str()) {
                guard.work_start = v.to_string();
            }
            if let Some(v) = patch.get("work_end").and_then(|x| x.as_str()) {
                guard.work_end = v.to_string();
            }
            if let Some(arr) = patch.get("breaks") {
                if let Ok(parsed) = serde_json::from_value::<Vec<LivePayBreakDto>>(arr.clone()) {
                    guard.breaks = parsed;
                }
            }
            if let Some(arr) = patch.get("work_days") {
                if let Ok(parsed) = serde_json::from_value::<Vec<u8>>(arr.clone()) {
                    guard.work_days = parsed;
                }
            }
            if let Some(v) = patch.get("pinned_show").and_then(|x| x.as_str()) {
                guard.pinned_show = v.to_string();
            }
            guard.sanitize();
            guard.clone()
        };

        let payload = compute_payload_at(&updated, Local::now().naive_local());
        if let Ok(val) = serde_json::to_value(&payload) {
            ctx.emit_data("live-pay", val);
        }
        self.inner.notify.notify_waiters();
        serde_json::to_value(&updated).map_err(|e| e.to_string())
    }

    pub fn export_settings_json(&self) -> serde_json::Value {
        self.inner
            .settings
            .lock()
            .ok()
            .and_then(|g| serde_json::to_value(&*g).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    }
}

impl Default for LivePayModule {
    fn default() -> Self {
        Self::new()
    }
}

impl Module for LivePayModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "live-pay".to_string(),
            name: "实时工资".to_string(),
            description: "按月薪、排班与午休规则实时估算今日已赚金额与下班倒计时".to_string(),
            category: ModuleCategory::Productivity,
            icon: "wallet".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 2".to_string(),
            coming_soon: false,
            overhead_hint: "1s 本地计算 · 零网络".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let parsed = LivePaySettings::from_json(&settings);
        if let Ok(mut guard) = self.inner.settings.lock() {
            *guard = parsed;
        }
        let inner = self.inner.clone();
        Box::pin(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut prev_status: Option<String> = None;
            let mut celebrated_day: Option<String> = None;

            loop {
                let snapshot = inner
                    .settings
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let now = Local::now().naive_local();
                let payload = compute_payload_at(&snapshot, now);
                let today_key = now.date().format("%Y-%m-%d").to_string();
                if payload.status == "after_work"
                    && prev_status
                        .as_deref()
                        .is_some_and(|s| s != "after_work")
                    && celebrated_day.as_deref() != Some(&today_key)
                {
                    celebrated_day = Some(today_key);
                    ctx.trigger_transient_mood("happy");
                }
                prev_status = Some(payload.status.clone());
                if let Ok(val) = serde_json::to_value(&payload) {
                    ctx.emit_data("live-pay", val);
                }

                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = inner.notify.notified() => {}
                    _ = ticker.tick() => {}
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, s)
            .unwrap()
    }

    #[test]
    fn month_workdays_and_break_impact_on_per_second_rate() {
        // Dec 2026: 31 days, weekdays Mon..Fri = 23 workdays
        assert_eq!(count_month_work_days(2026, 12, &[1, 2, 3, 4, 5]), 23);

        // 09:00-18:00 (9h), 1.5h unpaid break => 7.5h paid = 27000s
        let mut s = LivePaySettings {
            monthly_salary: 23_000.0,
            work_start: "09:00".into(),
            work_end: "18:00".into(),
            breaks: vec![LivePayBreakDto {
                from: "12:00".into(),
                to: "13:30".into(),
                paid: false,
            }],
            work_days: vec![1, 2, 3, 4, 5],
            pinned_show: "amount".into(),
        };
        let p_unpaid = compute_payload_at(&s, dt(2026, 12, 8, 12, 30, 0));
        assert_eq!(p_unpaid.status, "break_unpaid");
        assert!((p_unpaid.daily_pay - 1000.0).abs() < 1e-6);
        assert!((p_unpaid.per_second - 1000.0 / 27_000.0).abs() < 1e-6);
        // Earned at 12:30 equals 3h (09:00..12:00) = 10800s * per_sec = 400
        assert!((p_unpaid.earned_today - 400.0).abs() < 1e-4);

        // Paid break => 9h paid = 32400s
        s.breaks[0].paid = true;
        let p_paid = compute_payload_at(&s, dt(2026, 12, 8, 12, 30, 0));
        assert_eq!(p_paid.status, "break_paid");
        assert!((p_paid.per_second - 1000.0 / 32_400.0).abs() < 1e-6);

        // No breaks => 9h paid
        s.breaks.clear();
        let p_none = compute_payload_at(&s, dt(2026, 12, 8, 18, 0, 0));
        assert_eq!(p_none.status, "after_work");
        assert!((p_none.earned_today - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn break_validation_catches_out_of_range_and_overlap() {
        let s_overlap = LivePaySettings {
            monthly_salary: 10_000.0,
            work_start: "09:00".into(),
            work_end: "18:00".into(),
            breaks: vec![
                LivePayBreakDto {
                    from: "12:00".into(),
                    to: "13:30".into(),
                    paid: false,
                },
                LivePayBreakDto {
                    from: "13:00".into(),
                    to: "14:00".into(),
                    paid: false,
                },
            ],
            work_days: vec![1, 2, 3, 4, 5],
            pinned_show: "amount".into(),
        };
        let p = compute_payload_at(&s_overlap, dt(2026, 12, 8, 10, 0, 0));
        assert!(p.validation_error.is_some());

        let s_oob = LivePaySettings {
            breaks: vec![LivePayBreakDto {
                from: "08:00".into(),
                to: "09:30".into(),
                paid: false,
            }],
            ..s_overlap
        };
        let p2 = compute_payload_at(&s_oob, dt(2026, 12, 8, 10, 0, 0));
        assert!(p2.validation_error.is_some());
    }

    #[test]
    fn overnight_shift_computes_across_midnight() {
        let s = LivePaySettings {
            monthly_salary: 23_000.0,
            work_start: "22:00".into(),
            work_end: "06:00".into(),
            breaks: vec![],
            work_days: vec![1, 2, 3, 4, 5], // Tue 2026-12-08 night -> Wed 2026-12-09 02:00
            pinned_show: "countdown".into(),
        };
        let p = compute_payload_at(&s, dt(2026, 12, 9, 2, 0, 0));
        assert_eq!(p.status, "working");
        assert!((p.shift_progress - 0.5).abs() < 1e-4);
        assert_eq!(p.remaining_secs, 4 * 3600);
    }
}
