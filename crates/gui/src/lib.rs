//! The dev GUI: depends on the engine's typed surface only; nothing depends on it (systems_architecture §7.1;
//! gui_state_contract §1). The app shell, on an engine side the app is generic over: the mock engine (R-390), always compiled,
//! or the real engine's data contract. The `mock` feature only chooses the engine the binary runs (RQ-252).

pub mod about;
pub mod app;
#[cfg(not(target_arch = "wasm32"))]
pub mod bench;
#[cfg(not(target_arch = "wasm32"))]
pub mod capture;
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
pub mod clock;
pub mod defaults;
pub mod device;
pub mod dimension;
pub mod dispatch;
pub mod explore;
#[cfg(not(target_arch = "wasm32"))]
pub mod headless;
pub mod keyboard;
pub mod layout;
pub mod listen;
pub mod loading;
pub mod measure;
pub mod pace;
pub mod real;
pub mod settings;
pub mod shaders;
pub mod share;
pub mod side;
pub mod stain;
pub mod theme;
pub mod widgets;
pub mod windows;

pub mod mock;

/// The wasm entry of the v1 web skeleton (TASK-M8-86, R-627).
#[cfg(all(feature = "web", target_arch = "wasm32"))]
#[cfg_attr(test, mutants::skip)]
pub mod web;

#[cfg(test)]
mod tests {
    /// The tests' one scratch-path chooser, shared with `validation` (the GUI can't depend on it).
    #[path = "../../../validation/src/scratch_path.rs"]
    mod scratch_path;

    mod about;
    mod adaptive_wiring;
    mod builtins_as_yours;
    mod canvas_gestures_mock;
    mod chart_axis_names;
    mod chart_builder_one_d;
    mod cli;
    mod code_views;
    mod compass_cross_section;
    mod compass_latent_jacobian;
    mod compass_physical_views;
    mod compass_plucker;
    mod compass_position_gauge;
    mod compass_support;
    mod conformance;
    mod console_open_close;
    mod constructor_sphere;
    mod control_standing;
    mod create_locate_actions;
    mod degenerate_tilt_guards;
    mod display_real;
    mod explore_shell;
    mod export_share_real;
    mod extension_outline;
    mod f3_fallback_mock;
    mod f3_fill_modes;
    mod f3_fills_window_mock;
    mod f3_toggle_mock;
    mod field_source_window;
    mod frame_window_stats;
    mod ic_copy_save_open;
    mod ic_reopen_twin;
    mod inspector_entry_points;
    mod labels_and_values;
    mod latent_unbounded_navigation;
    mod layout_least_window;
    mod listen;
    mod listen_demo;
    mod listen_voices;
    mod load_keeps_the_log;
    mod loading_indicator;
    mod lock_moves_no_view;
    mod low_addons;
    mod manifold_panel;
    mod manifold_view_basis;
    mod mark_clamped_saturated;
    mod measure_display;
    mod measure_panel;
    mod mock_axis_labels;
    mod mock_compass;
    mod mock_compass_cube;
    mod mock_compass_slice_follows_pointer;
    mod mock_compass_steer_cut;
    mod mock_compass_steer_latent;
    mod mock_compass_steer_physical;
    mod mock_compass_view_keys;
    mod mock_compass_views;
    mod mock_console_height;
    mod mock_console_keys;
    mod mock_content;
    mod mock_cube_axis_buttons;
    mod mock_cube_third_axis;
    mod mock_debug_view;
    mod mock_decoder;
    mod mock_drawn;
    mod mock_engine;
    mod mock_figure_navigation;
    mod mock_geometry;
    mod mock_home;
    mod mock_hover;
    mod mock_invalid_hook;
    mod mock_keyboard;
    mod mock_keyboard_modes;
    mod mock_keyboard_nav_state;
    mod mock_keyboard_stain;
    mod mock_keyboard_windows;
    mod mock_lattice;
    mod mock_layout_reframe;
    mod mock_layout_remembered;
    mod mock_layout_splitters;
    mod mock_legend_keys;
    mod mock_live_drag;
    mod mock_lock_badge;
    mod mock_manifold_resets;
    mod mock_manifold_sections;
    mod mock_manifold_view;
    mod mock_quad_lines;
    mod mock_reachability;
    mod mock_saved_chart;
    mod mock_stain_drawn;
    mod mock_stain_preview;
    mod mock_status_line;
    mod mock_tag;
    mod mock_text_click;
    mod mock_time;
    mod mock_trajectory_pin;
    mod mock_trajectory_views;
    mod mock_windows_drawn;
    mod mock_windows_move_resize;
    mod mock_windows_open;
    mod mock_windows_remembered;
    mod node_editor;
    mod node_needs_window;
    mod pace;
    mod present_fills_window_mock;
    mod preset_window;
    mod preview_aspect;
    mod quad_grain_agree;
    mod reachability;
    mod real_copies;
    mod real_curved;
    mod real_device_key;
    mod real_field;
    mod real_gpu_switch;
    mod real_inspector_shots;
    mod real_keyboard;
    mod real_legend;
    mod real_lock_compass_time;
    mod real_navigation;
    mod real_planner;
    mod real_play;
    mod real_recompute;
    mod real_scrub;
    mod real_stain;
    mod real_stain_drawn;
    mod real_stepped;
    mod real_transport;
    mod real_without_mock;
    mod run_fields;
    mod save_view_as_chart;
    mod saved_latent_chart;
    mod saved_tilted_chart_tilt;
    mod scope_tab_order_mock;
    mod stain_key;
    mod stain_off_thread;
    mod stain_preview_field;
    mod stain_status;
    mod state_map_legend;
    mod state_map_never_a_gap;
    pub(crate) mod support;
    mod symmetry_filter_toggle;
    mod theme;
    mod tilt_targets;
    mod time_mode;
    mod two_tilt_maps;
    mod unresolved_overlay;
    mod web_real_field;
    mod your_shaders;
    mod your_stains;
}
