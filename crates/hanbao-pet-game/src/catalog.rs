#[derive(Debug, Clone, Copy)]
pub struct PaletteDef {
    pub id: &'static str,
    pub name: &'static str,
    pub price: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct HatDef {
    pub id: &'static str,
    pub name: &'static str,
    pub price: u64,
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
    },
    PaletteDef {
        id: "lava_truffle",
        name: "熔岩黑松露",
        price: 80,
    },
    PaletteDef {
        id: "matcha",
        name: "宇治抹茶",
        price: 80,
    },
    PaletteDef {
        id: "mango_sunset",
        name: "芒果夕阳",
        price: 80,
    },
    PaletteDef {
        id: "cyber",
        name: "赛博霓虹",
        price: 100,
    },
];

pub const HATS: &[HatDef] = &[
    HatDef {
        id: "hat_none",
        name: "无头饰",
        price: 0,
    },
    HatDef {
        id: "hat_chef",
        name: "厨师帽",
        price: 120,
    },
    HatDef {
        id: "hat_crown",
        name: "小皇冠",
        price: 120,
    },
    HatDef {
        id: "hat_headphones",
        name: "监听耳机",
        price: 120,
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
        taps: 1_000,
        coins: 15,
        stack_layers: 1,
        label: "双层肉饼",
    },
    MilestoneDef {
        taps: 3_000,
        coins: 25,
        stack_layers: 2,
        label: "流心煎蛋",
    },
    MilestoneDef {
        taps: 5_000,
        coins: 40,
        stack_layers: 3,
        label: "脆培根",
    },
    MilestoneDef {
        taps: 10_000,
        coins: 80,
        stack_layers: 4,
        label: "黄金洋葱圈",
    },
];

pub fn chest_threshold(today_chests_earned: u32) -> u64 {
    match today_chests_earned {
        0 => 100,
        1 => 300,
        2 => 600,
        _ => 1_000,
    }
}

pub fn exp_to_next(level: u32) -> u64 {
    100 * (level.max(1) as u64)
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
