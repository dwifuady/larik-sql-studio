#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod command_palette;
mod completion;
mod connection_dialog;
mod grid_actions_ui;
mod grid_autoscroll;
mod history_page;
mod mcp_bridge;
mod mcp_page;
mod notes_ui;
mod popout_tab;
mod result_grid;
mod results_table;
mod schema_explorer;
mod settings_page;
mod snippets_page;
mod studio;
mod theme;
mod update_banner;

use std::sync::Arc;

use gpui_kit::AppContext as _;
use gpui_kit::assets::AllAssets;
use larik_core::session::SessionManager;
use larik_core::store::StudioStore;
use larik_data::ProviderCatalog;
use larik_provider_demo::DemoProvider;
use larik_provider_mongodb::MongoProvider;
use larik_provider_mssql::SqlServerProvider;
use larik_provider_postgres::PostgresProvider;
use studio_shell::window::mica_window_options;

use crate::studio::{StudioView, bind_studio_keys};

fn main() {
    let mut catalog = ProviderCatalog::new();
    catalog.register(Arc::new(DemoProvider));
    catalog.register(Arc::new(SqlServerProvider));
    catalog.register(Arc::new(PostgresProvider));
    catalog.register(Arc::new(MongoProvider));

    let store = StudioStore::open_default().expect("failed to initialize Larik SQL Studio store");
    let saved_placement = store.load_window_placement();
    let sessions =
        Arc::new(SessionManager::new(catalog.clone()).expect("failed to start Tokio runtime"));

    gpui_kit::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            bind_studio_keys(cx);

            let options = mica_window_options(saved_placement.as_ref(), cx);

            gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title("Larik SQL Studio");
                cx.new(|cx| StudioView::new(catalog.clone(), store, sessions.clone(), window, cx))
            })
            .expect("failed to open Larik SQL Studio window");

            cx.activate(true);
        });
}
