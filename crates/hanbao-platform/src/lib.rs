pub mod global_hotkey;
pub mod island_window;
pub mod pet_window;
pub mod taskbar_window;

pub use global_hotkey::{
    install_toggle_island_hotkey, shell_open_path, shell_reveal_path, GlobalHotkeyHandle,
};
pub use island_window::{
    configure_island_window, get_foreground_window_info, install_foreground_hook,
    is_browser_process, list_running_window_apps, process_name_from_pid, rects_overlap,
    set_island_input_focus, show_island_window_noactivate, uninstall_foreground_hook,
    ForegroundHookHandle, ForegroundWindowInfo,
};
pub use pet_window::{
    clear_pet_region, compute_capsule_in_open_offset, compute_capsule_in_open_offset_with_capsule,
    compute_docked_island_physical_rect, compute_docked_island_physical_rect_with_capsule,
    compute_docked_island_rect, configure_pet_window, cursor_screen_physical,
    evaluate_capsule_drag_point, evaluate_edge_snap_zone, evaluate_edge_snap_zone_physical,
    get_monitor_work_area, get_monitor_work_area_at_point, get_monitor_work_area_at_window_center,
    get_window_physical_rect, hide_window_raw, is_primary_mouse_down, move_pet_window_noactivate,
    move_pet_window_physical_noactivate, set_pet_logical_size_noactivate, set_pet_topmost_noactivate,
    set_window_exclude_from_capture, set_window_logical_bounds_noactivate,
    set_window_physical_bounds_noactivate, show_pet_window_noactivate, show_window_noactivate,
    window_dpi, MonitorWorkArea, CAPSULE_HORIZ_H, CAPSULE_HORIZ_VIS_H, CAPSULE_HORIZ_VIS_W,
    CAPSULE_HORIZ_W, CAPSULE_PAD_ALONG, CAPSULE_VERT_H, CAPSULE_VERT_VIS_H, CAPSULE_VERT_VIS_W,
    CAPSULE_VERT_W, ISLAND_OPEN_H, ISLAND_OPEN_W, ISLAND_PANEL_H, ISLAND_PANEL_W,
};
pub use taskbar_window::{
    configure_taskbar_widget_window, is_taskbar_light_theme,
    position_taskbar_widget_left_of_chevron, query_taskbar_tray_anchor, TaskbarAnchor,
};
