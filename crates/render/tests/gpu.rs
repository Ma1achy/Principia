//! render's tests that open a GPU device, as one test binary: one module per file beside this one (see `cpu.rs`).

// Shared by several modules, so each is loaded once here: a file loaded as two modules is a lint error.
#[path = "support/decoder_cases.rs"]
#[allow(dead_code)]
mod decoder_cases;
#[path = "support/outcome_modes.rs"]
#[allow(dead_code)]
mod outcome_modes;
#[path = "support/palettes.rs"]
#[allow(dead_code)]
mod palettes;

mod assemble;
mod categorical_palette;
mod chart_position_gpu;
mod chart_position_slot_gpu;
mod chazy_energy;
mod chazy_stains;
mod chazy_time;
mod codegen;
mod colour_independence;
mod combiner;
mod compaction_ramps;
mod coords;
mod cross_checks;
mod cvd;
mod debug_view_styles;
mod debug_views;
mod decode_preset;
mod diffusion_sentinel;
mod drift_views;
mod export_png;
mod field_ramp;
mod field_ramp_node;
mod fragment_place_depth;
mod fragment_table_route;
mod graph_text;
mod lut_sphere_gpu;
mod map_modes;
mod not_yet_style;
mod numeric_views;
mod observation_taps;
mod oklab_transcription;
mod outcome_state;
mod outcome_view;
mod pipeline_runtime;
mod prelude;
mod presentation_no_hatch;
mod preset_twins;
mod resolve;
mod richer_params;
mod scalar_fields;
mod site_blend;
mod stain_graph;
mod stain_view;
mod structural;
mod synthetic;
mod uniform_echo;
mod uv_absolute_banding;
mod what_matters;
