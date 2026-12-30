pub mod activity_classifier;
pub mod audio_activity;
pub mod autostart;
pub mod file_drag;
pub mod global_hotkey;
pub mod input_counter;
pub mod input_monitor;
pub mod island_window;
pub mod lyrics_window;
pub mod pet_window;
pub mod player_window;
pub mod single_instance;
pub mod taskbar_window;

pub use activity_classifier::sample_foreground_activity;
pub use audio_activity::AudioActivityHandle;
pub use file_drag::start_files_drag_copy;
pub use global_hotkey::{
    install_toggle_island_hotkey, shell_open_path, shell_reveal_path, GlobalHotkeyHandle,
};
pub use input_counter::InputCounterHandle;
pub use input_monitor::{
    install_input_monitor, is_caps_lock_on, read_lock_keys, InputMonitor, InputMonitorEvent,
    InputMonitorHandle, InputState, SwitchKeys,
};
pub use island_window::{
    configure_island_window, discover_running_cli_agents, find_cli_ancestor_pid,
    find_window_for_caller_pid, focus_agent_window, game_window_hint, get_foreground_window_info,
    install_foreground_hook, is_any_mouse_button_down, is_browser_process,
    is_point_in_minimal_island_bar, is_point_in_minimal_island_bar_ex, is_process_alive,
    is_vk_down, is_window_alive, list_running_window_apps, list_running_window_apps_with_pfn,
    monitor_rect_at_point, passthrough_key_vk, process_name_from_pid,
    query_process_package_family_name, rects_overlap, set_island_click_through, set_island_input_focus,
    show_island_window_noactivate, sync_island_webview_size, uninstall_foreground_hook,
    DiscoveredCliAgent, ForegroundHookHandle, ForegroundWindowInfo,
};
pub use lyrics_window::{
    compute_lyrics_overlay_physical_rect, configure_lyrics_window, set_lyrics_click_through,
    show_lyrics_window_noactivate, LYRICS_OVERLAY_DEFAULT_H, LYRICS_OVERLAY_DEFAULT_W,
    LYRICS_OVERLAY_MARGIN_DP,
};
pub use pet_window::{
    clear_pet_region, compute_capsule_in_open_offset, compute_capsule_in_open_offset_with_capsule,
    compute_capsule_in_open_offset_with_capsule_h,
    compute_docked_island_physical_rect, compute_docked_island_physical_rect_with_capsule,
    compute_docked_island_physical_rect_with_capsule_h, compute_docked_island_rect, configure_pet_window, cursor_screen_physical,
    enumerate_monitor_work_areas,
    evaluate_capsule_drag_point, evaluate_edge_snap_zone, evaluate_edge_snap_zone_physical,
    get_monitor_work_area, get_monitor_work_area_at_point, get_monitor_work_area_at_window_center,
    get_window_physical_rect, hide_window_raw, hit_test_orbit_point, is_primary_mouse_down,
    move_pet_window_noactivate, move_pet_window_physical_noactivate, set_pet_click_through,
    set_pet_logical_rect_noactivate, set_pet_logical_size_noactivate, set_pet_orbit_hit_test_config, set_pet_topmost_noactivate,
    set_pet_window_input_focus, set_window_exclude_from_capture, set_window_logical_bounds_noactivate,
    set_window_physical_bounds_noactivate, show_pet_window_noactivate, show_window_noactivate,
    update_pet_orbit_click_through, window_dpi, DisplayRefresh, MonitorWorkArea, OrbitHitTestConfig,
    CAPSULE_HORIZ_H, CAPSULE_HORIZ_MAX_H, CAPSULE_HORIZ_MAX_VIS_W, CAPSULE_HORIZ_VIS_H, CAPSULE_HORIZ_VIS_W,
    CAPSULE_HORIZ_W, CAPSULE_PAD_ALONG, CAPSULE_VERT_H, CAPSULE_VERT_MAX_VIS_H,
    CAPSULE_VERT_VIS_H, CAPSULE_VERT_VIS_W, CAPSULE_VERT_W, ISLAND_OPEN_H, ISLAND_OPEN_W,
    ISLAND_PANEL_H, ISLAND_PANEL_W,
};
pub use player_window::{activate_player_window, resolve_player_exe};
pub use taskbar_window::{
    configure_taskbar_widget_window, is_taskbar_light_theme,
    position_taskbar_widget_left_of_chevron, query_taskbar_tray_anchor, TaskbarAnchor,
};
pub use single_instance::{
    acquire_family_single_instance, acquire_named_single_instance, SingleInstanceGuard,
    FAMILY_SINGLE_INSTANCE_MUTEX,
};
