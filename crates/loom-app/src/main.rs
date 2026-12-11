mod app;
mod binder;
mod compiler_dialog;
mod corkboard;
mod editor;
mod frontmatter_bar;
mod i18n;
mod inspector_controls;
mod inspector_lists;
mod messages;
mod popovers;
mod quick_switcher;
mod scrivenings;
mod shortcuts;
mod state;
mod text_summary;

use std::path::PathBuf;

use relm4::RelmApp;
use tracing_subscriber::EnvFilter;

use crate::app::App;

const APP_ID: &str = "io.github.indrawan007.Loom";

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    // Allow passing an optional Vault folder path on the command line:
    // e.g. `cargo run -- examples/sample-vault`
    let initial_vault = std::env::args()
        .nth(1)
        .filter(|arg| !arg.starts_with('-'))
        .map(PathBuf::from);

    let app = RelmApp::new(APP_ID).with_args(Vec::new());
    app.run::<App>(initial_vault);
}
