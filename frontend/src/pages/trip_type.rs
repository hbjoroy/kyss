use crate::components::area::{
    Area, AreaAccess, AreaPicker, AthensCredit, AthensGate, Attribution, BusChoice,
    FavouritePositionNote,
};
use crate::components::icon::IconPicker;
use crate::i18n as msg;
use kyss_shared::{FavouriteOrigin, Stop};
use leptos::prelude::*;
use leptos_router::hooks::use_navigate;
use wasm_bindgen::JsCast;

use crate::components::stop_search::StopSearch;
use crate::storage::AppDataSignal;

#[component]
pub fn TripTypeNewPage() -> impl IntoView {
    let app_data = expect_context::<AppDataSignal>();
    let area = RwSignal::new(Area::start("", None));
    let access = AreaAccess::new(area);
    let bus_only = RwSignal::new(false);
    let here = RwSignal::new(false);
    let navigate = use_navigate();

    let name = RwSignal::new(String::new());
    let icon = RwSignal::new("🚌".to_string());
    let from_stop = RwSignal::new(Option::<Stop>::None);
    let to_stop = RwSignal::new(Option::<Stop>::None);

    let save = move |_| {
        let n = name.get().trim().to_owned();
        let from = FavouriteOrigin::selected(here.get_untracked(), from_stop.get_untracked());
        let to = to_stop.get();
        if let (Some(from), Some(to)) = (from, to)
            && !n.is_empty()
        {
            let tt = kyss_shared::TripType {
                id: format!("tt-{}", js_sys::Date::now() as u64),
                name: n,
                icon: icon.get(),
                from_stop: from,
                to_stop: to,
                line_preferences: vec![],
                bus_only: area.get() != Area::Norway && bus_only.get(),
            };
            app_data.data.update(|d| {
                d.trip_types.push(tt);
            });
            area.get_untracked().remember();
            navigate("/", Default::default());
        }
    };

    let from_display = RwSignal::new(String::new());
    let to_display = RwSignal::new(String::new());

    let invalid = move || {
        name.get().trim().is_empty()
            || (!here.get() && from_stop.with(Option::is_none))
            || to_stop.with(Option::is_none)
    };

    view! {
        <div class="trip-type-page">
            <h2>{msg::new_favourite()}</h2>
            <div class="form-group">
                <label for="name">{msg::name()}</label>
                <input
                    id="name" type="text"
                    placeholder=msg::work_example()
                    prop:value=name
                    on:input=move |ev| {
                        let target = ev.target().unwrap();
                        let input: web_sys::HtmlInputElement = target.dyn_into().unwrap();
                        name.set(input.value());
                    }
                />
            </div>
            <div class="form-group">
                <label>{msg::icon()}</label>
                <IconPicker icon=icon />
            </div>
            <AreaPicker area=area here=here from=from_stop to=to_stop origin=from_display destination=to_display />
            <AthensGate access=access/>
            <div hidden=move ||!access.allowed()>
            <StopSearch area=area bus_only=bus_only here=here opposite_stop=to_stop label=msg::from() selection=from_stop display_value=from_display />
            <StopSearch area=area bus_only=bus_only opposite_stop=from_stop label=msg::to() selection=to_stop display_value=to_display />
            <Show when=move ||here.get()><FavouritePositionNote area=area.get() /></Show>
            <BusChoice area=area bus_only=bus_only />
            <Show when=move ||area.get()==Area::London><Attribution/></Show>
            <Show when=move ||area.get()==Area::Athens><AthensCredit/></Show>
            <div class="form-actions">
                <button class="btn btn-primary" disabled=invalid on:click=save>{msg::save()}</button>
                <a href="/" class="btn btn-secondary">{msg::cancel()}</a>
            </div>
            </div>
        </div>
    }
}

#[component]
pub fn TripTypeEditPage() -> impl IntoView {
    view! {
        <div class="trip-type-page">
            <h2>{msg::edit_favourite()}</h2>
            <p>{msg::coming_soon()}</p>
            <a href="/" class="btn btn-secondary">{msg::back()}</a>
        </div>
    }
}
