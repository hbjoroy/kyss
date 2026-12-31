use kyss_shared::{AppData, Stop};
use leptos::prelude::*;
use web_sys::window;

const STORAGE_KEY: &str = "kyss.data";
const MAX_RECENT_STOPS: usize = 10;

#[derive(Clone, Copy)]
pub struct AppDataSignal {
    pub data: RwSignal<AppData>,
    // Only a tap on the home card starts a location search. A URL, reload
    // or history navigation may prefill the form but cannot grant that intent.
    opened_here: StoredValue<Option<String>>,
}

impl AppDataSignal {
    pub fn new() -> Self {
        let loaded = load_from_storage().unwrap_or_default();
        let data = RwSignal::new(loaded);

        // Auto-save whenever data changes
        Effect::new(move || {
            let current = data.get();
            save_to_storage(&current);
        });

        Self {
            data,
            opened_here: StoredValue::new(None),
        }
    }

    pub fn open_here(&self, id: String) {
        self.opened_here.set_value(Some(id));
    }

    pub fn take_here(&self, id: &str) -> bool {
        let opened = self.opened_here.get_value();
        self.opened_here.set_value(None);
        opened.as_deref() == Some(id)
    }

    /// Add a stop to the recent stops cache (move to top if already present, cap at 10).
    pub fn push_recent_stop(&self, stop: &Stop) {
        self.data.update(|d| {
            d.recent_stops.retain(|s| s.id != stop.id);
            d.recent_stops.insert(0, stop.clone());
            d.recent_stops.truncate(MAX_RECENT_STOPS);
        });
    }
}

fn load_from_storage() -> Option<AppData> {
    let storage = window()?.local_storage().ok()??;
    let json = storage.get_item(STORAGE_KEY).ok()??;

    match serde_json::from_str::<AppData>(&json) {
        Ok(data) => Some(data),
        Err(_) => {
            // Corrupted data — reset to default
            web_sys::console::warn_1(&"Kyss: corrupted localStorage, resetting".into());
            None
        }
    }
}

fn save_to_storage(data: &AppData) {
    let Some(window) = window() else { return };
    let Some(Ok(Some(storage))) = Some(window.local_storage()) else {
        return;
    };
    if let Ok(json) = serde_json::to_string(data) {
        let _ = storage.set_item(STORAGE_KEY, &json);
    }
}
