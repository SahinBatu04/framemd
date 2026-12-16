pub mod dialogs;
pub mod discovery;
pub mod icons;
pub mod validation;

pub use dialogs::{pick_exe_dialog, pick_folder_dialog};
pub use discovery::{
    discover_installed_games, list_running_app_candidates, scan_custom_game_folder,
};
pub use icons::extract_exe_icon_data_url;
pub use validation::{
    build_tracked_game, is_tracked_game_valid, is_valid_installed_game_exe, pick_main_exe_in_dir,
    prettify_game_name,
};
