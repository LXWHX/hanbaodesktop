use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use crate::winhttp;
use chrono::NaiveDate;
use hanbao_core::{
    ModuleCategory, ModuleManifest, WeatherDayDto, WeatherHourDto, WeatherPayload,
};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

pub struct WeatherModule {
    city: Arc<Mutex<String>>,
    wake: Arc<Notify>,
}

impl WeatherModule {
    pub fn new() -> Self {
        Self {
            city: Arc::new(Mutex::new(String::new())),
            wake: Arc::new(Notify::new()),
        }
    }

    pub fn set_city(&self, city: String) {
        if let Ok(mut guard) = self.city.lock() {
            *guard = city.trim().to_string();
        }
        self.wake.notify_one();
    }

    pub fn trigger_refresh(&self) {
        self.wake.notify_one();
    }
}

impl Default for WeatherModule {
    fn default() -> Self {
        Self::new()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn describe_wmo_code(code: u8) -> &'static str {
    match code {
        0 => "晴朗",
        1 => "晴间多云",
        2 => "多云",
        3 => "阴天",
        45 | 48 => "有雾",
        51 | 53 | 55 => "毛毛雨",
        56 | 57 | 66 | 67 => "冻雨",
        61 => "小雨",
        63 => "中雨",
        65 => "大雨",
        71 => "小雪",
        73 => "中雪",
        75 | 77 => "大雪",
        80..=82 => "阵雨",
        85 | 86 => "阵雪",
        95..=99 => "雷阵雨",
        _ => "多云",
    }
}

fn weekday_label(date_str: &str, idx: usize) -> String {
    if idx == 0 {
        return "今天".to_string();
    }
    if idx == 1 {
        return "明天".to_string();
    }
    if let Ok(d) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") {
        use chrono::Datelike;
        return match d.weekday() {
            chrono::Weekday::Mon => "周一",
            chrono::Weekday::Tue => "周二",
            chrono::Weekday::Wed => "周三",
            chrono::Weekday::Thu => "周四",
            chrono::Weekday::Fri => "周五",
            chrono::Weekday::Sat => "周六",
            chrono::Weekday::Sun => "周日",
        }
        .to_string();
    }
    date_str.to_string()
}

fn geocode_city(city: &str) -> Result<(String, f64, f64), String> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=zh&format=json",
        winhttp::url_encode_component(city)
    );
    let (status, body) = winhttp::get_text(&url, 4500, 128 * 1024)?;
    if status != 200 {
        return Err(format!("geocoding HTTP {}", status));
    }
    let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let first = val
        .get("results")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| format!("未找到城市「{}」", city))?;
    let name = first
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(city)
        .to_string();
    let lat = first.get("latitude").and_then(|v| v.as_f64()).ok_or("missing latitude")?;
    let lon = first.get("longitude").and_then(|v| v.as_f64()).ok_or("missing longitude")?;
    Ok((name, lat, lon))
}

fn auto_locate() -> Result<(String, f64, f64), String> {
    if let Ok((200, body)) = winhttp::get_text("https://ipwho.is/", 4000, 64 * 1024) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
            if val.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
                if let (Some(lat), Some(lon)) = (
                    val.get("latitude").and_then(|v| v.as_f64()),
                    val.get("longitude").and_then(|v| v.as_f64()),
                ) {
                    let city = val
                        .get("city")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("本地")
                        .to_string();
                    return Ok((city, lat, lon));
                }
            }
        }
    }

    let (status, body) = winhttp::get_text("http://ip-api.com/json/?lang=zh-CN", 4000, 64 * 1024)?;
    if status != 200 {
        return Err(format!("ip-api HTTP {}", status));
    }
    let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let lat = val.get("lat").and_then(|v| v.as_f64()).ok_or("missing lat")?;
    let lon = val.get("lon").and_then(|v| v.as_f64()).ok_or("missing lon")?;
    let city = val
        .get("city")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("本地")
        .to_string();
    Ok((city, lat, lon))
}

fn fetch_weather_sync(city_override: &str) -> Result<WeatherPayload, String> {
    let (city_name, lat, lon) = if city_override.trim().is_empty() {
        auto_locate()?
    } else {
        geocode_city(city_override.trim())?
    };

    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m&hourly=temperature_2m,weather_code,precipitation_probability,wind_speed_10m,wind_direction_10m,is_day&forecast_hours=24&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset&timezone=auto&forecast_days=7",
        lat, lon
    );
    let (status, body) = winhttp::get_text(&url, 5000, 256 * 1024)?;
    if status != 200 {
        return Err(format!("open-meteo HTTP {}", status));
    }
    parse_weather_response(city_name, &body)
}

fn parse_weather_response(city_name: String, body: &str) -> Result<WeatherPayload, String> {
    let val: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let cur = val.get("current").ok_or("missing current weather")?;

    let temp_c = cur.get("temperature_2m").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let feels_like_c = cur
        .get("apparent_temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c as f64) as f32;
    let humidity = cur
        .get("relative_humidity_2m")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let wind_kmh = cur
        .get("wind_speed_10m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0) as f32;
    let weather_code = cur.get("weather_code").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
    let is_day = cur.get("is_day").and_then(|v| v.as_u64()).unwrap_or(1) != 0;
    let cur_hour_prefix = cur
        .get("time")
        .and_then(|v| v.as_str())
        .and_then(|s| s.get(..13));

    let mut forecast = Vec::new();
    let mut sunrise = None;
    let mut sunset = None;
    if let Some(daily) = val.get("daily") {
        let dates = daily.get("time").and_then(|v| v.as_array());
        let highs = daily.get("temperature_2m_max").and_then(|v| v.as_array());
        let lows = daily.get("temperature_2m_min").and_then(|v| v.as_array());
        let codes = daily.get("weather_code").and_then(|v| v.as_array());
        let rains = daily
            .get("precipitation_probability_max")
            .and_then(|v| v.as_array());

        let extract_hhmm = |key: &str| -> Option<String> {
            daily
                .get(key)
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .and_then(|s| s.split('T').nth(1))
                .map(|t| t.chars().take(5).collect::<String>())
                .filter(|s| s.len() == 5)
        };
        sunrise = extract_hhmm("sunrise");
        sunset = extract_hhmm("sunset");

        if let (Some(dates), Some(highs), Some(lows), Some(codes)) = (dates, highs, lows, codes) {
            for idx in 0..dates.len().min(7) {
                let date = dates[idx].as_str().unwrap_or("").to_string();
                let high_c = highs.get(idx).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let low_c = lows.get(idx).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let code = codes.get(idx).and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                let rain_prob = rains
                    .and_then(|r| r.get(idx))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                forecast.push(WeatherDayDto {
                    label: weekday_label(&date, idx),
                    date,
                    high_c,
                    low_c,
                    weather_code: code,
                    condition: describe_wmo_code(code).to_string(),
                    rain_prob,
                });
            }
        }
    }

    let mut hourly = Vec::new();
    if let Some(h_obj) = val.get("hourly") {
        if let Some(times) = h_obj.get("time").and_then(|v| v.as_array()) {
            let temps = h_obj.get("temperature_2m").and_then(|v| v.as_array());
            let codes = h_obj.get("weather_code").and_then(|v| v.as_array());
            let rains = h_obj
                .get("precipitation_probability")
                .and_then(|v| v.as_array());
            let winds = h_obj.get("wind_speed_10m").and_then(|v| v.as_array());
            let dirs = h_obj.get("wind_direction_10m").and_then(|v| v.as_array());
            let days = h_obj.get("is_day").and_then(|v| v.as_array());

            let start_idx = cur_hour_prefix
                .and_then(|prefix| {
                    times
                        .iter()
                        .position(|v| v.as_str().and_then(|s| s.get(..13)) == Some(prefix))
                })
                .unwrap_or(0);

            for idx in start_idx..times.len().min(start_idx + 24) {
                let time_str = times[idx].as_str().unwrap_or("").to_string();
                let hour = time_str
                    .get(11..13)
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0);
                let h_temp = temps
                    .and_then(|a| a.get(idx))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(temp_c as f64) as f32;
                let h_code = codes
                    .and_then(|a| a.get(idx))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(weather_code as u64) as u8;
                let h_rain = rains
                    .and_then(|a| a.get(idx))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                let h_wind = winds
                    .and_then(|a| a.get(idx))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;
                let h_dir = dirs
                    .and_then(|a| a.get(idx))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                let h_day = days
                    .and_then(|a| a.get(idx))
                    .and_then(|v| v.as_u64())
                    .map(|n| n != 0)
                    .unwrap_or(is_day);

                hourly.push(WeatherHourDto {
                    time: time_str,
                    hour,
                    temp_c: h_temp,
                    weather_code: h_code,
                    rain_prob: h_rain,
                    wind_kmh: h_wind,
                    wind_dir_deg: h_dir,
                    is_day: h_day,
                });
            }
        }
    }

    Ok(WeatherPayload {
        city: city_name,
        temp_c,
        feels_like_c,
        humidity,
        wind_kmh,
        weather_code,
        condition: describe_wmo_code(weather_code).to_string(),
        is_day,
        forecast,
        updated_at_ms: now_ms(),
        error: None,
        sunrise,
        sunset,
        hourly,
    })
}

fn load_cached(path: &Path) -> Option<WeatherPayload> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_cached(path: &Path, payload: &WeatherPayload) {
    if let Ok(bytes) = serde_json::to_vec_pretty(payload) {
        let _ = std::fs::write(path, bytes);
    }
}

impl Module for WeatherModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "weather".to_string(),
            name: "实时天气与预报".to_string(),
            description: "基于 Open-Meteo 的本地实况天气、7日与逐小时预报（支持自定义城市）".to_string(),
            category: ModuleCategory::Productivity,
            icon: "cloud-sun".to_string(),
            default_enabled: false,
            requires_permissions: vec!["network".to_string()],
            phase: "Phase 1".to_string(),
            coming_soon: false,
            overhead_hint: "15m 刷新 · 本地缓存".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        if let Some(cfg_city) = settings.get("city").and_then(|v| v.as_str()) {
            if let Ok(mut guard) = self.city.lock() {
                if guard.is_empty() && !cfg_city.trim().is_empty() {
                    *guard = cfg_city.trim().to_string();
                }
            }
        }

        let city_arc = self.city.clone();
        let wake = self.wake.clone();

        Box::pin(async move {
            let cache_path = ctx.storage.as_ref().map(|s| s.weather_cache_path());
            if let Some(path) = cache_path.as_ref() {
                if let Some(cached) = load_cached(path) {
                    if let Ok(json) = serde_json::to_value(&cached) {
                        ctx.emit_data("weather", json);
                    }
                }
            }

            let mut ticker = tokio::time::interval(Duration::from_secs(900));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            info!("weather module started");
            loop {
                let mut manual_refresh = false;
                tokio::select! {
                    _ = cancel.cancelled() => {
                        info!("weather module stopped");
                        break;
                    }
                    _ = wake.notified() => {
                        manual_refresh = true;
                    }
                    _ = ticker.tick() => {}
                }

                if cancel.is_cancelled() {
                    break;
                }
                if manual_refresh {
                    ctx.trigger_transient_mood_with_cd("weather_search", "searching", 5);
                }

                let city = city_arc.lock().map(|c| c.clone()).unwrap_or_default();
                let res = tokio::task::spawn_blocking(move || fetch_weather_sync(&city)).await;
                if cancel.is_cancelled() {
                    break;
                }

                match res {
                    Ok(Ok(payload)) => {
                        if let Some(path) = cache_path.as_ref() {
                            save_cached(path, &payload);
                        }
                        if payload.weather_code >= 95 || payload.weather_code == 65 {
                            ctx.trigger_transient_mood_with_cd("weather_storm", "scared", 1800);
                        }
                        if let Ok(json) = serde_json::to_value(&payload) {
                            ctx.emit_data("weather", json);
                        }
                    }
                    Ok(Err(err)) => {
                        warn!("weather fetch failed: {}", err);
                        let fallback = cache_path
                            .as_ref()
                            .and_then(|p| load_cached(p))
                            .map(|mut p| {
                                p.error = Some(err.clone());
                                p
                            })
                            .unwrap_or_else(|| WeatherPayload {
                                city: "未知".to_string(),
                                temp_c: 0.0,
                                feels_like_c: 0.0,
                                humidity: 0,
                                wind_kmh: 0.0,
                                weather_code: 3,
                                condition: "暂不可用".to_string(),
                                is_day: true,
                                forecast: vec![],
                                updated_at_ms: now_ms(),
                                error: Some(err),
                                sunrise: None,
                                sunset: None,
                                hourly: vec![],
                            });
                        if let Ok(json) = serde_json::to_value(&fallback) {
                            ctx.emit_data("weather", json);
                        }
                    }
                    Err(_) => {}
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hourly_forecast_aligned_to_current_time() {
        let sample = r#"{
            "current": {
                "time": "2026-12-04T11:15",
                "temperature_2m": 18.4,
                "relative_humidity_2m": 55,
                "apparent_temperature": 17.8,
                "is_day": 1,
                "weather_code": 1,
                "wind_speed_10m": 12.5
            },
            "hourly": {
                "time": ["2026-12-04T10:00", "2026-12-04T11:00", "2026-12-04T12:00"],
                "temperature_2m": [16.0, 18.5, 19.2],
                "weather_code": [2, 1, 0],
                "precipitation_probability": [10, 5, 0],
                "wind_speed_10m": [8.0, 12.5, 14.0],
                "wind_direction_10m": [90, 180, 225],
                "is_day": [1, 1, 1]
            },
            "daily": {
                "time": ["2026-12-04"],
                "temperature_2m_max": [20.0],
                "temperature_2m_min": [11.0],
                "weather_code": [1],
                "precipitation_probability_max": [10],
                "sunrise": ["2026-12-04T06:45"],
                "sunset": ["2026-12-04T17:15"]
            }
        }"#;
        let parsed = parse_weather_response("上海".to_string(), sample).unwrap();
        assert_eq!(parsed.city, "上海");
        assert_eq!(parsed.sunrise.as_deref(), Some("06:45"));
        assert_eq!(parsed.sunset.as_deref(), Some("17:15"));
        assert_eq!(parsed.hourly.len(), 2);
        assert_eq!(parsed.hourly[0].hour, 11);
        assert!((parsed.hourly[0].temp_c - 18.5).abs() < 1e-3);
        assert_eq!(parsed.hourly[0].wind_dir_deg, 180);
        assert_eq!(parsed.hourly[1].hour, 12);
    }
}
