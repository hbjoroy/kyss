use chrono_tz::{
    Europe::{London, Oslo},
    Tz,
};
use kyss_shared::{Stop, london};
use leptos::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Norway,
    London,
}

#[derive(Clone, Copy)]
pub struct HeaderArea(pub RwSignal<Area>);

fn device_zone() -> String {
    let options = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &js_sys::Object::new())
        .resolved_options();
    js_sys::Reflect::get(&options, &"timeZone".into())
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}
impl Area {
    pub fn start(id: &str, query: Option<&str>) -> Self {
        if !id.is_empty() {
            return Self::of(id);
        }
        let zone = device_zone();
        let saved = window()
            .local_storage()
            .ok()
            .flatten()
            .and_then(|s| s.get_item(&format!("kyss.area.{zone}")).ok().flatten());
        match query.or(saved.as_deref()) {
            Some("london") => Self::London,
            Some("no") => Self::Norway,
            _ if zone == "Europe/London" => Self::London,
            _ => Self::Norway,
        }
    }
    pub fn of(id: &str) -> Self {
        if london::endpoint(id) {
            Self::London
        } else {
            Self::Norway
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::London => "london",
            Self::Norway => "no",
        }
    }
    pub fn zone(self) -> Tz {
        match self {
            Self::London => London,
            Self::Norway => Oslo,
        }
    }
}

#[component]
pub fn AreaPicker(
    area: RwSignal<Area>,
    from: RwSignal<Option<Stop>>,
    to: RwSignal<Option<Stop>>,
    origin: RwSignal<String>,
    destination: RwSignal<String>,
    #[prop(optional)] time: Option<RwSignal<Option<String>>>,
) -> impl IntoView {
    let header = expect_context::<HeaderArea>().0;
    Effect::new(move |_| header.set(area.get()));
    let change = move |next: Area| {
        if next != area.get_untracked() {
            from.set(None);
            to.set(None);
            origin.set(String::new());
            destination.set(String::new());
            if let Some(time) = time {
                time.set(None)
            }
            area.set(next);
        }
        if let Ok(Some(storage)) = window().local_storage() {
            let _ = storage.set_item(&format!("kyss.area.{}", device_zone()), next.key());
        }
    };
    view! {
        <div class="area-picker" role="group" aria-label="Reiseområde">
            <button type="button" aria-pressed=move ||(area.get()==Area::Norway).to_string() on:click=move |_|change(Area::Norway)>"Noreg"</button>
            <button type="button" aria-pressed=move ||(area.get()==Area::London).to_string() on:click=move |_|change(Area::London)>"London"</button>
        </div>
    }
}

#[component]
pub fn BusChoice(area: RwSignal<Area>, bus_only: RwSignal<bool>) -> impl IntoView {
    view! {
        <Show when=move ||area.get()==Area::London>
            <label class="bus-choice">
                <input type="checkbox" bind:checked=bus_only />
                "Berre buss"
            </label>
        </Show>
    }
}

#[component]
pub fn Attribution() -> impl IntoView {
    view! {
        <details class="london-credit">
            <summary>"Powered by TfL Open Data"</summary>
            <p>"Contains OS data © Crown copyright and database rights 2016. Geomni UK Map data © and database rights [2019]."</p>
            <a href="https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service" target="_blank" rel="noreferrer">"Vilkår for TfL-data"</a>
        </details>
    }
}
