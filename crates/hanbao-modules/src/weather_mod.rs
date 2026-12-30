use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use crate::winhttp::{self, HttpRequestOptions};
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Timelike};
use hanbao_core::{
    ModuleCategory, ModuleManifest, WeatherDayDto, WeatherHourDto, WeatherPayload,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

const WEATHER_USER_AGENT: &str = "HanbaoDesktop/0.1 (Windows; weather)";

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

/// Built-in major Chinese and international cities: (display_name, aliases, lat, lon).
const BUILTIN_CITIES: &[(&str, &[&str], f64, f64)] = &[
    // 直辖市 & 港澳台
    ("北京", &["beijing", "peking"], 39.9042, 116.4074),
    ("上海", &["shanghai"], 31.2304, 121.4737),
    ("天津", &["tianjin"], 39.0842, 117.2010),
    ("重庆", &["chongqing"], 29.5630, 106.5516),
    ("香港", &["hongkong", "hong kong", "hk"], 22.3193, 114.1694),
    ("澳门", &["macau", "macao"], 22.1987, 113.5439),
    ("台北", &["taipei", "taibei"], 25.0330, 121.5654),
    ("高雄", &["kaohsiung", "gaoxiong"], 22.6273, 120.3014),
    ("台中", &["taichung", "taizhong"], 24.1477, 120.6736),
    // 省会 & 首府
    ("广州", &["guangzhou", "canton"], 23.1291, 113.2644),
    ("深圳", &["shenzhen"], 22.5431, 114.0579),
    ("杭州", &["hangzhou"], 30.2741, 120.1551),
    ("南京", &["nanjing"], 32.0603, 118.7969),
    ("成都", &["chengdu"], 30.5728, 104.0668),
    ("武汉", &["wuhan"], 30.5928, 114.3055),
    ("西安", &["xian", "xi'an"], 34.3416, 108.9398),
    ("长沙", &["changsha"], 28.2282, 112.9388),
    ("郑州", &["zhengzhou"], 34.7466, 113.6253),
    ("合肥", &["hefei"], 31.8206, 117.2272),
    ("济南", &["jinan"], 36.6512, 117.1201),
    ("沈阳", &["shenyang"], 41.8057, 123.4315),
    ("长春", &["changchun"], 43.8171, 125.3235),
    ("哈尔滨", &["harbin", "haerbin"], 45.8038, 126.5350),
    ("福州", &["fuzhou"], 26.0745, 119.2965),
    ("南昌", &["nanchang"], 28.6820, 115.8579),
    ("石家庄", &["shijiazhuang"], 38.0428, 114.5149),
    ("太原", &["taiyuan"], 37.8706, 112.5489),
    ("呼和浩特", &["hohhot", "huhehaote"], 40.8414, 111.7519),
    ("南宁", &["nanning"], 22.8170, 108.3665),
    ("海口", &["haikou"], 20.0440, 110.1983),
    ("贵阳", &["guiyang"], 26.6470, 106.6302),
    ("昆明", &["kunming"], 24.8801, 102.8329),
    ("拉萨", &["lhasa", "lasa"], 29.6525, 91.1721),
    ("兰州", &["lanzhou"], 36.0611, 103.8343),
    ("西宁", &["xining"], 36.6171, 101.7782),
    ("银川", &["yinchuan"], 38.4872, 106.2309),
    ("乌鲁木齐", &["urumqi", "wulumuqi"], 43.8256, 87.6168),
    // 重要地级市与旅游/经济城市
    ("苏州", &["suzhou"], 31.2989, 120.5853),
    ("无锡", &["wuxi"], 31.4912, 120.3119),
    ("常州", &["changzhou"], 31.8112, 119.9741),
    ("南通", &["nantong"], 31.9802, 120.8943),
    ("徐州", &["xuzhou"], 34.2058, 117.2841),
    ("扬州", &["yangzhou"], 32.3942, 119.4129),
    ("镇江", &["zhenjiang"], 32.1878, 119.4258),
    ("盐城", &["yancheng"], 33.3474, 120.1636),
    ("连云港", &["lianyungang"], 34.5967, 119.2216),
    ("泰州", &["taizhoujs"], 32.4558, 119.9231),
    ("淮安", &["huaian"], 33.6104, 119.0153),
    ("宿迁", &["suqian"], 33.9630, 118.2752),
    ("宁波", &["ningbo"], 29.8683, 121.5440),
    ("温州", &["wenzhou"], 27.9938, 120.6994),
    ("嘉兴", &["jiaxing"], 30.7468, 120.7555),
    ("绍兴", &["shaoxing"], 30.0302, 120.5802),
    ("金华", &["jinhua"], 29.0791, 119.6474),
    ("台州", &["taizhou"], 28.6564, 121.4208),
    ("湖州", &["huzhou"], 30.8943, 120.0868),
    ("舟山", &["zhoushan"], 29.9855, 122.2072),
    ("丽水", &["lishui"], 28.4676, 119.9228),
    ("衢州", &["quzhou"], 28.9359, 118.8742),
    ("义乌", &["yiwu"], 29.3069, 120.0750),
    ("青岛", &["qingdao", "tsingtao"], 36.0671, 120.3826),
    ("烟台", &["yantai"], 37.4638, 121.4479),
    ("威海", &["weihai"], 37.5131, 122.1204),
    ("潍坊", &["weifang"], 36.7068, 119.1618),
    ("临沂", &["linyi"], 35.1047, 118.3564),
    ("淄博", &["zibo"], 36.8135, 118.0550),
    ("济宁", &["jining"], 35.4149, 116.5871),
    ("泰安", &["taian"], 36.2003, 117.0876),
    ("大连", &["dalian"], 38.9140, 121.6147),
    ("鞍山", &["anshan"], 41.1086, 122.9946),
    ("丹东", &["dandong"], 40.0008, 124.3544),
    ("吉林", &["jilin"], 43.8378, 126.5496),
    ("延吉", &["yanji"], 42.8913, 129.5089),
    ("齐齐哈尔", &["qiqihar"], 47.3543, 123.9182),
    ("大庆", &["daqing"], 46.5893, 125.1037),
    ("厦门", &["xiamen", "amoy"], 24.4798, 118.0894),
    ("泉州", &["quanzhou"], 24.8741, 118.6757),
    ("漳州", &["zhangzhou"], 24.5130, 117.6471),
    ("莆田", &["putian"], 25.4541, 119.0077),
    ("珠海", &["zhuhai"], 22.2710, 113.5767),
    ("佛山", &["foshan"], 23.0215, 113.1214),
    ("东莞", &["dongguan"], 23.0207, 113.7518),
    ("中山", &["zhongshan"], 22.5176, 113.3928),
    ("惠州", &["huizhou"], 23.1118, 114.4162),
    ("江门", &["jiangmen"], 22.5787, 113.0819),
    ("汕头", &["shantou"], 23.3541, 116.6820),
    ("湛江", &["zhanjiang"], 21.2707, 110.3594),
    ("肇庆", &["zhaoqing"], 23.0472, 112.4651),
    ("清远", &["qingyuan"], 23.6818, 113.0560),
    ("三亚", &["sanya"], 18.2528, 109.5119),
    ("桂林", &["guilin"], 25.2736, 110.2902),
    ("柳州", &["liuzhou"], 24.3264, 109.4281),
    ("北海", &["beihai"], 21.4811, 109.1200),
    ("宜昌", &["yichang"], 30.6919, 111.2865),
    ("襄阳", &["xiangyang"], 32.0089, 112.1224),
    ("荆州", &["jingzhou"], 30.3352, 112.2397),
    ("岳阳", &["yueyang"], 29.3571, 113.1289),
    ("株洲", &["zhuzhou"], 27.8274, 113.1338),
    ("衡阳", &["hengyang"], 26.8936, 112.5719),
    ("张家界", &["zhangjiajie"], 29.1171, 110.4792),
    ("洛阳", &["luoyang"], 34.6197, 112.4540),
    ("开封", &["kaifeng"], 34.7973, 114.3076),
    ("新乡", &["xinxiang"], 35.3030, 113.9268),
    ("南阳", &["nanyang"], 32.9908, 112.5283),
    ("芜湖", &["wuhu"], 31.3525, 118.4331),
    ("黄山", &["huangshan"], 29.7147, 118.3375),
    ("马鞍山", &["maanshan"], 31.6705, 118.5067),
    ("赣州", &["ganzhou"], 25.8318, 114.9336),
    ("九江", &["jiujiang"], 29.7051, 116.0019),
    ("景德镇", &["jingdezhen"], 29.2688, 117.1784),
    ("唐山", &["tangshan"], 39.6309, 118.1802),
    ("保定", &["baoding"], 38.8740, 115.4648),
    ("秦皇岛", &["qinhuangdao"], 39.9354, 119.5996),
    ("廊坊", &["langfang"], 39.5380, 116.6838),
    ("邯郸", &["handan"], 36.6256, 114.5391),
    ("张家口", &["zhangjiakou"], 40.7675, 114.8863),
    ("大同", &["datong"], 40.0768, 113.3001),
    ("包头", &["baotou"], 40.6574, 109.8404),
    ("鄂尔多斯", &["ordos", "eerduosi"], 39.6083, 109.7813),
    ("绵阳", &["mianyang"], 31.4675, 104.6791),
    ("宜宾", &["yibin"], 28.7518, 104.6430),
    ("乐山", &["leshan"], 29.5521, 103.7656),
    ("泸州", &["luzhou"], 28.8718, 105.4423),
    ("遵义", &["zunyi"], 27.7256, 106.9273),
    ("大理", &["dali"], 25.6065, 100.2676),
    ("丽江", &["lijiang"], 26.8550, 100.2278),
    ("西双版纳", &["xishuangbanna", "jinghong"], 22.0089, 100.7978),
    ("咸阳", &["xianyang"], 34.3296, 108.7090),
    ("宝鸡", &["baoji"], 34.3619, 107.2373),
    ("延安", &["yanan"], 36.5853, 109.4898),
    ("天水", &["tianshui"], 34.5809, 105.7249),
    ("敦煌", &["dunhuang"], 40.1421, 94.6620),
    ("喀什", &["kashgar", "kashi"], 39.4704, 75.9897),
    ("伊宁", &["yining"], 43.9169, 81.3241),
    // 国际主要城市
    ("东京", &["tokyo", "とうきょう"], 35.6762, 139.6503),
    ("大阪", &["osaka"], 34.6937, 135.5023),
    ("京都", &["kyoto"], 35.0116, 135.7681),
    ("首尔", &["seoul"], 37.5665, 126.9780),
    ("釜山", &["busan"], 35.1796, 129.0756),
    ("新加坡", &["singapore"], 1.3521, 103.8198),
    ("曼谷", &["bangkok"], 13.7563, 100.5018),
    ("吉隆坡", &["kuala lumpur"], 3.1390, 101.6869),
    ("雅加达", &["jakarta"], -6.2088, 106.8456),
    ("河内", &["hanoi"], 21.0285, 105.8542),
    ("胡志明市", &["ho chi minh", "saigon"], 10.8231, 106.6297),
    ("迪拜", &["dubai"], 25.2048, 55.2708),
    ("悉尼", &["sydney"], -33.8688, 151.2093),
    ("墨尔本", &["melbourne"], -37.8136, 144.9631),
    ("奥克兰", &["auckland"], -36.8485, 174.7633),
    ("伦敦", &["london"], 51.5074, -0.1278),
    ("巴黎", &["paris"], 48.8566, 2.3522),
    ("柏林", &["berlin"], 52.5200, 13.4050),
    ("慕尼黑", &["munich"], 48.1351, 11.5820),
    ("法兰克福", &["frankfurt"], 50.1109, 8.6821),
    ("罗马", &["rome"], 41.9028, 12.4964),
    ("马德里", &["madrid"], 40.4168, -3.7038),
    ("阿姆斯特丹", &["amsterdam"], 52.3676, 4.9041),
    ("苏黎世", &["zurich"], 47.3769, 8.5417),
    ("莫斯科", &["moscow"], 55.7558, 37.6173),
    ("纽约", &["new york", "nyc"], 40.7128, -74.0060),
    ("洛杉矶", &["los angeles", "la"], 34.0522, -118.2437),
    ("旧金山", &["san francisco", "sf"], 37.7749, -122.4194),
    ("西雅图", &["seattle"], 47.6062, -122.3321),
    ("芝加哥", &["chicago"], 41.8781, -87.6298),
    ("波士顿", &["boston"], 42.3601, -71.0589),
    ("多伦多", &["toronto"], 43.6532, -79.3832),
    ("温哥华", &["vancouver"], 49.2827, -123.1207),
];

fn strip_cn_admin_suffix(s: &str) -> &str {
    const SUFFIXES: &[&str] = &[
        "特别行政区",
        "自治区",
        "自治州",
        "地区",
        "市",
        "区",
        "县",
        "省",
        "盟",
    ];
    let trimmed = s.trim();
    for suffix in SUFFIXES {
        if let Some(stem) = trimmed.strip_suffix(suffix) {
            if stem.chars().count() >= 2 {
                return stem;
            }
        }
    }
    trimmed
}

fn lookup_builtin_city(input: &str) -> Option<(String, f64, f64)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = strip_cn_admin_suffix(trimmed);
    let mut candidates = vec![trimmed.to_lowercase()];
    let stripped_lower = stripped.to_lowercase();
    if stripped_lower != candidates[0] {
        candidates.push(stripped_lower);
    }

    for cand in &candidates {
        for &(name, aliases, lat, lon) in BUILTIN_CITIES {
            if name.eq_ignore_ascii_case(cand) || name == cand {
                return Some((name.to_string(), lat, lon));
            }
            if aliases.iter().any(|a| a.eq_ignore_ascii_case(cand)) {
                return Some((name.to_string(), lat, lon));
            }
        }
    }
    None
}

fn geocode_open_meteo(query: &str) -> Result<Option<(String, f64, f64)>, String> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=3&language=zh&format=json",
        winhttp::url_encode_component(query)
    );
    let (status, body) = winhttp::get_text(&url, 8000, 128 * 1024)?;
    if status != 200 {
        return Err(format!("open-meteo geocoding HTTP {}", status));
    }
    let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let Some(first) = val
        .get("results")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
    else {
        return Ok(None);
    };
    let name = first
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(query)
        .to_string();
    let lat = first
        .get("latitude")
        .and_then(|v| v.as_f64())
        .ok_or("missing latitude")?;
    let lon = first
        .get("longitude")
        .and_then(|v| v.as_f64())
        .ok_or("missing longitude")?;
    Ok(Some((name, lat, lon)))
}

fn geocode_nominatim(query: &str, display_fallback: &str) -> Result<Option<(String, f64, f64)>, String> {
    let url = format!(
        "https://nominatim.openstreetmap.org/search?q={}&format=json&limit=1&accept-language=zh-CN",
        winhttp::url_encode_component(query)
    );
    let opts = HttpRequestOptions {
        timeout_ms: 8000,
        max_bytes: 128 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    };
    let resp = winhttp::request(
        "GET",
        &url,
        &[("User-Agent", WEATHER_USER_AGENT)],
        None,
        &opts,
    )?;
    if resp.status != 200 {
        return Err(format!("nominatim HTTP {}", resp.status));
    }
    let val: serde_json::Value = serde_json::from_str(&resp.body).map_err(|e| e.to_string())?;
    let Some(first) = val.as_array().and_then(|a| a.first()) else {
        return Ok(None);
    };
    let lat = first
        .get("lat")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or("nominatim missing lat")?;
    let lon = first
        .get("lon")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or("nominatim missing lon")?;
    let raw_name = first
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(display_fallback);
    let name = strip_cn_admin_suffix(raw_name).to_string();
    Ok(Some((name, lat, lon)))
}

fn geocode_city(city: &str) -> Result<(String, f64, f64), String> {
    if let Some(hit) = lookup_builtin_city(city) {
        return Ok(hit);
    }

    let trimmed = city.trim();
    let stripped = strip_cn_admin_suffix(trimmed);
    let mut queries = vec![trimmed];
    if stripped != trimmed {
        queries.push(stripped);
    }

    let mut last_net_err: Option<String> = None;
    let mut any_succeeded = false;

    for q in &queries {
        match geocode_open_meteo(q) {
            Ok(Some(res)) => return Ok(res),
            Ok(None) => {
                any_succeeded = true;
            }
            Err(e) => {
                warn!("open-meteo geocoding failed for '{}': {}", q, e);
                last_net_err = Some(e);
            }
        }
    }

    for q in &queries {
        match geocode_nominatim(q, stripped) {
            Ok(Some(res)) => return Ok(res),
            Ok(None) => {
                any_succeeded = true;
            }
            Err(e) => {
                warn!("nominatim geocoding failed for '{}': {}", q, e);
                last_net_err = Some(e);
            }
        }
    }

    if any_succeeded {
        Err(format!("未找到城市「{}」", trimmed))
    } else {
        Err(last_net_err.unwrap_or_else(|| format!("地理编码失败「{}」", trimmed)))
    }
}

fn valid_place_name(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && *s != "-" && *s != "—" && *s != "--")
}

fn normalize_located_city(raw_city: &str) -> String {
    let Some(trimmed) = valid_place_name(Some(raw_city)) else {
        return "本地".to_string();
    };
    if let Some((cn_name, _, _)) = lookup_builtin_city(trimmed) {
        return cn_name;
    }
    trimmed.to_string()
}

fn pick_location_name(val: &serde_json::Value, fields: &[&str]) -> String {
    for key in fields {
        if let Some(name) = valid_place_name(val.get(*key).and_then(|v| v.as_str())) {
            return normalize_located_city(name);
        }
    }
    "本地".to_string()
}

fn is_weather_cache_stale(updated_at_ms: u64, now_ms: u64, max_age_ms: u64) -> bool {
    match now_ms.checked_sub(updated_at_ms) {
        Some(age) => age >= max_age_ms,
        // Clock jumped backwards so cached timestamp is in the future: force refresh.
        None => true,
    }
}

fn auto_locate() -> Result<(String, f64, f64), String> {
    if let Ok((200, body)) = winhttp::get_text("https://ipwho.is/", 6000, 64 * 1024) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
            if val.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
                if let (Some(lat), Some(lon)) = (
                    val.get("latitude").and_then(|v| v.as_f64()),
                    val.get("longitude").and_then(|v| v.as_f64()),
                ) {
                    let city = pick_location_name(&val, &["city", "region", "country"]);
                    return Ok((city, lat, lon));
                }
            }
        }
    }

    if let Ok((200, body)) = winhttp::get_text("http://ip-api.com/json/?lang=zh-CN", 6000, 64 * 1024) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
            if let (Some(lat), Some(lon)) = (
                val.get("lat").and_then(|v| v.as_f64()),
                val.get("lon").and_then(|v| v.as_f64()),
            ) {
                let city = pick_location_name(&val, &["city", "regionName", "country"]);
                return Ok((city, lat, lon));
            }
        }
    }

    let (status, body) = winhttp::get_text("https://ipinfo.io/json", 6000, 64 * 1024)?;
    if status != 200 {
        return Err(format!("ipinfo HTTP {}", status));
    }
    let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let loc = val
        .get("loc")
        .and_then(|v| v.as_str())
        .ok_or("ipinfo missing loc")?;
    let (lat_s, lon_s) = loc.split_once(',').ok_or("ipinfo invalid loc")?;
    let lat = lat_s.trim().parse::<f64>().map_err(|e| e.to_string())?;
    let lon = lon_s.trim().parse::<f64>().map_err(|e| e.to_string())?;
    let city = pick_location_name(&val, &["city", "region", "country"]);
    Ok((city, lat, lon))
}

fn fetch_open_meteo(city_name: &str, lat: f64, lon: f64) -> Result<WeatherPayload, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m&hourly=temperature_2m,weather_code,precipitation_probability,wind_speed_10m,wind_direction_10m,is_day&forecast_hours=24&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset&timezone=auto&forecast_days=7",
        lat, lon
    );
    let (status, body) = winhttp::get_text(&url, 9000, 256 * 1024)?;
    if status != 200 {
        return Err(format!("open-meteo HTTP {}", status));
    }
    parse_weather_response(city_name.to_string(), &body)
}

fn met_symbol_to_wmo(symbol: &str) -> u8 {
    let base = symbol
        .split('_')
        .next()
        .unwrap_or(symbol)
        .to_ascii_lowercase();
    if base.contains("thunder") {
        return 95;
    }
    if base.contains("sleet") {
        return 66;
    }
    if base.contains("heavysnow") {
        return 75;
    }
    if base.contains("lightsnow") {
        return 71;
    }
    if base.contains("snowshowers") {
        return 85;
    }
    if base.contains("snow") {
        return 73;
    }
    if base.contains("heavyrain") {
        return 65;
    }
    if base.contains("rainshowers") {
        return 80;
    }
    if base.contains("lightrain") {
        return 61;
    }
    if base.contains("rain") {
        return 63;
    }
    match base.as_str() {
        "clearsky" => 0,
        "fair" => 1,
        "partlycloudy" => 2,
        "cloudy" => 3,
        "fog" => 45,
        _ => 2,
    }
}

fn estimate_tz_offset_secs(lat: f64, lon: f64) -> i32 {
    if (18.0..=54.0).contains(&lat) && (73.0..=135.0).contains(&lon) {
        return 8 * 3600;
    }
    ((lon / 15.0).round() as i32).clamp(-12, 14) * 3600
}

fn approx_sunrise_sunset(
    lat: f64,
    lon: f64,
    date: NaiveDate,
    tz_offset_hours: f64,
) -> (Option<String>, Option<String>) {
    let doy = date.ordinal() as f64;
    let gamma = (2.0 * std::f64::consts::PI / 365.0) * (doy - 1.0);
    let decl = 0.006918
        - 0.399912 * gamma.cos()
        + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    let eqtime = 229.18
        * (0.000075
            + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    let lat_rad = lat.to_radians();
    let cos_ha =
        (90.833_f64.to_radians().cos() / (lat_rad.cos() * decl.cos())) - lat_rad.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return (None, None);
    }
    let ha_deg = cos_ha.acos().to_degrees();
    let format_mins = |utc_mins: f64| -> String {
        let local = (utc_mins + tz_offset_hours * 60.0).rem_euclid(1440.0).round() as u32 % 1440;
        format!("{:02}:{:02}", local / 60, local % 60)
    };
    let sunrise_utc = 720.0 - 4.0 * (lon + ha_deg) - eqtime;
    let sunset_utc = 720.0 - 4.0 * (lon - ha_deg) - eqtime;
    (
        Some(format_mins(sunrise_utc)),
        Some(format_mins(sunset_utc)),
    )
}

fn is_hhmm_day(hhmm: &str, sunrise: Option<&str>, sunset: Option<&str>, fallback_hour: u8) -> bool {
    if let (Some(sr), Some(ss)) = (sunrise, sunset) {
        return hhmm >= sr && hhmm < ss;
    }
    (6..18).contains(&fallback_hour)
}

fn calc_apparent_temp_c(temp_c: f32, humidity: u32, wind_kmh: f32) -> f32 {
    let rh = humidity as f32;
    if temp_c <= 10.0 && wind_kmh >= 4.8 {
        13.12 + 0.6215 * temp_c - 11.37 * wind_kmh.powf(0.16) + 0.3965 * temp_c * wind_kmh.powf(0.16)
    } else if temp_c >= 26.0 && rh >= 40.0 {
        temp_c + 0.33 * (rh / 100.0 * 6.105 * (17.27 * temp_c / (237.7 + temp_c)).exp()) - 0.7 * (wind_kmh / 3.6) - 4.0
    } else {
        temp_c
    }
}

fn parse_met_no_response(
    city_name: String,
    lat: f64,
    lon: f64,
    body: &str,
) -> Result<WeatherPayload, String> {
    let val: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let series = val
        .get("properties")
        .and_then(|p| p.get("timeseries"))
        .and_then(|t| t.as_array())
        .filter(|a| !a.is_empty())
        .ok_or("met.no missing timeseries")?;

    let tz_secs = estimate_tz_offset_secs(lat, lon);
    let offset = FixedOffset::east_opt(tz_secs).unwrap_or_else(|| FixedOffset::east_opt(8 * 3600).unwrap());

    let extract_symbol = |data: Option<&serde_json::Value>| -> Option<String> {
        let d = data?;
        for k in ["next_1_hours", "next_6_hours", "next_12_hours"] {
            if let Some(code) = d
                .get(k)
                .and_then(|n| n.get("summary"))
                .and_then(|s| s.get("symbol_code"))
                .and_then(|v| v.as_str())
            {
                return Some(code.to_string());
            }
        }
        None
    };

    let extract_rain_prob = |data: Option<&serde_json::Value>, wmo: u8| -> u32 {
        let precip_mm = data
            .and_then(|d| {
                d.get("next_1_hours")
                    .or_else(|| d.get("next_6_hours"))
                    .and_then(|n| n.get("details"))
                    .and_then(|dt| dt.get("precipitation_amount"))
                    .and_then(|v| v.as_f64())
            })
            .unwrap_or(0.0);
        if precip_mm >= 1.5 {
            85
        } else if precip_mm >= 0.3 {
            65
        } else if precip_mm > 0.0 {
            40
        } else if matches!(wmo, 51..=67 | 71..=77 | 80..=99) {
            50
        } else {
            0
        }
    };

    struct DayAcc {
        high_c: f32,
        low_c: f32,
        codes: Vec<u8>,
        noon_code: Option<u8>,
        max_rain: u32,
    }

    let mut daily_map: BTreeMap<String, DayAcc> = BTreeMap::new();
    let mut hourly = Vec::new();
    let mut current_tuple: Option<(f32, u32, f32, u8, bool, Option<String>, Option<String>)> = None;

    for (idx, item) in series.iter().enumerate() {
        let Some(time_str) = item.get("time").and_then(|v| v.as_str()) else {
            continue;
        };
        let Ok(dt_utc) = DateTime::parse_from_rfc3339(time_str) else {
            continue;
        };
        let dt_local = dt_utc.with_timezone(&offset);
        let date_str = dt_local.format("%Y-%m-%d").to_string();
        let hhmm_str = dt_local.format("%H:%M").to_string();
        let hour = dt_local.hour() as u8;

        let data = item.get("data");
        let inst = data
            .and_then(|d| d.get("instant"))
            .and_then(|i| i.get("details"));
        let Some(inst) = inst else { continue };

        let temp_c = inst.get("air_temperature").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let humidity = inst
            .get("relative_humidity")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            .round() as u32;
        let wind_ms = inst.get("wind_speed").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let wind_kmh = (wind_ms * 3.6) as f32;
        let wind_dir_deg = inst
            .get("wind_from_direction")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            .round() as u32;
        let symbol = extract_symbol(data);
        let wmo = symbol.as_deref().map(met_symbol_to_wmo).unwrap_or(2);
        let rain_prob = extract_rain_prob(data, wmo);

        let (sr, ss) = approx_sunrise_sunset(lat, lon, dt_local.date_naive(), tz_secs as f64 / 3600.0);
        let is_day_slot = symbol
            .as_deref()
            .and_then(|s| {
                if s.ends_with("_day") {
                    Some(true)
                } else if s.ends_with("_night") {
                    Some(false)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| is_hhmm_day(&hhmm_str, sr.as_deref(), ss.as_deref(), hour));

        if idx == 0 {
            current_tuple = Some((temp_c, humidity, wind_kmh, wmo, is_day_slot, sr.clone(), ss.clone()));
        }

        if hourly.len() < 24 {
            hourly.push(WeatherHourDto {
                time: dt_local.format("%Y-%m-%dT%H:%M").to_string(),
                hour,
                temp_c,
                weather_code: wmo,
                rain_prob,
                wind_kmh,
                wind_dir_deg,
                is_day: is_day_slot,
            });
        }

        let entry = daily_map.entry(date_str).or_insert_with(|| DayAcc {
            high_c: temp_c,
            low_c: temp_c,
            codes: Vec::new(),
            noon_code: None,
            max_rain: rain_prob,
        });
        if temp_c > entry.high_c {
            entry.high_c = temp_c;
        }
        if temp_c < entry.low_c {
            entry.low_c = temp_c;
        }
        if rain_prob > entry.max_rain {
            entry.max_rain = rain_prob;
        }
        entry.codes.push(wmo);
        if (11..=14).contains(&hour) && entry.noon_code.is_none() {
            entry.noon_code = Some(wmo);
        }
    }

    let (temp_c, humidity, wind_kmh, weather_code, is_day, sunrise, sunset) =
        current_tuple.ok_or("met.no empty valid datapoints")?;

    let mut forecast = Vec::new();
    for (idx, (date, acc)) in daily_map.into_iter().take(7).enumerate() {
        let code = acc
            .noon_code
            .or_else(|| acc.codes.iter().copied().max())
            .unwrap_or(weather_code);
        forecast.push(WeatherDayDto {
            label: weekday_label(&date, idx),
            date,
            high_c: acc.high_c,
            low_c: acc.low_c,
            weather_code: code,
            condition: describe_wmo_code(code).to_string(),
            rain_prob: acc.max_rain,
        });
    }

    Ok(WeatherPayload {
        city: city_name,
        temp_c,
        feels_like_c: calc_apparent_temp_c(temp_c, humidity, wind_kmh),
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
        us_aqi: None,
        pm2_5: None,
    })
}

fn fetch_met_no(city_name: &str, lat: f64, lon: f64) -> Result<WeatherPayload, String> {
    let url = format!(
        "https://api.met.no/weatherapi/locationforecast/2.0/compact?lat={:.4}&lon={:.4}",
        lat, lon
    );
    let opts = HttpRequestOptions {
        timeout_ms: 9000,
        max_bytes: 512 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    };
    let resp = winhttp::request(
        "GET",
        &url,
        &[("User-Agent", WEATHER_USER_AGENT)],
        None,
        &opts,
    )?;
    if resp.status != 200 {
        return Err(format!("met.no HTTP {}", resp.status));
    }
    parse_met_no_response(city_name.to_string(), lat, lon, &resp.body)
}

fn wwo_code_to_wmo(code: u16) -> u8 {
    match code {
        113 => 0,
        116 => 2,
        119 | 122 => 3,
        143 | 248 | 260 => 45,
        176 | 263 | 266 | 293 | 296 | 353 => 61,
        179 | 182 | 185 | 281 | 284 | 311 | 314 | 317 | 350 | 362 | 365 | 374 | 377 => 66,
        200 | 386 | 389 | 392 | 395 => 95,
        227 | 230 | 323 | 326 | 329 | 332 | 368 => 71,
        335 | 338 | 371 => 75,
        299 | 302 | 356 => 63,
        305 | 308 | 359 => 65,
        _ => 2,
    }
}

fn parse_wttr_hhmm_12h(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (hhmm, ampm) = trimmed.split_once(' ')?;
    let (h_s, m_s) = hhmm.split_once(':')?;
    let mut h = h_s.trim().parse::<u32>().ok()?;
    let m = m_s.trim().parse::<u32>().ok()?;
    if ampm.eq_ignore_ascii_case("PM") && h < 12 {
        h += 12;
    } else if ampm.eq_ignore_ascii_case("AM") && h == 12 {
        h = 0;
    }
    Some(format!("{:02}:{:02}", h % 24, m % 60))
}

fn parse_wttr_response(city_name: String, body: &str) -> Result<WeatherPayload, String> {
    let val: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let cur = val
        .get("current_condition")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .ok_or("wttr.in missing current_condition")?;

    let parse_f32 = |obj: &serde_json::Value, key: &str, def: f32| -> f32 {
        obj.get(key)
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<f32>().ok())
                    .or_else(|| v.as_f64().map(|n| n as f32))
            })
            .unwrap_or(def)
    };
    let parse_u32 = |obj: &serde_json::Value, key: &str, def: u32| -> u32 {
        obj.get(key)
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<u32>().ok())
                    .or_else(|| v.as_u64().map(|n| n as u32))
            })
            .unwrap_or(def)
    };

    let temp_c = parse_f32(cur, "temp_C", 0.0);
    let feels_like_c = parse_f32(cur, "FeelsLikeC", temp_c);
    let humidity = parse_u32(cur, "humidity", 0);
    let wind_kmh = parse_f32(cur, "windspeedKmph", 0.0);
    let weather_code = wwo_code_to_wmo(parse_u32(cur, "weatherCode", 116) as u16);

    let weather_days = val.get("weather").and_then(|v| v.as_array());
    let mut sunrise = None;
    let mut sunset = None;
    let mut forecast = Vec::new();
    let mut hourly = Vec::new();

    if let Some(days) = weather_days {
        if let Some(astro) = days
            .first()
            .and_then(|d| d.get("astronomy"))
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
        {
            sunrise = astro.get("sunrise").and_then(|v| v.as_str()).and_then(parse_wttr_hhmm_12h);
            sunset = astro.get("sunset").and_then(|v| v.as_str()).and_then(parse_wttr_hhmm_12h);
        }

        for (idx, day) in days.iter().take(7).enumerate() {
            let date = day.get("date").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let high_c = parse_f32(day, "maxtempC", temp_c);
            let low_c = parse_f32(day, "mintempC", temp_c);
            let slots = day.get("hourly").and_then(|v| v.as_array());

            let mut day_code = weather_code;
            let mut max_rain = 0u32;

            if let Some(slots) = slots {
                for (s_idx, slot) in slots.iter().enumerate() {
                    let slot_code = wwo_code_to_wmo(parse_u32(slot, "weatherCode", 116) as u16);
                    let rain_prob = parse_u32(slot, "chanceofrain", 0);
                    if rain_prob > max_rain {
                        max_rain = rain_prob;
                    }
                    if s_idx == 4 || slots.len() <= 4 {
                        day_code = slot_code;
                    }

                    if hourly.len() < 24 {
                        let time_raw = parse_u32(slot, "time", (s_idx as u32) * 300);
                        let hour = (time_raw / 100).min(23) as u8;
                        let hhmm = format!("{:02}:00", hour);
                        hourly.push(WeatherHourDto {
                            time: format!("{}T{}", date, hhmm),
                            hour,
                            temp_c: parse_f32(slot, "tempC", temp_c),
                            weather_code: slot_code,
                            rain_prob,
                            wind_kmh: parse_f32(slot, "windspeedKmph", wind_kmh),
                            wind_dir_deg: parse_u32(slot, "winddirDegree", 0),
                            is_day: is_hhmm_day(&hhmm, sunrise.as_deref(), sunset.as_deref(), hour),
                        });
                    }
                }
            }

            forecast.push(WeatherDayDto {
                label: weekday_label(&date, idx),
                date,
                high_c,
                low_c,
                weather_code: day_code,
                condition: describe_wmo_code(day_code).to_string(),
                rain_prob: max_rain,
            });
        }
    }

    let now_local = chrono::Local::now();
    let now_hhmm = now_local.format("%H:%M").to_string();
    let is_day = is_hhmm_day(
        &now_hhmm,
        sunrise.as_deref(),
        sunset.as_deref(),
        now_local.hour() as u8,
    );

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
        us_aqi: None,
        pm2_5: None,
    })
}

fn fetch_wttr(city_name: &str, lat: f64, lon: f64) -> Result<WeatherPayload, String> {
    let url = format!("https://wttr.in/{:.4},{:.4}?format=j1&lang=zh", lat, lon);
    let (status, body) = winhttp::get_text(&url, 9000, 512 * 1024)?;
    if status != 200 {
        return Err(format!("wttr.in HTTP {}", status));
    }
    parse_wttr_response(city_name.to_string(), &body)
}

const EPA_PM25_BREAKPOINTS: &[(f32, f32, f32, f32)] = &[
    (0.0, 9.0, 0.0, 50.0),
    (9.1, 35.4, 51.0, 100.0),
    (35.5, 55.4, 101.0, 150.0),
    (55.5, 125.4, 151.0, 200.0),
    (125.5, 225.4, 201.0, 300.0),
    (225.5, 325.4, 301.0, 400.0),
    (325.5, 500.4, 401.0, 500.0),
];

fn pm25_to_us_aqi(pm25: f32) -> u32 {
    if !pm25.is_finite() || pm25 <= 0.0 {
        return 0;
    }
    let c = (pm25 * 10.0).floor() / 10.0;
    for &(c_lo, c_hi, i_lo, i_hi) in EPA_PM25_BREAKPOINTS {
        if c <= c_hi {
            let val = ((i_hi - i_lo) / (c_hi - c_lo)) * (c - c_lo) + i_lo;
            return val.round().clamp(0.0, 500.0) as u32;
        }
    }
    500
}

fn us_aqi_to_pm25(aqi: u32) -> f32 {
    if aqi == 0 {
        return 0.0;
    }
    let a = aqi.min(500) as f32;
    for &(c_lo, c_hi, i_lo, i_hi) in EPA_PM25_BREAKPOINTS {
        if a <= i_hi {
            let pm = ((c_hi - c_lo) / (i_hi - i_lo)) * (a - i_lo) + c_lo;
            return (pm * 10.0).round() / 10.0;
        }
    }
    500.4
}

fn parse_waqi_mapq_response(
    body: &str,
    lat: f64,
    lon: f64,
) -> Result<(Option<u32>, Option<f32>), String> {
    let items: Vec<serde_json::Value> =
        serde_json::from_str(body).map_err(|e| format!("waqi json: {}", e))?;
    let cos_lat = lat.to_radians().cos().abs().max(0.1);
    let mut best: Option<(f64, u32, Option<f32>)> = None;

    for item in &items {
        let Some(s_lat) = item.get("lat").and_then(|v| v.as_f64()) else {
            continue;
        };
        let Some(s_lon) = item.get("lon").and_then(|v| v.as_f64()) else {
            continue;
        };
        if !s_lat.is_finite() || !s_lon.is_finite() {
            continue;
        }
        let aqi_opt = match item.get("aqi") {
            Some(serde_json::Value::Number(n)) => n.as_i64().filter(|&v| (0..=500).contains(&v)),
            Some(serde_json::Value::String(s)) => {
                s.trim().parse::<i64>().ok().filter(|&v| (0..=500).contains(&v))
            }
            _ => None,
        };
        let Some(aqi_i64) = aqi_opt else {
            continue;
        };
        let aqi_val = aqi_i64 as u32;
        let dlat = s_lat - lat;
        let dlon = (s_lon - lon) * cos_lat;
        let dist2 = dlat * dlat + dlon * dlon;

        let pol = item.get("pol").and_then(|v| v.as_str()).unwrap_or("pm25");
        let pm2_5 = if pol.is_empty() || pol.eq_ignore_ascii_case("pm25") {
            Some(us_aqi_to_pm25(aqi_val))
        } else {
            None
        };

        if best.is_none_or(|(best_d2, _, _)| dist2 < best_d2) {
            best = Some((dist2, aqi_val, pm2_5));
        }
    }

    match best {
        Some((_, aqi, pm2_5)) => Ok((Some(aqi), pm2_5)),
        None => Err("waqi: no valid station in bounds".to_string()),
    }
}

fn fetch_waqi_bounds(lat: f64, lon: f64, delta: f64) -> Result<(Option<u32>, Option<f32>), String> {
    let lat1 = (lat - delta).clamp(-85.0, 85.0);
    let lat2 = (lat + delta).clamp(-85.0, 85.0);
    let lon1 = (lon - delta).clamp(-180.0, 180.0);
    let lon2 = (lon + delta).clamp(-180.0, 180.0);
    let url = format!(
        "https://api.waqi.info/mapq/bounds/?bounds={:.4},{:.4},{:.4},{:.4}",
        lat1, lon1, lat2, lon2
    );
    let proxy_opts = HttpRequestOptions {
        timeout_ms: 10_000,
        max_bytes: 256 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    };
    if let Ok(resp) = winhttp::request("GET", &url, &[], None, &proxy_opts) {
        if resp.status == 200 {
            if let Ok(parsed) = parse_waqi_mapq_response(&resp.body, lat, lon) {
                return Ok(parsed);
            }
        }
    }

    let direct_opts = HttpRequestOptions {
        timeout_ms: 10_000,
        max_bytes: 256 * 1024,
        follow_redirects: true,
        bypass_proxy: true,
    };
    let resp = winhttp::request("GET", &url, &[], None, &direct_opts)?;
    if resp.status != 200 {
        return Err(format!("waqi HTTP {}", resp.status));
    }
    parse_waqi_mapq_response(&resp.body, lat, lon)
}

fn fetch_waqi_air_quality(lat: f64, lon: f64) -> Result<(Option<u32>, Option<f32>), String> {
    match fetch_waqi_bounds(lat, lon, 0.35) {
        Ok(res) => Ok(res),
        Err(_) => fetch_waqi_bounds(lat, lon, 1.0),
    }
}

fn fetch_air_quality(lat: f64, lon: f64) -> Result<(Option<u32>, Option<f32>), String> {
    match fetch_waqi_air_quality(lat, lon) {
        Ok(res) => Ok(res),
        Err(err) => {
            warn!("waqi air-quality failed ({}), falling back to open-meteo", err);
            fetch_open_meteo_air_quality(lat, lon)
        }
    }
}

fn parse_air_quality_response(body: &str) -> Result<(Option<u32>, Option<f32>), String> {
    let val: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let cur = val.get("current").ok_or("missing current air quality")?;
    let pm2_5 = cur
        .get("pm2_5")
        .and_then(|v| v.as_f64())
        .map(|v| (v as f32).max(0.0));
    let us_aqi = cur
        .get("us_aqi")
        .and_then(|v| v.as_f64())
        .map(|v| v.round().clamp(0.0, 500.0) as u32)
        .or_else(|| pm2_5.map(pm25_to_us_aqi));
    Ok((us_aqi, pm2_5))
}

fn fetch_open_meteo_air_quality(lat: f64, lon: f64) -> Result<(Option<u32>, Option<f32>), String> {
    let url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.4}&longitude={:.4}&current=us_aqi,pm2_5&timezone=auto",
        lat, lon
    );
    let proxy_opts = HttpRequestOptions {
        timeout_ms: 10_000,
        max_bytes: 64 * 1024,
        follow_redirects: true,
        bypass_proxy: false,
    };
    if let Ok(resp) = winhttp::request("GET", &url, &[], None, &proxy_opts) {
        if resp.status == 200 {
            if let Ok(parsed) = parse_air_quality_response(&resp.body) {
                return Ok(parsed);
            }
        }
    }

    let direct_opts = HttpRequestOptions {
        timeout_ms: 10_000,
        max_bytes: 64 * 1024,
        follow_redirects: true,
        bypass_proxy: true,
    };
    let resp = winhttp::request("GET", &url, &[], None, &direct_opts)?;
    if resp.status != 200 {
        return Err(format!("open-meteo air-quality HTTP {}", resp.status));
    }
    parse_air_quality_response(&resp.body)
}

fn fetch_weather_sync(city_override: &str) -> Result<WeatherPayload, String> {
    let (city_name, lat, lon) = if city_override.trim().is_empty() {
        auto_locate()?
    } else {
        geocode_city(city_override.trim())?
    };

    let (weather_res, aq_res) = std::thread::scope(|s| {
        let city_ref = city_name.as_str();
        let weather_handle = s.spawn(move || match fetch_open_meteo(city_ref, lat, lon) {
            Ok(payload) => Ok(payload),
            Err(err_om) => {
                warn!("open-meteo weather failed ({}), falling back to met.no", err_om);
                match fetch_met_no(city_ref, lat, lon) {
                    Ok(payload) => Ok(payload),
                    Err(err_met) => {
                        warn!("met.no weather failed ({}), falling back to wttr.in", err_met);
                        fetch_wttr(city_ref, lat, lon).map_err(|err_wttr| {
                            format!(
                                "所有天气源不可用: open-meteo={}; met.no={}; wttr={}",
                                err_om, err_met, err_wttr
                            )
                        })
                    }
                }
            }
        });
        let aq_handle = s.spawn(move || fetch_air_quality(lat, lon));
        let w = weather_handle
            .join()
            .unwrap_or_else(|_| Err("weather fetch thread panicked".to_string()));
        let aq = aq_handle
            .join()
            .unwrap_or_else(|_| Err("air-quality fetch thread panicked".to_string()));
        (w, aq)
    });

    let mut payload = weather_res?;
    match aq_res {
        Ok((us_aqi, pm2_5)) => {
            payload.us_aqi = us_aqi;
            payload.pm2_5 = pm2_5;
        }
        Err(err) => {
            warn!("air-quality fetch failed: {}", err);
        }
    }

    Ok(payload)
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
        us_aqi: None,
        pm2_5: None,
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
            description: "多源实时天气（Open-Meteo / Met Norway / wttr.in 自动回退）、7日与逐小时预报（支持自定义城市）".to_string(),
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
                    if !is_weather_cache_stale(cached.updated_at_ms, now_ms(), 900_000) {
                        if let Ok(json) = serde_json::to_value(&cached) {
                            ctx.emit_data("weather", json);
                        }
                    } else {
                        info!("weather cache stale or from future timestamp; refreshing");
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
                    Ok(Ok(mut payload)) => {
                        if payload.us_aqi.is_none() {
                            if let Some(prev) = cache_path.as_ref().and_then(|p| load_cached(p)) {
                                if prev.city == payload.city && prev.us_aqi.is_some() {
                                    payload.us_aqi = prev.us_aqi;
                                    if payload.pm2_5.is_none() {
                                        payload.pm2_5 = prev.pm2_5;
                                    }
                                }
                            }
                        }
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
                                us_aqi: None,
                                pm2_5: None,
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

    #[test]
    fn builtin_city_lookup_handles_cn_suffixes_and_aliases() {
        let (name1, _, _) = lookup_builtin_city("北京市").unwrap();
        assert_eq!(name1, "北京");

        let (name2, _, _) = lookup_builtin_city("杭州").unwrap();
        assert_eq!(name2, "杭州");

        let (name3, _, _) = lookup_builtin_city("  Shanghai ").unwrap();
        assert_eq!(name3, "上海");

        let (name4, _, _) = lookup_builtin_city("Tokyo").unwrap();
        assert_eq!(name4, "东京");

        let (name5, _, _) = lookup_builtin_city("香港特别行政区").unwrap();
        assert_eq!(name5, "香港");

        assert!(lookup_builtin_city("不存在的火星城市xyz").is_none());
    }

    #[test]
    fn parses_met_no_compact_response() {
        let sample = r#"{
            "properties": {
                "timeseries": [
                    {
                        "time": "2026-12-08T04:00:00Z",
                        "data": {
                            "instant": {
                                "details": {
                                    "air_temperature": 11.2,
                                    "relative_humidity": 62.0,
                                    "wind_from_direction": 135.0,
                                    "wind_speed": 3.0
                                }
                            },
                            "next_1_hours": {
                                "summary": { "symbol_code": "fair_day" },
                                "details": { "precipitation_amount": 0.0 }
                            }
                        }
                    },
                    {
                        "time": "2026-12-08T05:00:00Z",
                        "data": {
                            "instant": {
                                "details": {
                                    "air_temperature": 12.6,
                                    "relative_humidity": 58.0,
                                    "wind_from_direction": 140.0,
                                    "wind_speed": 3.5
                                }
                            },
                            "next_1_hours": {
                                "summary": { "symbol_code": "lightrain_day" },
                                "details": { "precipitation_amount": 0.6 }
                            }
                        }
                    }
                ]
            }
        }"#;
        let parsed = parse_met_no_response("北京".to_string(), 39.9042, 116.4074, sample).unwrap();
        assert_eq!(parsed.city, "北京");
        assert!((parsed.temp_c - 11.2).abs() < 1e-3);
        assert_eq!(parsed.humidity, 62);
        assert_eq!(parsed.weather_code, 1);
        assert!(parsed.is_day);
        assert!(parsed.sunrise.is_some());
        assert!(parsed.sunset.is_some());
        assert_eq!(parsed.hourly.len(), 2);
        assert_eq!(parsed.hourly[0].hour, 12);
        assert_eq!(parsed.hourly[1].weather_code, 61);
        assert_eq!(parsed.hourly[1].rain_prob, 65);
        assert_eq!(parsed.forecast.len(), 1);
        assert!((parsed.forecast[0].high_c - 12.6).abs() < 1e-3);
        assert!((parsed.forecast[0].low_c - 11.2).abs() < 1e-3);
    }

    #[test]
    fn parses_wttr_j1_response() {
        let sample = r#"{
            "current_condition": [{
                "temp_C": "15",
                "FeelsLikeC": "14",
                "humidity": "60",
                "windspeedKmph": "11",
                "weatherCode": "113"
            }],
            "weather": [{
                "date": "2026-12-08",
                "maxtempC": "18",
                "mintempC": "8",
                "astronomy": [{
                    "sunrise": "06:42 AM",
                    "sunset": "04:55 PM"
                }],
                "hourly": [
                    {
                        "time": "0",
                        "tempC": "9",
                        "weatherCode": "116",
                        "chanceofrain": "10",
                        "windspeedKmph": "8",
                        "winddirDegree": "90"
                    },
                    {
                        "time": "1200",
                        "tempC": "17",
                        "weatherCode": "113",
                        "chanceofrain": "0",
                        "windspeedKmph": "12",
                        "winddirDegree": "180"
                    }
                ]
            }]
        }"#;
        let parsed = parse_wttr_response("上海".to_string(), sample).unwrap();
        assert_eq!(parsed.city, "上海");
        assert!((parsed.temp_c - 15.0).abs() < 1e-3);
        assert_eq!(parsed.weather_code, 0);
        assert_eq!(parsed.sunrise.as_deref(), Some("06:42"));
        assert_eq!(parsed.sunset.as_deref(), Some("16:55"));
        assert_eq!(parsed.forecast.len(), 1);
        assert_eq!(parsed.hourly.len(), 2);
        assert_eq!(parsed.hourly[1].hour, 12);
        assert!(!parsed.hourly[0].is_day);
        assert!(parsed.hourly[1].is_day);
    }

    #[test]
    fn parses_air_quality_and_computes_pm25_aqi_fallback() {
        let both = r#"{
            "current": {
                "us_aqi": 72,
                "pm2_5": 21.4
            }
        }"#;
        let (aqi, pm) = parse_air_quality_response(both).unwrap();
        assert_eq!(aqi, Some(72));
        assert!((pm.unwrap() - 21.4).abs() < 1e-3);

        let pm_only = r#"{
            "current": {
                "pm2_5": 9.0
            }
        }"#;
        let (aqi2, pm2) = parse_air_quality_response(pm_only).unwrap();
        assert_eq!(aqi2, Some(50));
        assert!((pm2.unwrap() - 9.0).abs() < 1e-3);

        assert_eq!(pm25_to_us_aqi(0.0), 0);
        assert_eq!(pm25_to_us_aqi(9.0), 50);
        assert_eq!(pm25_to_us_aqi(9.1), 51);
        assert_eq!(pm25_to_us_aqi(35.4), 100);
        assert_eq!(pm25_to_us_aqi(55.4), 150);
        assert_eq!(pm25_to_us_aqi(125.4), 200);
        assert_eq!(pm25_to_us_aqi(225.4), 300);
        assert_eq!(pm25_to_us_aqi(325.4), 400);
        assert_eq!(pm25_to_us_aqi(500.4), 500);
    }

    #[test]
    fn parses_waqi_mapq_picks_nearest_valid_station() {
        let body = r#"[
            {"lat": 30.659, "lon": 104.065, "aqi": "-", "pol": "pm25", "city": "Broken Closest"},
            {"lat": 30.687, "lon": 104.176, "aqi": "42", "pol": "pm25", "city": "Shilidian"},
            {"lat": 30.570, "lon": 104.079, "aqi": "80", "pol": "pm25", "city": "Sanwayao"}
        ]"#;
        let (aqi, pm) = parse_waqi_mapq_response(body, 30.680, 104.170).unwrap();
        assert_eq!(aqi, Some(42));
        assert!((pm.unwrap() - 7.6).abs() < 0.15);

        let o3_body = r#"[
            {"lat": 30.680, "lon": 104.170, "aqi": 35, "pol": "o3", "city": "Ozone Station"}
        ]"#;
        let (aqi2, pm2) = parse_waqi_mapq_response(o3_body, 30.680, 104.170).unwrap();
        assert_eq!(aqi2, Some(35));
        assert!(pm2.is_none());

        assert!(parse_waqi_mapq_response("[]", 30.68, 104.17).is_err());
    }

    #[test]
    fn filters_placeholder_locations_and_future_cache_timestamps() {
        let v = serde_json::json!({
            "city": " - ",
            "region": " — ",
            "country": " 中国 ",
            "regionName": " 浙江 "
        });
        assert_eq!(pick_location_name(&v, &["city", "region", "country"]), "中国");
        assert_eq!(pick_location_name(&v, &["city", "regionName", "country"]), "浙江");
        assert_eq!(normalize_located_city(" - "), "本地");

        assert!(!is_weather_cache_stale(1_000, 1_000 + 899_999, 900_000));
        assert!(is_weather_cache_stale(1_000, 1_000 + 900_000, 900_000));
        assert!(is_weather_cache_stale(2_000, 1_999, 900_000));
    }

    #[test]
    #[ignore = "live network probe against WAQI/Open-Meteo for Chengdu weather & AQI"]
    fn live_probe_chengdu_weather_and_aqi() {
        let payload = fetch_weather_sync("成都").expect("chengdu weather fetch");
        assert_eq!(payload.city, "成都");
        assert!(payload.us_aqi.is_some(), "expected us_aqi to be Some");
        assert!(payload.pm2_5.is_some(), "expected pm2_5 to be Some");
        println!(
            "CHENGDU LIVE: temp_c={:.1}, condition={}, us_aqi={:?}, pm2_5={:?}",
            payload.temp_c, payload.condition, payload.us_aqi, payload.pm2_5
        );
    }
}
