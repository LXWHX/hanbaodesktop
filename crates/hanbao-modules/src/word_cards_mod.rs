use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use chrono::Local;
use hanbao_core::{
    ModuleCategory, ModuleManifest, WordCardItemDto, WordCardsPayload, WordCardsQuizOptionDto,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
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

fn today_key() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

struct BuiltinWord {
    id: &'static str,
    word: &'static str,
    reading: &'static str,
    meaning: &'static str,
    example: &'static str,
}

const EN_WORDS: &[BuiltinWord] = &[
    BuiltinWord { id: "en-01", word: "resilient", reading: "/rɪˈzɪliənt/", meaning: "adj. 有韧性的；能迅速恢复的", example: "A resilient system recovers quickly after failure." },
    BuiltinWord { id: "en-02", word: "pragmatic", reading: "/præɡˈmætɪk/", meaning: "adj. 务实的；实用主义的", example: "We took a pragmatic approach to ship on time." },
    BuiltinWord { id: "en-03", word: "ephemeral", reading: "/ɪˈfemərəl/", meaning: "adj. 短暂的；瞬息的", example: "Ephemeral notifications fade out in two seconds." },
    BuiltinWord { id: "en-04", word: "ubiquitous", reading: "/juːˈbɪkwɪtəs/", meaning: "adj. 无处不在的；普及的", example: "Smart devices have become ubiquitous in daily life." },
    BuiltinWord { id: "en-05", word: "concise", reading: "/kənˈsaɪs/", meaning: "adj. 简明扼要的", example: "Keep commit messages concise and descriptive." },
    BuiltinWord { id: "en-06", word: "iterate", reading: "/ˈɪtəreɪt/", meaning: "v. 迭代；反复改进", example: "Teams iterate rapidly based on user feedback." },
    BuiltinWord { id: "en-07", word: "cohesive", reading: "/kəʊˈhiːsɪv/", meaning: "adj. 有凝聚力的；紧密连贯的", example: "A cohesive design system unifies every window." },
    BuiltinWord { id: "en-08", word: "latency", reading: "/ˈleɪtənsi/", meaning: "n. 延迟；潜伏期", example: "Low latency makes desktop animations feel instant." },
    BuiltinWord { id: "en-09", word: "throttle", reading: "/ˈθrɒtl/", meaning: "v. 节流；限制频率", example: "Throttle background polling when idle." },
    BuiltinWord { id: "en-10", word: "leverage", reading: "/ˈlevərɪdʒ/", meaning: "v./n. 充分利用；杠杆作用", example: "Leverage native APIs to save memory." },
    BuiltinWord { id: "en-11", word: "streamline", reading: "/ˈstriːmlaɪn/", meaning: "v. 精简；使流程高效", example: "Auto-save streamlines the settings workflow." },
    BuiltinWord { id: "en-12", word: "ambiguous", reading: "/æmˈbɪɡjuəs/", meaning: "adj. 模棱两可的；含糊的", example: "Avoid ambiguous labels on toggle switches." },
    BuiltinWord { id: "en-13", word: "mitigate", reading: "/ˈmɪtɪɡeɪt/", meaning: "v. 缓解；减轻", example: "Pixel shift helps mitigate OLED burn-in." },
    BuiltinWord { id: "en-14", word: "tangible", reading: "/ˈtændʒəbl/", meaning: "adj. 切实的；可感知的", example: "Spring physics give UI interactions tangible weight." },
    BuiltinWord { id: "en-15", word: "paradigm", reading: "/ˈpærədaɪm/", meaning: "n. 范式；典范", example: "Reactive state updates form a clean paradigm." },
    BuiltinWord { id: "en-16", word: "serendipity", reading: "/ˌserənˈdɪpəti/", meaning: "n. 意外之喜；机缘巧合", example: "Browsing the catalog led to a lucky serendipity." },
    BuiltinWord { id: "en-17", word: "versatile", reading: "/ˈvɜːrsətl/", meaning: "adj. 多才多艺的；多用途的", example: "The dynamic island is a versatile status hub." },
    BuiltinWord { id: "en-18", word: "granular", reading: "/ˈɡrænjələr/", meaning: "adj. 细粒度的；颗粒状的", example: "Per-module toggles offer granular control." },
    BuiltinWord { id: "en-19", word: "subtle", reading: "/ˈsʌtl/", meaning: "adj. 微妙的；精致的", example: "Add a subtle shadow to lift the floating card." },
    BuiltinWord { id: "en-20", word: "robust", reading: "/rəʊˈbʌst/", meaning: "adj. 健壮的；稳固的", example: "Atomic writes keep config storage robust." },
    BuiltinWord { id: "en-21", word: "delegate", reading: "/ˈdelɪɡeɪt/", meaning: "v. 委派；委托", example: "Delegate heavy I/O work to async workers." },
    BuiltinWord { id: "en-22", word: "redundant", reading: "/rɪˈdʌndənt/", meaning: "adj. 冗余的；多余的", example: "Remove redundant polling loops to cut CPU usage." },
    BuiltinWord { id: "en-23", word: "synthesize", reading: "/ˈsɪnθəsaɪz/", meaning: "v. 合成；综合提炼", example: "Synthesize key metrics into one compact capsule." },
    BuiltinWord { id: "en-24", word: "eloquent", reading: "/ˈeləkwənt/", meaning: "adj. 雄辩的；富有表现力的", example: "An eloquent icon communicates without text." },
    BuiltinWord { id: "en-25", word: "persistent", reading: "/pəˈsɪstənt/", meaning: "adj. 持久的；坚持不懈的", example: "Pinned items remain persistent across restarts." },
    BuiltinWord { id: "en-26", word: "calibrate", reading: "/ˈkælɪbreɪt/", meaning: "v. 校准；标定", example: "Calibrate DPI coordinates for mixed monitors." },
    BuiltinWord { id: "en-27", word: "emulate", reading: "/ˈemjuleɪt/", meaning: "v. 仿效；模拟", example: "Emulate natural spring damping for smooth motion." },
    BuiltinWord { id: "en-28", word: "feasible", reading: "/ˈfiːzəbl/", meaning: "adj. 可行的；行得通的", example: "Shipping all three widgets today is feasible." },
    BuiltinWord { id: "en-29", word: "benchmark", reading: "/ˈbentʃmɑːrk/", meaning: "n./v. 基准测试；标杆", example: "Run a benchmark before optimizing hot paths." },
    BuiltinWord { id: "en-30", word: "consensus", reading: "/kənˈsensəs/", meaning: "n. 共识；一致意见", example: "The team reached consensus on the layout spec." },
    BuiltinWord { id: "en-31", word: "allocate", reading: "/ˈæləkeɪt/", meaning: "v. 分配；划拨", example: "Allocate focus blocks before checking email." },
    BuiltinWord { id: "en-32", word: "heuristic", reading: "/hjʊˈrɪstɪk/", meaning: "adj./n. 启发式的；经验法则", example: "A simple heuristic detects fullscreen games." },
    BuiltinWord { id: "en-33", word: "intricate", reading: "/ˈɪntrɪkət/", meaning: "adj. 错综复杂的；精细的", example: "Hide intricate settings behind clean defaults." },
    BuiltinWord { id: "en-34", word: "momentum", reading: "/məˈmentəm/", meaning: "n. 势头；动量", example: "Keep momentum going with small daily goals." },
    BuiltinWord { id: "en-35", word: "nostalgia", reading: "/nɒˈstældʒə/", meaning: "n. 怀旧；思乡之情", example: "Retro instrument panels evoke warm nostalgia." },
    BuiltinWord { id: "en-36", word: "optimal", reading: "/ˈɒptɪməl/", meaning: "adj. 最佳的；最理想的", example: "30 FPS is optimal for idle desktop pets." },
    BuiltinWord { id: "en-37", word: "proficient", reading: "/prəˈfɪʃənt/", meaning: "adj. 精通的；熟练的", example: "Daily flashcards make you proficient in vocabulary." },
    BuiltinWord { id: "en-38", word: "reconcile", reading: "/ˈrekənsaɪl/", meaning: "v. 协调；使一致", example: "Reconcile local cache with fresh telemetry." },
    BuiltinWord { id: "en-39", word: "scarcity", reading: "/ˈskersəti/", meaning: "n. 稀缺；不足", example: "Focus turns time scarcity into clarity." },
    BuiltinWord { id: "en-40", word: "threshold", reading: "/ˈθreʃhəʊld/", meaning: "n. 阈值；门槛", example: "Alert the user below the battery threshold." },
    BuiltinWord { id: "en-41", word: "unanimous", reading: "/juːˈnænɪməs/", meaning: "adj. 一致同意的", example: "There was unanimous praise for the smooth morph." },
    BuiltinWord { id: "en-42", word: "validate", reading: "/ˈvælɪdeɪt/", meaning: "v. 验证；确认有效", example: "Validate break intervals against shift hours." },
    BuiltinWord { id: "en-43", word: "whimsical", reading: "/ˈwɪmzɪkl/", meaning: "adj. 奇思妙想的；俏皮的", example: "A whimsical burger mascot brightens the screen." },
    BuiltinWord { id: "en-44", word: "yield", reading: "/jiːld/", meaning: "v./n. 产生；让出；收益", example: "Consistent review yields lasting memory." },
    BuiltinWord { id: "en-45", word: "zenith", reading: "/ˈzenɪθ/", meaning: "n. 顶点；巅峰", example: "Productivity reaches its zenith in quiet mornings." },
    BuiltinWord { id: "en-46", word: "adaptable", reading: "/əˈdæptəbl/", meaning: "adj. 适应力强的", example: "An adaptable island docks cleanly on any edge." },
    BuiltinWord { id: "en-47", word: "brevity", reading: "/ˈbrevəti/", meaning: "n. 简短；简洁", example: "Capsule badges rely on visual brevity." },
    BuiltinWord { id: "en-48", word: "catalyst", reading: "/ˈkætəlɪst/", meaning: "n. 催化剂；促成因素", example: "A Pomodoro timer acts as a catalyst for deep work." },
    BuiltinWord { id: "en-49", word: "diligent", reading: "/ˈdɪlɪdʒənt/", meaning: "adj. 勤奋的；一丝不苟的", example: "Diligent practice builds effortless fluency." },
    BuiltinWord { id: "en-50", word: "equilibrium", reading: "/ˌiːkwɪˈlɪbriəm/", meaning: "n. 平衡；均衡状态", example: "Hydration and stretch breaks maintain equilibrium." },
    BuiltinWord { id: "en-51", word: "fluctuate", reading: "/ˈflʌktʃueɪt/", meaning: "v. 波动；起伏", example: "CPU load can fluctuate during builds." },
    BuiltinWord { id: "en-52", word: "harmonize", reading: "/ˈhɑːrmənaɪz/", meaning: "v. 使协调；和谐统一", example: "Theme tokens harmonize cards with the pet palette." },
    BuiltinWord { id: "en-53", word: "incentive", reading: "/ɪnˈsentɪv/", meaning: "n. 激励；动力", example: "Watching live earnings adds playful incentive." },
    BuiltinWord { id: "en-54", word: "juxtapose", reading: "/ˌdʒʌkstəˈpəʊz/", meaning: "v. 并列放置；对比", example: "Juxtapose daily income with remaining shift time." },
    BuiltinWord { id: "en-55", word: "kinetic", reading: "/kɪˈnetɪk/", meaning: "adj. 运动的；动力的", example: "Kinetic springs make collapse feel physical." },
    BuiltinWord { id: "en-56", word: "lucid", reading: "/ˈluːsɪd/", meaning: "adj. 清晰明了的；透彻的", example: "Lucid typography helps quick scanning." },
    BuiltinWord { id: "en-57", word: "meticulous", reading: "/məˈtɪkjələs/", meaning: "adj. 一丝不苟的；极其细致的", example: "Meticulous spacing elevates compact panels." },
    BuiltinWord { id: "en-58", word: "nuance", reading: "/ˈnjuːɑːns/", meaning: "n. 细微差别", example: "Light and dark themes preserve contrast nuance." },
    BuiltinWord { id: "en-59", word: "oblivious", reading: "/əˈblɪviəs/", meaning: "adj. 未察觉的；遗忘的", example: "Caps lock lights prevent oblivious password typos." },
    BuiltinWord { id: "en-60", word: "prelude", reading: "/ˈpreljuːd/", meaning: "n. 前奏；序幕", example: "Morning coffee is a pleasant prelude to coding." },
];

const JA_WORDS: &[BuiltinWord] = &[
    BuiltinWord { id: "ja-01", word: "習慣", reading: "しゅうかん (shūkan)", meaning: "n. 习惯", example: "毎日単語を覚える習慣をつける。/ 养成每天背单词的习惯。" },
    BuiltinWord { id: "ja-02", word: "集中", reading: "しゅうちゅう (shūchū)", meaning: "n./v. 集中；专注", example: "二十五分間は仕事に集中する。/ 专注工作二十五分钟。" },
    BuiltinWord { id: "ja-03", word: "休憩", reading: "きゅうけい (kyūkei)", meaning: "n./v. 休息；歇息", example: "昼休みに少し休憩しましょう。/ 午休时稍微休息一下吧。" },
    BuiltinWord { id: "ja-04", word: "進捗", reading: "しんちょく (shinchoku)", meaning: "n. 进度；进展", example: "今日の進捗を確認してください。/ 请确认今天的进度。" },
    BuiltinWord { id: "ja-05", word: "締め切り", reading: "しめきり (shimekiri)", meaning: "n. 截止日期", example: "提出の締め切りは今週の金曜日です。/ 提交截止日期是本周五。" },
    BuiltinWord { id: "ja-06", word: "確認", reading: "かくにん (kakunin)", meaning: "n./v. 确认；核实", example: "設定内容をもう一度確認する。/ 再次确认一下设置内容。" },
    BuiltinWord { id: "ja-07", word: "通知", reading: "つうち (tsūchi)", meaning: "n./v. 通知；提醒", example: "大事な通知を見逃さない。/ 不错过重要的通知。" },
    BuiltinWord { id: "ja-08", word: "切り替え", reading: "きりかえ (kirikae)", meaning: "n. 切换；转换", example: "日本語と英語の入力切り替え。/ 日语和英语的输入切换。" },
    BuiltinWord { id: "ja-09", word: "天気予報", reading: "てんきよほう (tenkiyohō)", meaning: "n. 天气预报", example: "出かける前に天気予報を見る。/ 出门前看一眼天气预报。" },
    BuiltinWord { id: "ja-10", word: "残業", reading: "ざんぎょう (zangyō)", meaning: "n./v. 加班", example: "今日は残業せずに定時で帰る。/ 今天不加班，按时下班。" },
    BuiltinWord { id: "ja-11", word: "給料日", reading: "きゅうりょうび (kyūryōbi)", meaning: "n. 发薪日", example: "今月の給料日が待ち遠しい。/ 好期待这个月的发薪日。" },
    BuiltinWord { id: "ja-12", word: "効率", reading: "こうりつ (kōritsu)", meaning: "n. 效率", example: "作業の効率がぐっと上がった。/ 工作效率一下子提高了。" },
    BuiltinWord { id: "ja-13", word: "目標", reading: "もくひょう (mokuhyō)", meaning: "n. 目标", example: "一日の学習目標を達成した。/ 达成了今天的学习目标。" },
    BuiltinWord { id: "ja-14", word: "記録", reading: "きろく (kiroku)", meaning: "n./v. 记录", example: "水分補給の量を毎日記録する。/ 每天记录喝水量。" },
    BuiltinWord { id: "ja-15", word: "準備", reading: "じゅんび (junbi)", meaning: "n./v. 准备", example: "会議の資料はもう準備できた。/ 会议资料已经准备好了。" },
    BuiltinWord { id: "ja-16", word: "予定", reading: "よてい (yotei)", meaning: "n./v. 预定；计划", example: "明日の予定を手帳に書く。/ 把明天的安排记在手账上。" },
    BuiltinWord { id: "ja-17", word: "約束", reading: "やくそく (yakusoku)", meaning: "n./v. 约定；承诺", example: "友達との約束を守る。/ 遵守和朋友的约定。" },
    BuiltinWord { id: "ja-18", word: "相談", reading: "そうだん (sōdan)", meaning: "n./v. 商量；咨询", example: "困ったときは先輩に相談する。/ 遇到困难时向前辈请教。" },
    BuiltinWord { id: "ja-19", word: "連絡", reading: "れんらく (renraku)", meaning: "n./v. 联系；联络", example: "着いたらすぐ連絡してね。/ 到了之后马上联系我哦。" },
    BuiltinWord { id: "ja-20", word: "返事", reading: "へんじ (henji)", meaning: "n./v. 回复；答复", example: "メールの返事を早めに送る。/ 尽早回复邮件。" },
    BuiltinWord { id: "ja-21", word: "気分転換", reading: "きぶんてんかん (kibuntenkan)", meaning: "n. 转换心情；放松一下", example: "散歩して気分転換しよう。/ 去散个步换换心情吧。" },
    BuiltinWord { id: "ja-22", word: "深呼吸", reading: "しんこきゅう (shinkokyū)", meaning: "n./v. 深呼吸", example: "立ち上がって深呼吸をする。/ 站起来做个深呼吸。" },
    BuiltinWord { id: "ja-23", word: "水分", reading: "すいぶん (suibun)", meaning: "n. 水分", example: "こまめに水分をとりましょう。/ 请勤补水吧。" },
    BuiltinWord { id: "ja-24", word: "健康", reading: "けんこう (kenkō)", meaning: "n./na-adj. 健康", example: "健康第一で無理をしないで。/ 健康第一，不要勉强。" },
    BuiltinWord { id: "ja-25", word: "睡眠", reading: "すいみん (suimin)", meaning: "n. 睡眠", example: "十分な睡眠をとることが大切だ。/ 保证充足的睡眠很重要。" },
    BuiltinWord { id: "ja-26", word: "午前", reading: "ごぜん (gozen)", meaning: "n. 上午", example: "午前中に大事な仕事を片付ける。/ 上午把重要工作处理完。" },
    BuiltinWord { id: "ja-27", word: "午後", reading: "ごご (gogo)", meaning: "n. 下午", example: "午後三時から打ち合わせがある。/ 下午三点有讨论会。" },
    BuiltinWord { id: "ja-28", word: "週末", reading: "しゅうまつ (shūmatsu)", meaning: "n. 周末", example: "週末はゆっくり休みたい。/ 周末想好好休息一下。" },
    BuiltinWord { id: "ja-29", word: "休日", reading: "きゅうじつ (kyūjitsu)", meaning: "n. 休息日；假日", example: "休日はカフェで本を読む。/ 休息日在咖啡馆看书。" },
    BuiltinWord { id: "ja-30", word: "通勤", reading: "つうきん (tsūkin)", meaning: "n./v. 通勤；上下班", example: "通勤時間にポッドキャストを聴く。/ 通勤时间听播客。" },
    BuiltinWord { id: "ja-31", word: "画面", reading: "がめん (gamen)", meaning: "n. 屏幕；画面", example: "画面の明るさを少し下げる。/ 把屏幕亮度稍微调低。" },
    BuiltinWord { id: "ja-32", word: "設定", reading: "せってい (settei)", meaning: "n./v. 设置；设定", example: "変更は自動的に設定に保存される。/ 修改会自动保存到设置中。" },
    BuiltinWord { id: "ja-33", word: "機能", reading: "きのう (kinō)", meaning: "n. 功能；机能", example: "新しい機能を試してみる。/ 试一试新功能。" },
    BuiltinWord { id: "ja-34", word: "保存", reading: "ほぞん (hozon)", meaning: "n./v. 保存", example: "大事なファイルをすぐ保存する。/ 马上保存重要文件。" },
    BuiltinWord { id: "ja-35", word: "検索", reading: "けんさく (kensaku)", meaning: "n./v. 搜索；检索", example: "履歴からキーワードを検索する。/ 从历史记录里搜索关键词。" },
    BuiltinWord { id: "ja-36", word: "改善", reading: "かいぜん (kaizen)", meaning: "n./v. 改善；改进", example: "使いやすさを日々改善する。/ 日复一日地改进易用性。" },
    BuiltinWord { id: "ja-37", word: "開発", reading: "かいはつ (kaihatsu)", meaning: "n./v. 开发；研发", example: "新しいアプリを開発している。/ 正在开发新应用。" },
    BuiltinWord { id: "ja-38", word: "設計", reading: "せっけい (sekkei)", meaning: "n./v. 设计", example: "シンプルで美しい設計を目指す。/ 追求简洁美观的设计。" },
    BuiltinWord { id: "ja-39", word: "経験", reading: "けいけん (keiken)", meaning: "n./v. 经验；经历", example: "たくさんの経験を積む。/ 积累丰富的经验。" },
    BuiltinWord { id: "ja-40", word: "成長", reading: "せいちょう (seichō)", meaning: "n./v. 成长", example: "少しずつでも成長を感じたい。/ 哪怕是一点点也想感受到成长。" },
    BuiltinWord { id: "ja-41", word: "挑戦", reading: "ちょうせん (chōsen)", meaning: "n./v. 挑战", example: "新しい分野に挑戦してみる。/ 尝试挑战新领域。" },
    BuiltinWord { id: "ja-42", word: "解決", reading: "かいけつ (kaiketsu)", meaning: "n./v. 解决", example: "原因を調べて問題を解決する。/ 查明原因并解决问题。" },
    BuiltinWord { id: "ja-43", word: "原因", reading: "げんいん (gen'in)", meaning: "n. 原因", example: "エラーの原因を特定した。/ 定位到了报错的原因。" },
    BuiltinWord { id: "ja-44", word: "結果", reading: "けっか (kekka)", meaning: "n. 结果", example: "テストの結果はすべて合格だった。/ 测试结果全部通过。" },
    BuiltinWord { id: "ja-45", word: "比較", reading: "ひかく (hikaku)", meaning: "n./v. 比较", example: "二つの案を比較して選ぶ。/ 比较两个方案后做出选择。" },
    BuiltinWord { id: "ja-46", word: "選択", reading: "せんたく (sentaku)", meaning: "n./v. 选择", example: "自分に合ったモードを選択する。/ 选择适合自己的模式。" },
    BuiltinWord { id: "ja-47", word: "整理", reading: "せいり (seiri)", meaning: "n./v. 整理", example: "机の上をきれいに整理する。/ 把桌面收拾得整整齐齐。" },
    BuiltinWord { id: "ja-48", word: "片付け", reading: "かたづけ (katazuke)", meaning: "n. 收拾；整理", example: "仕事のあとに部屋を片付ける。/ 下班后收拾房间。" },
    BuiltinWord { id: "ja-49", word: "落ち着く", reading: "おちつく (ochitsuku)", meaning: "v. 冷静下来；安稳", example: "温かいお茶を飲んで落ち着く。/ 喝口热茶静下心来。" },
    BuiltinWord { id: "ja-50", word: "頑張る", reading: "がんばる (ganbaru)", meaning: "v. 加油；努力", example: "今日も一日頑張りましょう。/ 今天一天也一起加油吧。" },
    BuiltinWord { id: "ja-51", word: "お疲れ様", reading: "おつかれさま (otsukaresama)", meaning: "phr. 辛苦了", example: "今日も一日お疲れ様でした！/ 今天一天也辛苦啦！" },
    BuiltinWord { id: "ja-52", word: "順調", reading: "じゅんちょう (junchō)", meaning: "na-adj. 顺利", example: "プロジェクトは順調に進んでいる。/ 项目正在顺利推进。" },
    BuiltinWord { id: "ja-53", word: "便利", reading: "べんり (benri)", meaning: "na-adj. 方便；便利", example: "ショートカットキーはとても便利だ。/ 快捷键非常方便。" },
    BuiltinWord { id: "ja-54", word: "丁寧", reading: "ていねい (teinei)", meaning: "na-adj. 细致；礼貌", example: "一つ一つの細部を丁寧に作る。/ 认真细致地打磨每一个细节。" },
    BuiltinWord { id: "ja-55", word: "静か", reading: "しずか (shizuka)", meaning: "na-adj. 安静", example: "静かな環境で読書をする。/ 在安静的环境里阅读。" },
    BuiltinWord { id: "ja-56", word: "新鮮", reading: "しんせん (shinsen)", meaning: "na-adj. 新鲜", example: "毎朝新鮮な果物を食べる。/ 每天早上吃新鲜水果。" },
    BuiltinWord { id: "ja-57", word: "懐かしい", reading: "なつかしい (natsukashii)", meaning: "i-adj. 令人怀念的", example: "懐かしい曲を聴いて思い出す。/ 听到怀念的歌而回想起来。" },
    BuiltinWord { id: "ja-58", word: "嬉しい", reading: "うれしい (ureshii)", meaning: "i-adj. 高兴；开心", example: "褒められてとても嬉しい。/ 被表扬了好开心。" },
    BuiltinWord { id: "ja-59", word: "楽しい", reading: "たのしい (tanoshii)", meaning: "i-adj. 快乐；有趣", example: "ハンバーガーと過ごす楽しい時間。/ 和小汉堡共度的快乐时光。" },
    BuiltinWord { id: "ja-60", word: "素晴らしい", reading: "すばらしい (subarashii)", meaning: "i-adj. 极好；出色", example: "素晴らしいアイデアが浮かんだ。/ 灵光一现想到了绝妙的点子。" },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WordCardsSettings {
    pub lang: String,
    pub mode: String,
    pub daily_goal: u32,
    pub show_in_capsule: bool,
    pub capsule_rotate_secs: u32,
}

impl Default for WordCardsSettings {
    fn default() -> Self {
        Self {
            lang: "en".to_string(),
            mode: "flashcard".to_string(),
            daily_goal: 15,
            show_in_capsule: true,
            capsule_rotate_secs: 30,
        }
    }
}

impl WordCardsSettings {
    pub fn from_json(v: &serde_json::Value) -> Self {
        let mut s: Self = serde_json::from_value(v.clone()).unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn sanitize(&mut self) {
        if !matches!(self.lang.as_str(), "en" | "ja") {
            self.lang = "en".to_string();
        }
        if !matches!(self.mode.as_str(), "flashcard" | "quiz" | "review") {
            self.mode = "flashcard".to_string();
        }
        self.daily_goal = self.daily_goal.clamp(5, 100);
        if self.capsule_rotate_secs > 0 {
            self.capsule_rotate_secs = self.capsule_rotate_secs.clamp(10, 300);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct CustomWordEntry {
    id: String,
    lang: String,
    word: String,
    reading: String,
    meaning: String,
    example: String,
}

impl Default for CustomWordEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            lang: "en".to_string(),
            word: String::new(),
            reading: String::new(),
            meaning: String::new(),
            example: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct WordCardsPersisted {
    learned_day_key: String,
    learned_today: u32,
    mastered_ids: Vec<String>,
    wrong_counts: HashMap<String, u32>,
    custom_words: Vec<CustomWordEntry>,
}

struct WordCardsInner {
    state_path: Option<PathBuf>,
    settings: Mutex<WordCardsSettings>,
    persisted: Mutex<WordCardsPersisted>,
    cursor: Mutex<usize>,
    notify: Notify,
}

impl WordCardsInner {
    fn load_persisted(path: Option<&PathBuf>) -> WordCardsPersisted {
        let Some(p) = path else {
            return WordCardsPersisted {
                learned_day_key: today_key(),
                ..Default::default()
            };
        };
        let Ok(raw) = std::fs::read_to_string(p) else {
            return WordCardsPersisted {
                learned_day_key: today_key(),
                ..Default::default()
            };
        };
        let mut loaded = serde_json::from_str::<WordCardsPersisted>(&raw).unwrap_or_default();
        if loaded.learned_day_key != today_key() {
            loaded.learned_day_key = today_key();
            loaded.learned_today = 0;
        }
        loaded
    }

    fn save_persisted(&self, p_data: &WordCardsPersisted) {
        let Some(path) = &self.state_path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(p_data) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &json).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    fn pool_for_lang(&self, lang: &str, p_data: &WordCardsPersisted) -> Vec<WordCardItemDto> {
        let mastered_set: HashSet<&str> = p_data.mastered_ids.iter().map(|s| s.as_str()).collect();
        let builtins = if lang == "ja" { JA_WORDS } else { EN_WORDS };
        let mut items: Vec<WordCardItemDto> = builtins
            .iter()
            .map(|b| WordCardItemDto {
                id: b.id.to_string(),
                lang: lang.to_string(),
                word: b.word.to_string(),
                reading: b.reading.to_string(),
                meaning: b.meaning.to_string(),
                example: b.example.to_string(),
                custom: false,
                mastered: mastered_set.contains(b.id),
                wrong_count: *p_data.wrong_counts.get(b.id).unwrap_or(&0),
            })
            .collect();

        for c in &p_data.custom_words {
            if c.lang == lang {
                items.push(WordCardItemDto {
                    id: c.id.clone(),
                    lang: c.lang.clone(),
                    word: c.word.clone(),
                    reading: c.reading.clone(),
                    meaning: c.meaning.clone(),
                    example: c.example.clone(),
                    custom: true,
                    mastered: mastered_set.contains(c.id.as_str()),
                    wrong_count: *p_data.wrong_counts.get(&c.id).unwrap_or(&0),
                });
            }
        }
        items
    }

    fn deck_indices(items: &[WordCardItemDto], mode: &str) -> Vec<usize> {
        if mode == "review" {
            let wrong: Vec<usize> = items
                .iter()
                .enumerate()
                .filter(|(_, it)| it.wrong_count > 0)
                .map(|(i, _)| i)
                .collect();
            if !wrong.is_empty() {
                return wrong;
            }
        }
        let unmastered: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, it)| !it.mastered)
            .map(|(i, _)| i)
            .collect();
        if !unmastered.is_empty() {
            unmastered
        } else {
            (0..items.len()).collect()
        }
    }

    fn build_quiz_options(
        items: &[WordCardItemDto],
        current_idx: usize,
    ) -> Vec<WordCardsQuizOptionDto> {
        let Some(target) = items.get(current_idx) else {
            return Vec::new();
        };
        let mut opts = vec![WordCardsQuizOptionDto {
            id: target.id.clone(),
            meaning: target.meaning.clone(),
        }];
        let total = items.len();
        if total > 1 {
            // Deterministic pseudo-shuffle based on target id & total length
            let seed = target
                .id
                .bytes()
                .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
            let step = (seed % (total - 1)).max(1);
            let mut probe = (current_idx + step) % total;
            let mut attempts = 0;
            while opts.len() < 4 && attempts < total * 2 {
                let cand = &items[probe];
                if cand.id != target.id && !opts.iter().any(|o| o.id == cand.id) {
                    opts.push(WordCardsQuizOptionDto {
                        id: cand.id.clone(),
                        meaning: cand.meaning.clone(),
                    });
                }
                probe = (probe + step.max(1)) % total;
                if probe == current_idx {
                    probe = (probe + 1) % total;
                }
                attempts += 1;
            }
            // Rotate options deterministically so correct answer isn't always first
            let rot = seed % opts.len();
            opts.rotate_left(rot);
        }
        opts
    }

    fn build_payload(&self) -> WordCardsPayload {
        let s = self
            .settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let mut p_data = self
            .persisted
            .lock()
            .map(|mut g| {
                if g.learned_day_key != today_key() {
                    g.learned_day_key = today_key();
                    g.learned_today = 0;
                }
                g.clone()
            })
            .unwrap_or_default();

        let items = self.pool_for_lang(&s.lang, &p_data);
        let deck = Self::deck_indices(&items, &s.mode);
        let current_idx = if deck.is_empty() {
            None
        } else {
            let mut cur = self.cursor.lock().map(|g| *g).unwrap_or(0);
            cur %= deck.len();
            if let Ok(mut g) = self.cursor.lock() {
                *g = cur;
            }
            Some(deck[cur])
        };

        let current = current_idx.and_then(|idx| items.get(idx).cloned());
        let quiz_options = if s.mode == "quiz" {
            current_idx
                .map(|idx| Self::build_quiz_options(&items, idx))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let mastered_count = items.iter().filter(|i| i.mastered).count() as u32;
        let wrong_count = items.iter().filter(|i| i.wrong_count > 0).count() as u32;
        let custom_words = items.iter().filter(|i| i.custom).cloned().collect();
        let _ = &mut p_data;

        WordCardsPayload {
            lang: s.lang,
            mode: s.mode,
            daily_goal: s.daily_goal,
            learned_today: p_data.learned_today,
            total_words: items.len() as u32,
            mastered_count,
            wrong_count,
            show_in_capsule: s.show_in_capsule,
            capsule_rotate_secs: s.capsule_rotate_secs,
            current,
            quiz_options,
            custom_words,
            updated_at_ms: now_ms(),
        }
    }

    fn emit(&self, ctx: &Arc<ModuleContext>) {
        if let Ok(val) = serde_json::to_value(self.build_payload()) {
            ctx.emit_data("word-cards", val);
        }
    }
}

pub struct WordCardsModule {
    inner: Arc<WordCardsInner>,
}

impl WordCardsModule {
    pub fn new(storage_dir: Option<PathBuf>) -> Self {
        let state_path = storage_dir.map(|d| d.join("word_cards_state.json"));
        let persisted = WordCardsInner::load_persisted(state_path.as_ref());
        Self {
            inner: Arc::new(WordCardsInner {
                state_path,
                settings: Mutex::new(WordCardsSettings::default()),
                persisted: Mutex::new(persisted),
                cursor: Mutex::new(0),
                notify: Notify::new(),
            }),
        }
    }

    pub fn apply_action(
        &self,
        ctx: &Arc<ModuleContext>,
        action: &str,
        payload: serde_json::Value,
    ) -> Result<(bool, serde_json::Value), String> {
        let mut settings_changed = false;

        match action {
            "set_settings" => {
                let updated = {
                    let mut guard = self
                        .inner
                        .settings
                        .lock()
                        .map_err(|_| "word-cards lock poisoned".to_string())?;
                    let prev_lang = guard.lang.clone();
                    let prev_mode = guard.mode.clone();
                    if let Some(v) = payload.get("lang").and_then(|x| x.as_str()) {
                        guard.lang = v.to_string();
                    }
                    if let Some(v) = payload.get("mode").and_then(|x| x.as_str()) {
                        guard.mode = v.to_string();
                    }
                    if let Some(v) = payload.get("daily_goal").and_then(|x| x.as_u64()) {
                        guard.daily_goal = v as u32;
                    }
                    if let Some(v) = payload.get("show_in_capsule").and_then(|x| x.as_bool()) {
                        guard.show_in_capsule = v;
                    }
                    if let Some(v) = payload.get("capsule_rotate_secs").and_then(|x| x.as_u64()) {
                        guard.capsule_rotate_secs = v as u32;
                    }
                    guard.sanitize();
                    if guard.lang != prev_lang || guard.mode != prev_mode {
                        if let Ok(mut c) = self.inner.cursor.lock() {
                            *c = 0;
                        }
                    }
                    guard.clone()
                };
                settings_changed = true;
                self.inner.emit(ctx);
                self.inner.notify.notify_waiters();
                let val = serde_json::to_value(&updated).map_err(|e| e.to_string())?;
                return Ok((settings_changed, val));
            }
            "next" => {
                if let Ok(mut c) = self.inner.cursor.lock() {
                    *c = c.wrapping_add(1);
                }
            }
            "prev" => {
                let s = self
                    .inner
                    .settings
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let p_data = self
                    .inner
                    .persisted
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                let items = self.inner.pool_for_lang(&s.lang, &p_data);
                let deck = WordCardsInner::deck_indices(&items, &s.mode);
                if !deck.is_empty() {
                    if let Ok(mut c) = self.inner.cursor.lock() {
                        *c = if *c == 0 { deck.len() - 1 } else { *c - 1 };
                    }
                }
            }
            "know" => {
                let current_id = payload
                    .get("id")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| self.inner.build_payload().current.map(|c| c.id));
                if let Some(id) = current_id {
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        if p.learned_day_key != today_key() {
                            p.learned_day_key = today_key();
                            p.learned_today = 0;
                        }
                        if !p.mastered_ids.contains(&id) {
                            p.mastered_ids.push(id.clone());
                        }
                        p.wrong_counts.remove(&id);
                        p.learned_today = p.learned_today.saturating_add(1);
                        self.inner.save_persisted(&p);
                    }
                }
            }
            "forgot" => {
                let current_id = payload
                    .get("id")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| self.inner.build_payload().current.map(|c| c.id));
                if let Some(id) = current_id {
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        p.mastered_ids.retain(|x| x != &id);
                        let cnt = p.wrong_counts.entry(id).or_insert(0);
                        *cnt = cnt.saturating_add(1);
                        self.inner.save_persisted(&p);
                    }
                    if let Ok(mut c) = self.inner.cursor.lock() {
                        *c = c.wrapping_add(1);
                    }
                }
            }
            "quiz_answer" => {
                let chosen = payload
                    .get("chosen_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string();
                let current_id = payload
                    .get("id")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| self.inner.build_payload().current.map(|c| c.id));
                if let Some(target_id) = current_id {
                    let correct = chosen == target_id;
                    if let Ok(mut p) = self.inner.persisted.lock() {
                        if p.learned_day_key != today_key() {
                            p.learned_day_key = today_key();
                            p.learned_today = 0;
                        }
                        if correct {
                            if !p.mastered_ids.contains(&target_id) {
                                p.mastered_ids.push(target_id.clone());
                            }
                            p.wrong_counts.remove(&target_id);
                            p.learned_today = p.learned_today.saturating_add(1);
                        } else {
                            p.mastered_ids.retain(|x| x != &target_id);
                            let cnt = p.wrong_counts.entry(target_id).or_insert(0);
                            *cnt = cnt.saturating_add(1);
                            if let Ok(mut c) = self.inner.cursor.lock() {
                                *c = c.wrapping_add(1);
                            }
                        }
                        self.inner.save_persisted(&p);
                    }
                }
            }
            "add_custom" => {
                let word = payload
                    .get("word")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let reading = payload
                    .get("reading")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let meaning = payload
                    .get("meaning")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let example = payload
                    .get("example")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let lang = payload
                    .get("lang")
                    .and_then(|x| x.as_str())
                    .map(|s| if s == "ja" { "ja" } else { "en" })
                    .unwrap_or("en")
                    .to_string();
                if word.is_empty() || meaning.is_empty() {
                    return Err("单词和释义不能为空".to_string());
                }
                let id = format!("custom-{}-{}", lang, now_ms());
                if let Ok(mut p) = self.inner.persisted.lock() {
                    p.custom_words.insert(
                        0,
                        CustomWordEntry {
                            id,
                            lang,
                            word,
                            reading,
                            meaning,
                            example,
                        },
                    );
                    self.inner.save_persisted(&p);
                }
            }
            "delete_custom" => {
                let id = payload
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default();
                if let Ok(mut p) = self.inner.persisted.lock() {
                    p.custom_words.retain(|c| c.id != id);
                    p.mastered_ids.retain(|x| x != id);
                    p.wrong_counts.remove(id);
                    self.inner.save_persisted(&p);
                }
            }
            "reset_progress" => {
                let lang = self
                    .inner
                    .settings
                    .lock()
                    .map(|g| g.lang.clone())
                    .unwrap_or_else(|_| "en".to_string());
                if let Ok(mut p) = self.inner.persisted.lock() {
                    let prefix = if lang == "ja" { "ja-" } else { "en-" };
                    let custom_prefix = format!("custom-{}-", lang);
                    p.mastered_ids
                        .retain(|id| !id.starts_with(prefix) && !id.starts_with(&custom_prefix));
                    p.wrong_counts
                        .retain(|id, _| !id.starts_with(prefix) && !id.starts_with(&custom_prefix));
                    self.inner.save_persisted(&p);
                }
                if let Ok(mut c) = self.inner.cursor.lock() {
                    *c = 0;
                }
            }
            other => return Err(format!("unknown word-cards action: {}", other)),
        }

        self.inner.emit(ctx);
        let val = serde_json::to_value(self.inner.build_payload()).map_err(|e| e.to_string())?;
        Ok((settings_changed, val))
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

impl Module for WordCardsModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "word-cards".to_string(),
            name: "随手背词".to_string(),
            description: "内置英/日双语词库，支持闪卡记忆、四选一测验、错词复习与胶囊常驻".to_string(),
            category: ModuleCategory::Productivity,
            icon: "book".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 2".to_string(),
            coming_soon: false,
            overhead_hint: "本地词库 · 零网络".to_string(),
        }
    }

    fn start(
        &self,
        settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let parsed = WordCardsSettings::from_json(&settings);
        if let Ok(mut guard) = self.inner.settings.lock() {
            *guard = parsed;
        }
        let inner = self.inner.clone();

        Box::pin(async move {
            inner.emit(&ctx);
            loop {
                let secs = inner
                    .settings
                    .lock()
                    .map(|g| g.capsule_rotate_secs)
                    .unwrap_or(30);
                if secs == 0 {
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = inner.notify.notified() => {}
                    }
                } else {
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = inner.notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_secs(secs as u64)) => {
                            if let Ok(mut c) = inner.cursor.lock() {
                                *c = c.wrapping_add(1);
                            }
                            inner.emit(&ctx);
                        }
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{ModuleEventSink, ModuleRegistry};
    use hanbao_core::AppEvent;

    struct DummySink;
    impl ModuleEventSink for DummySink {
        fn emit(&self, _event: AppEvent) {}
    }

    #[test]
    fn word_cards_en_ja_switch_know_forgot_quiz_and_custom() {
        let reg = ModuleRegistry::new(Arc::new(DummySink));
        let ctx = reg.context();
        let mod_wc = WordCardsModule::new(None);

        let p0 = mod_wc.inner.build_payload();
        assert_eq!(p0.lang, "en");
        assert!(p0.total_words >= 60);
        let first_en = p0.current.clone().unwrap();

        // Mark forgot -> increments wrong_count
        mod_wc
            .apply_action(&ctx, "forgot", serde_json::json!({ "id": first_en.id }))
            .unwrap();
        let p_after_forgot = mod_wc.inner.build_payload();
        assert_eq!(p_after_forgot.wrong_count, 1);

        // Switch to review mode -> sees the wrong word
        mod_wc
            .apply_action(&ctx, "set_settings", serde_json::json!({ "mode": "review" }))
            .unwrap();
        let p_rev = mod_wc.inner.build_payload();
        assert_eq!(p_rev.current.as_ref().unwrap().id, first_en.id);

        // Mark know -> mastered + clears wrong_count
        mod_wc
            .apply_action(&ctx, "know", serde_json::json!({ "id": first_en.id }))
            .unwrap();
        let p_known = mod_wc.inner.build_payload();
        assert_eq!(p_known.mastered_count, 1);
        assert_eq!(p_known.wrong_count, 0);
        assert_eq!(p_known.learned_today, 1);

        // Switch to Japanese + quiz mode
        mod_wc
            .apply_action(
                &ctx,
                "set_settings",
                serde_json::json!({ "lang": "ja", "mode": "quiz" }),
            )
            .unwrap();
        let p_ja = mod_wc.inner.build_payload();
        assert_eq!(p_ja.lang, "ja");
        assert!(p_ja.total_words >= 60);
        assert_eq!(p_ja.quiz_options.len(), 4);

        // Add & delete custom Japanese word
        mod_wc
            .apply_action(
                &ctx,
                "add_custom",
                serde_json::json!({
                    "lang": "ja",
                    "word": "ハンバーガー",
                    "reading": "hanbāgā",
                    "meaning": "汉堡包",
                    "example": "ハンバーガーが大好きです。"
                }),
            )
            .unwrap();
        let p_custom = mod_wc.inner.build_payload();
        assert_eq!(p_custom.custom_words.len(), 1);
        let cid = p_custom.custom_words[0].id.clone();
        mod_wc
            .apply_action(&ctx, "delete_custom", serde_json::json!({ "id": cid }))
            .unwrap();
        assert!(mod_wc.inner.build_payload().custom_words.is_empty());
    }
}
