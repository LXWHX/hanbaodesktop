use crate::catalog::{find_hat, find_palette};
use crate::schema::{PetSaveState, PET_SAVE_SCHEMA_VERSION};
use std::fs;
use std::io::Write;
use std::path::Path;
use tracing::warn;

fn normalize_loaded_state(mut state: PetSaveState) -> PetSaveState {
    let prev_version = state.schema_version;
    state.schema_version = PET_SAVE_SCHEMA_VERSION;
    if state.level == 0 {
        state.level = 1;
    }
    if state.pet_id.trim().is_empty() {
        state.pet_id = PetSaveState::default().pet_id;
    }
    if state.nickname.trim().is_empty() {
        state.nickname = "小汉堡".to_string();
    }
    state
        .unlocked_palettes
        .retain(|p| find_palette(p).is_some());
    state.unlocked_hats.retain(|h| find_hat(h).is_some());
    if !state.unlocked_palettes.iter().any(|p| p == "none") {
        state.unlocked_palettes.insert(0, "none".to_string());
    }
    if !state.unlocked_hats.iter().any(|h| h == "hat_none") {
        state.unlocked_hats.insert(0, "hat_none".to_string());
    }
    if !state
        .unlocked_palettes
        .iter()
        .any(|p| p == &state.equipped.palette)
    {
        state.equipped.palette = "none".to_string();
    }
    if !state.unlocked_hats.iter().any(|h| h == &state.equipped.hat) {
        state.equipped.hat = "hat_none".to_string();
    }

    if prev_version < PET_SAVE_SCHEMA_VERSION {
        let has_extra_cosmetic = state.unlocked_palettes.iter().any(|p| p != "none")
            || state.unlocked_hats.iter().any(|h| h != "hat_none");
        if state.input_stats.lifetime_chests_earned == 0
            && (state.input_stats.today_chests_earned > 0 || has_extra_cosmetic)
        {
            state.input_stats.lifetime_chests_earned =
                (state.input_stats.today_chests_earned as u64).max(1);
        }
        state.input_stats.chest_ready_slots = state.input_stats.chest_ready_slots.clamp(1, 3);
        state.input_stats.next_chest_slot_at = 0;
    } else {
        state.input_stats.chest_ready_slots = state.input_stats.chest_ready_slots.min(3);
    }

    state
}

pub fn load_pet_state(path: &Path) -> PetSaveState {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return PetSaveState::default();
        }
        Err(err) => {
            warn!(?path, "failed to read pet_state.json: {err}; using default");
            return PetSaveState::default();
        }
    };

    match serde_json::from_str::<PetSaveState>(&raw) {
        Ok(parsed) => normalize_loaded_state(parsed),
        Err(err) => {
            let bak_path = path.with_extension("json.bak");
            if let Err(rename_err) = fs::rename(path, &bak_path) {
                warn!(?path, "failed to rename corrupt pet_state.json: {rename_err}");
                let _ = fs::copy(path, &bak_path);
            }
            warn!(?path, ?bak_path, "corrupt pet_state.json backed up ({err}); falling back to default");
            PetSaveState::default()
        }
    }
}

pub fn save_pet_state_atomic(path: &Path, state: &PetSaveState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(&json)?;
        file.sync_all()?;
    }
    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::AlreadyExists
                ) && attempt < 3 =>
            {
                last_err = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err.expect("retry loop only exits via return on success or final error"))
}
