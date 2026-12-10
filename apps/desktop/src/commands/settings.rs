use serde_json::Value;
use tauri::State;

use super::CmdResult;
use crate::dto::preferences_from_settings;
use crate::state::AppState;

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> CmdResult<Value> {
    state.svc().await?.get_settings().await
}

/// Whether the guide has any programme categories (for the guide settings hint).
#[tauri::command]
pub async fn guide_has_categories(state: State<'_, AppState>) -> CmdResult<bool> {
    state.svc().await?.guide_has_categories().await
}

/// Persist the patch, then apply it: player preferences and the log level.
#[tauri::command]
pub async fn set_settings(state: State<'_, AppState>, patch: Value) -> CmdResult<Value> {
    let v = state.svc().await?.set_settings(patch).await?;
    apply(&state, &v).await;
    Ok(v)
}

pub async fn apply(state: &AppState, settings: &Value) {
    if let Some(p) = state.player().await {
        p.set_preferences(preferences_from_settings(settings));
    }
    state
        .presence
        .configure(crate::discord::Prefs::from_settings(settings));
    state.log().await.set_debug(
        settings
            .get("debugLogging")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    );
}
