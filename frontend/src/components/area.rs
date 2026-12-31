use chrono_tz::{
    Europe::{London, Oslo},
    Tz,
};
use kyss_shared::{Stop, TripType, london};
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
    const ALL: [Self; 2] = [Self::Norway, Self::London];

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
        Self::preferred(&zone, query.or(saved.as_deref()))
    }
    fn preferred(zone: &str, choice: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|a| Some(a.key()) == choice)
            .or_else(|| Self::ALL.into_iter().find(|a| a.zone().name() == zone))
            .unwrap_or(Self::Norway)
    }
    pub fn remember(self) {
        if let Ok(Some(storage)) = window().local_storage() {
            let _ = storage.set_item(&format!("kyss.area.{}", device_zone()), self.key());
        }
    }
    pub fn contains(self, trip: &TripType) -> bool {
        Self::of(&trip.to_stop.id) == self
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Norway => "Noreg",
            Self::London => "London",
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
pub fn AreaSwitch(area: RwSignal<Area>, on_change: Callback<Area>) -> impl IntoView {
    let header = expect_context::<HeaderArea>().0;
    Effect::new(move |_| header.set(area.get()));
    view! {
        <div class="area-picker" role="group" aria-label="Reiseområde">
            {Area::ALL.into_iter().map(move |next|view!{
                <button type="button" aria-pressed=move ||(area.get()==next).to_string()
                    on:click=move |_|{
                        next.remember();
                        if next != area.get_untracked() {
                            on_change.run(next);
                            area.set(next);
                        }
                    }>{next.label()}</button>
            }).collect_view()}
        </div>
    }
}

#[component]
pub fn AreaPicker(
    area: RwSignal<Area>,
    here: RwSignal<bool>,
    from: RwSignal<Option<Stop>>,
    to: RwSignal<Option<Stop>>,
    origin: RwSignal<String>,
    destination: RwSignal<String>,
    #[prop(optional)] time: Option<RwSignal<Option<String>>>,
) -> impl IntoView {
    let change = Callback::new(move |_: Area| {
        here.set(false);
        from.set(None);
        to.set(None);
        origin.set(String::new());
        destination.set(String::new());
        if let Some(time) = time {
            time.set(None)
        }
    });
    view! { <AreaSwitch area=area on_change=change /> }
}

#[component]
pub fn FavouritePositionNote(london: bool) -> impl IntoView {
    let provider = if london { "TfL" } else { "Entur" };
    view! {
        <p class="position-note">
            {format!("Når du opnar favoritten, deler Kyss posisjonen din med {provider} éin gong.")}
        </p>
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_follows_device_time_zone_until_overridden() {
        for area in Area::ALL {
            assert_eq!(Area::preferred(area.zone().name(), None), area);
            assert_eq!(Area::preferred("UTC", Some(area.key())), area);
        }
        assert_eq!(Area::preferred("Europe/London", Some("no")), Area::Norway);
        assert_eq!(
            Area::preferred("Europe/London", Some("unknown")),
            Area::London
        );
    }
}
