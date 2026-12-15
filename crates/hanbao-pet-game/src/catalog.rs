use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    Common,
    Rare,
    Epic,
    Legendary,
}

impl Rarity {
    pub fn weight(self) -> u32 {
        match self {
            Self::Common => 62,
            Self::Rare => 26,
            Self::Epic => 10,
            Self::Legendary => 2,
        }
    }

    pub fn default_price(self) -> u64 {
        match self {
            Self::Common => 400,
            Self::Rare => 1_500,
            Self::Epic => 4_000,
            Self::Legendary => 12_000,
        }
    }

    pub fn duplicate_refund(self, price: u64) -> u64 {
        if price == 0 {
            140
        } else {
            (price as f64 * 0.35).round() as u64
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PaletteDef {
    pub id: &'static str,
    pub name: &'static str,
    pub price: u64,
    pub rarity: Rarity,
}

#[derive(Debug, Clone, Copy)]
pub struct HatDef {
    pub id: &'static str,
    pub name: &'static str,
    pub price: u64,
    pub rarity: Rarity,
}

#[derive(Debug, Clone, Copy)]
pub struct RecipeDef {
    pub id: &'static str,
    pub palette: &'static str,
    pub hat: &'static str,
    pub name: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct MilestoneDef {
    pub taps: u64,
    pub coins: u64,
    pub stack_layers: u8,
    pub label: &'static str,
}

pub const PALETTES: &[PaletteDef] = &[
    PaletteDef {
        id: "none",
        name: "原味默认",
        price: 0,
        rarity: Rarity::Common,
    },
    PaletteDef {
        id: "lava_truffle",
        name: "熔岩黑松露",
        price: 400,
        rarity: Rarity::Common,
    },
    PaletteDef {
        id: "matcha",
        name: "宇治抹茶",
        price: 400,
        rarity: Rarity::Common,
    },
    PaletteDef {
        id: "mango_sunset",
        name: "芒果夕阳",
        price: 1_500,
        rarity: Rarity::Rare,
    },
    PaletteDef {
        id: "cyber",
        name: "赛博霓虹",
        price: 4_000,
        rarity: Rarity::Epic,
    },
];

pub const HATS: &[HatDef] = &[
    HatDef {
        id: "hat_none",
        name: "无头饰",
        price: 0,
        rarity: Rarity::Common,
    },
    HatDef {
        id: "hat_chef",
        name: "厨师帽",
        price: 400,
        rarity: Rarity::Common,
    },
    HatDef {
        id: "hat_crown",
        name: "小皇冠",
        price: 12_000,
        rarity: Rarity::Legendary,
    },
    HatDef {
        id: "hat_headphones",
        name: "监听耳机",
        price: 1_500,
        rarity: Rarity::Rare,
    },
];

pub const RECIPES: &[RecipeDef] = &[
    RecipeDef {
        id: "recipe_michelin_classic",
        palette: "none",
        hat: "hat_chef",
        name: "《米其林经典堡》",
    },
    RecipeDef {
        id: "recipe_night_coder",
        palette: "lava_truffle",
        hat: "hat_headphones",
        name: "《深夜码农堡》",
    },
    RecipeDef {
        id: "recipe_royal_matcha",
        palette: "matcha",
        hat: "hat_crown",
        name: "《皇家抹茶甜点堡》",
    },
    RecipeDef {
        id: "recipe_mango_fiesta",
        palette: "mango_sunset",
        hat: "hat_crown",
        name: "《热带芒果皇堡》",
    },
    RecipeDef {
        id: "recipe_cyber_dj",
        palette: "cyber",
        hat: "hat_headphones",
        name: "《赛博音浪堡》",
    },
];

pub const DAILY_MILESTONES: &[MilestoneDef] = &[
    MilestoneDef {
        taps: 3_000,
        coins: 25,
        stack_layers: 1,
        label: "双层肉饼",
    },
    MilestoneDef {
        taps: 8_000,
        coins: 40,
        stack_layers: 2,
        label: "流心煎蛋",
    },
    MilestoneDef {
        taps: 18_000,
        coins: 60,
        stack_layers: 3,
        label: "脆培根",
    },
    MilestoneDef {
        taps: 35_000,
        coins: 80,
        stack_layers: 4,
        label: "黄金洋葱圈",
    },
    MilestoneDef {
        taps: 60_000,
        coins: 100,
        stack_layers: 5,
        label: "宇宙巨无霸顶盖",
    },
];

pub fn chest_threshold(lifetime_chests_earned: u64) -> u64 {
    if lifetime_chests_earned == 0 {
        300
    } else {
        1_500
    }
}

pub fn exp_to_next(level: u32) -> u64 {
    (150.0 * (level.max(1) as f64).powf(1.6)).round() as u64
}

pub fn find_palette(id: &str) -> Option<&'static PaletteDef> {
    PALETTES.iter().find(|p| p.id == id)
}

pub fn find_hat(id: &str) -> Option<&'static HatDef> {
    HATS.iter().find(|h| h.id == id)
}

pub fn match_recipe(palette: &str, hat: &str) -> Option<&'static RecipeDef> {
    RECIPES
        .iter()
        .find(|r| r.palette == palette && r.hat == hat)
}
