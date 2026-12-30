use super::types::classify_device_kind;

#[derive(Debug, Clone, Copy)]
pub struct UsbReceiverInfo {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    pub kind: &'static str,
    pub shared: bool,
}

const BUILTIN_RECEIVERS: &[UsbReceiverInfo] = &[
    UsbReceiverInfo { vid: 0x2717, pid: 0x5055, name: "小米无线键鼠套装 2", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x045E, pid: 0x07A5, name: "微软无线接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x045E, pid: 0x07B2, name: "微软无线接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x045E, pid: 0x02E6, name: "Xbox 无线适配器", kind: "gamepad", shared: false },
    UsbReceiverInfo { vid: 0x045E, pid: 0x02FE, name: "Xbox 无线适配器", kind: "gamepad", shared: false },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC548, name: "罗技 Bolt 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC52B, name: "罗技 Unifying 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC532, name: "罗技 Unifying 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC539, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC53D, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC53F, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC541, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC543, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC545, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC547, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC54D, name: "罗技 LIGHTSPEED 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC53A, name: "罗技 POWERPLAY 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC52F, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC521, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC525, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC526, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC52E, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC531, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC534, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x046D, pid: 0xC537, name: "罗技 Nano 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x0461, pid: 0x4EC0, name: "Alienware AW610M", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x373B, pid: 0x12E9, name: "ATK A9 Mini+ 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x373B, pid: 0x11D9, name: "ATK/VXE 8K Dongle-L 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x373B, pid: 0x1278, name: "ATK 8K 2.4G 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x373B, pid: 0x1085, name: "ATK/VXE 1K 2.4G 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x3554, pid: 0xF58E, name: "ATK/VXE 1K 2.4G 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x3554, pid: 0xF510, name: "LAMZU 共用 2.4G 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x3554, pid: 0xFA09, name: "CompX 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x3554, pid: 0xFB3E, name: "VGN 2.4G 鼠标接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x258A, pid: 0x01BB, name: "2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x258A, pid: 0x024F, name: "VGN V98 Pro V3 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x391D, pid: 0x1A01, name: "VGN 蜻蜓 3 SE 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x391D, pid: 0x1A05, name: "VGN 蜻蜓 3 大师版+ 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x391D, pid: 0x1A2A, name: "VGN 猎鹰 3 系列 8K 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x391D, pid: 0x2A03, name: "VGN V98 Pro V4 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x391D, pid: 0x2A04, name: "VGN V98 Pro V4 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x391D, pid: 0x2A06, name: "VGN V87 Pro V2 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x391D, pid: 0x2A0A, name: "VGN V98 Pro V4 TIMI 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x3151, pid: 0x5038, name: "VGN Neon75 2.4G 键盘接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x3151, pid: 0x5045, name: "新盟 ZERO1 Pro 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x37D7, pid: 0x2401, name: "飞智黑武士系列 2.4G 接收器", kind: "gamepad", shared: true },
    UsbReceiverInfo { vid: 0x37D7, pid: 0x2501, name: "飞智 APEX5", kind: "gamepad", shared: false },
    UsbReceiverInfo { vid: 0x1D57, pid: 0xFA65, name: "1D57:FA65 2.4G 鼠标接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x1D57, pid: 0xFA60, name: "1D57:FA60 2.4G 鼠标接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x7768, pid: 0x642C, name: "英菲克 IN9 星闪接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x32C2, pid: 0x0027, name: "英菲克 2.4G 键鼠接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x0C45, pid: 0xFEF9, name: "Sonix 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x0C45, pid: 0xFEFA, name: "Sonix 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x0C45, pid: 0xFEFE, name: "Sonix 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x320F, pid: 0x7063, name: "漫步者 HECATE G4M PRO 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x320F, pid: 0x706E, name: "HECATE G3M Pro 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x320F, pid: 0x226F, name: "机械师 G7 2.4G 接收器", kind: "gamepad", shared: false },
    UsbReceiverInfo { vid: 0x320F, pid: 0x5088, name: "2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x320F, pid: 0x5055, name: "狼蛛 SC900PRO 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x35BB, pid: 0xA009, name: "漫步者 HECATE G2 Wireless 7.1 2.4G 接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x35BB, pid: 0xA00B, name: "漫步者 HECATE G5 Max 2.4G 接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x35BB, pid: 0xA213, name: "漫步者 HECATE AIR3 2.4G 接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x35BB, pid: 0xD3FB, name: "漫步者 HECATE 无线鼠标接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x2D99, pid: 0xE049, name: "漫步者花再 Halo Space 2.4G 耳机接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x0B05, pid: 0x1979, name: "ROG 斯巴达 X 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x0B05, pid: 0x193E, name: "ROG 魔导士 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x0B05, pid: 0x1A68, name: "ROG 月刃无线鼠标 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x1532, pid: 0x00B9, name: "雷蛇 Basilisk V3 X HyperSpeed 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x1532, pid: 0x057A, name: "雷蛇 BlackShark V3 2.4G 接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x1A2C, pid: 0x8FFF, name: "黑爵 AK820 MAX PLUS 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x12D1, pid: 0x10DD, name: "华为星跃鼠标 GT 星闪接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x2717, pid: 0x5111, name: "小米电竞鼠标 2 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x2717, pid: 0x87B1, name: "小米无线鼠标 3 彩色舒适版接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x2717, pid: 0x5094, name: "小米无线鼠标舒适版接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x1EA7, pid: 0x0066, name: "1EA7:0066 2.4G 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x04F3, pid: 0x026F, name: "04F3:026F 2.4G 鼠标接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x3837, pid: 0x1001, name: "迈从 K7 Ultra 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x3837, pid: 0x1014, name: "迈从 2.4G 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x3837, pid: 0x1015, name: "迈从 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x3837, pid: 0x1018, name: "迈从 2.4G 接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x3837, pid: 0x3033, name: "迈从 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x3837, pid: 0x600A, name: "迈从 V9 Turbo+ 2.4G 耳机", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x41E4, pid: 0x2001, name: "迈从 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x41E4, pid: 0x2004, name: "迈从 G98 Pro / G98 V2 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x25A7, pid: 0xFA93, name: "达尔优 EM905 双模 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x25A7, pid: 0xFA70, name: "25A7:FA70 2.4G 键盘接收器", kind: "keyboard", shared: true },
    // Rapoo series
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1200, name: "雷柏 VT9 Air 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1412, name: "雷柏 VT3 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1417, name: "雷柏 VT3 MAX 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1421, name: "雷柏 VT3S Max 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1452, name: "雷柏 VT6 Max 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1464, name: "雷柏 VT3S V2 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1466, name: "雷柏 VT9 V2 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x14A2, name: "雷柏 VT3S Air MAX 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1861, name: "雷柏 VT9 Pro Mini 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1871, name: "雷柏 MT760mini 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x407B, name: "雷柏 V500 Pro 2.4G 接收器", kind: "keyboard", shared: false },
    // Rapoo VT V2 series (24AE:1B01..1B21)
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B01, name: "雷柏 VT9S MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B02, name: "雷柏 VT7S MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B03, name: "雷柏 VT4 MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B04, name: "雷柏 VT2S MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B05, name: "雷柏 VT7 MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B06, name: "雷柏 VT3 MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B07, name: "雷柏 VT3S MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B08, name: "雷柏 VT9 MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B09, name: "雷柏 VT2 MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B0A, name: "雷柏 VT1S MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B0B, name: "雷柏 VT8 MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B0C, name: "雷柏 VT3 Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B0D, name: "雷柏 VT3S Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B0E, name: "雷柏 VT7 Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B0F, name: "雷柏 VT7S Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B10, name: "雷柏 VT9 Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B11, name: "雷柏 VT9S Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B12, name: "雷柏 VT2 Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B13, name: "雷柏 VT2S Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B14, name: "雷柏 VT4 Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B15, name: "雷柏 VT8 Air MAX V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B20, name: "雷柏 VT2 RT V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x24AE, pid: 0x1B21, name: "雷柏 VT2 RT MASTER V2 2.4G 鼠标接收器", kind: "mouse", shared: false },
    // Others
    UsbReceiverInfo { vid: 0x054C, pid: 0x0ECC, name: "索尼 PlayStation Link 无线接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x372E, pid: 0x103D, name: "前行者 S9 Pro 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x3654, pid: 0x6901, name: "寸渊影弑 2.4G 耳机接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x040B, pid: 0xF779, name: "竹林鸟 ZG2 2.0 无线接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x17EF, pid: 0x60F2, name: "ThinkPad 2.4G 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x0951, pid: 0x16C4, name: "HyperX Cloud Flight 无线接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x03F0, pid: 0x098D, name: "HyperX Cloud Alpha Wireless 接收器", kind: "headphones", shared: false },
    UsbReceiverInfo { vid: 0x38A6, pid: 0x28E9, name: "狼蛛 AULA SC800 Max 无线接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x093A, pid: 0x522C, name: "093A:522C 2.4G 鼠标接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x362D, pid: 0xD107, name: "京东京造 M5 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x248D, pid: 0x5B5F, name: "狼蛛 SC580SE 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x374A, pid: 0xA329, name: "瓦尔基里 VK M5 PRO 2.4G 接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x3537, pid: 0x1098, name: "盖世小鸡 启明星2 2.4G 接收器", kind: "gamepad", shared: false },
    UsbReceiverInfo { vid: 0x388D, pid: 0x0001, name: "洛斐小顺 Flow 2 2.4G 接收器", kind: "keyboard", shared: false },
    UsbReceiverInfo { vid: 0x7768, pid: 0x6426, name: "黑爵 AJ159 NL 星闪接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x0B05, pid: 0x1DBF, name: "ROG Gladius IV Ace 鼠标接收器", kind: "mouse", shared: false },
    UsbReceiverInfo { vid: 0x36B0, pid: 0x3002, name: "36B0:3002 2.4G 键盘接收器", kind: "keyboard", shared: true },
    UsbReceiverInfo { vid: 0x1532, pid: 0x00B3, name: "雷蛇 HyperPolling 鼠标接收器", kind: "mouse", shared: true },
    UsbReceiverInfo { vid: 0x1532, pid: 0x00C1, name: "雷蛇 Viper V3 Pro 2.4G 接收器", kind: "mouse", shared: false },
];

fn is_generic_receiver_product(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower == "usb receiver"
        || lower == "wireless receiver"
        || lower == "2.4g wireless receiver"
        || lower == "2.4g receiver"
        || lower == "usb input device"
        || lower == "hid-compliant device"
        || lower == "hid-compliant mouse"
        || lower == "hid-compliant keyboard"
        || lower == "usb gaming mouse"
        || lower == "wireless gaming receiver"
        || lower == "usb composite device"
        || lower.starts_with("符合 hid")
        || lower.starts_with("usb 输入设备")
}

pub fn is_xbox_wireless_adapter(vid: u16, pid: u16) -> bool {
    vid == 0x045E && matches!(pid, 0x02E6 | 0x02FE)
}

pub fn parse_vid_pid_from_instance(instance: &str) -> Option<(u16, u16)> {
    let upper = instance.to_ascii_uppercase();
    let vid_pos = upper.find("VID_")?;
    let vid_hex = upper.get(vid_pos + 4..vid_pos + 8)?;
    let pid_pos = upper[vid_pos + 8..].find("PID_")?;
    let pid_start = vid_pos + 8 + pid_pos + 4;
    let pid_hex = upper.get(pid_start..pid_start + 4)?;
    let vid = u16::from_str_radix(vid_hex, 16).ok()?;
    let pid = u16::from_str_radix(pid_hex, 16).ok()?;
    Some((vid, pid))
}

/// Resolves a known 2.4G USB receiver name and device kind, refining shared receivers
/// with the reported USB product string when specific.
pub fn lookup_usb_receiver(
    vid: u16,
    pid: u16,
    product_string: Option<&str>,
) -> Option<(String, &'static str)> {
    let entry = BUILTIN_RECEIVERS
        .iter()
        .find(|item| item.vid == vid && item.pid == pid)?;

    let specific_product = product_string
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_generic_receiver_product(s));

    let resolved_name = match specific_product {
        Some(prod) if vid == 0x320F && pid == 0x5088 && prod.eq_ignore_ascii_case("VGN V98 PRO 2.4G Dongle") => {
            "VGN V98 Pro 2.4G 接收器".to_string()
        }
        Some(prod) if vid == 0x046D && pid == 0xC54D => {
            match prod.to_ascii_lowercase().as_str() {
                "pro x superlight 2" | "g pro x superlight 2" => {
                    "罗技 G PRO X SUPERLIGHT 2".to_string()
                }
                "pro x superlight 2 dex" | "g pro x superlight 2 dex" => {
                    "罗技 G PRO X SUPERLIGHT 2 DEX".to_string()
                }
                _ if entry.shared => format!("{} · {}", entry.name, prod),
                _ => entry.name.to_string(),
            }
        }
        Some(prod) if entry.shared => {
            if prod.to_ascii_lowercase().contains(&entry.name.to_ascii_lowercase()) {
                prod.to_string()
            } else {
                format!("{} · {}", entry.name, prod)
            }
        }
        Some(prod) if entry.name.contains(':') => prod.to_string(),
        _ => entry.name.to_string(),
    };

    let resolved_kind = if entry.shared {
        if let Some(prod) = specific_product {
            let inferred = classify_device_kind(prod);
            if inferred != "other" {
                inferred
            } else {
                entry.kind
            }
        } else {
            entry.kind
        }
    } else {
        entry.kind
    };

    Some((resolved_name, resolved_kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_builtin_receivers_and_new_models() {
        assert_eq!(
            lookup_usb_receiver(0x0461, 0x4EC0, None),
            Some(("Alienware AW610M".to_string(), "mouse"))
        );
        assert_eq!(
            lookup_usb_receiver(0x24AE, 0x1B01, None),
            Some(("雷柏 VT9S MAX V2 2.4G 鼠标接收器".to_string(), "mouse"))
        );
        assert_eq!(
            lookup_usb_receiver(0x24AE, 0x1B21, None),
            Some(("雷柏 VT2 RT MASTER V2 2.4G 鼠标接收器".to_string(), "mouse"))
        );
        assert_eq!(
            lookup_usb_receiver(0x054C, 0x0ECC, None),
            Some(("索尼 PlayStation Link 无线接收器".to_string(), "headphones"))
        );
        assert_eq!(
            lookup_usb_receiver(0x3151, 0x5038, None),
            Some(("VGN Neon75 2.4G 键盘接收器".to_string(), "keyboard"))
        );
        assert_eq!(
            lookup_usb_receiver(0x2D99, 0xE049, None),
            Some(("漫步者花再 Halo Space 2.4G 耳机接收器".to_string(), "headphones"))
        );
        assert_eq!(
            lookup_usb_receiver(0x320F, 0x5088, Some("VGN V98 PRO 2.4G Dongle")),
            Some(("VGN V98 Pro 2.4G 接收器".to_string(), "keyboard"))
        );
        assert_eq!(
            lookup_usb_receiver(0x046D, 0xC54D, Some("PRO X SUPERLIGHT 2 DEX")),
            Some(("罗技 G PRO X SUPERLIGHT 2 DEX".to_string(), "mouse"))
        );
    }

    #[test]
    fn refines_shared_receiver_with_specific_product_name() {
        let refined = lookup_usb_receiver(0x046D, 0xC547, Some("PRO X 2 LIGHTSPEED"));
        assert_eq!(
            refined,
            Some(("罗技 LIGHTSPEED 接收器 · PRO X 2 LIGHTSPEED".to_string(), "mouse"))
        );
        let generic_ignored = lookup_usb_receiver(0x046D, 0xC547, Some("USB Receiver"));
        assert_eq!(
            generic_ignored,
            Some(("罗技 LIGHTSPEED 接收器".to_string(), "mouse"))
        );
        let kb_refined = lookup_usb_receiver(0x3554, 0xFA09, Some("VGN N75 Pro Keyboard"));
        assert_eq!(
            kb_refined,
            Some(("CompX 2.4G 键盘接收器 · VGN N75 Pro Keyboard".to_string(), "keyboard"))
        );
    }

    #[test]
    fn parses_vid_pid_and_xbox_adapters() {
        assert_eq!(
            parse_vid_pid_from_instance(r"USB\VID_045E&PID_02FE\123456"),
            Some((0x045E, 0x02FE))
        );
        assert_eq!(
            parse_vid_pid_from_instance(r"HID\VID_24AE&PID_1B08&MI_01\7&abc"),
            Some((0x24AE, 0x1B08))
        );
        assert!(is_xbox_wireless_adapter(0x045E, 0x02E6));
        assert!(is_xbox_wireless_adapter(0x045E, 0x02FE));
        assert!(!is_xbox_wireless_adapter(0x045E, 0x0B12));
    }
}
