use super::{area::Area, icon::Icon};
use kyss_shared::{Stop, athens::Suggestion};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;

use crate::storage::AppDataSignal;

const API_BASE: &str = "/api";

#[component]
pub fn StopSearch(
    area: RwSignal<Area>,
    bus_only: RwSignal<bool>,
    #[prop(into)] label: String,
    selection: RwSignal<Option<Stop>>,
    display_value: RwSignal<String>,
    /// Only the origin can be set to the device position.
    #[prop(optional)]
    here: Option<RwSignal<bool>>,
    /// The stop currently selected in the opposite field (to filter recents)
    #[prop(optional)]
    opposite_stop: Option<RwSignal<Option<Stop>>>,
) -> impl IntoView {
    let input_value = display_value;
    let is_here = move || here.is_some_and(|value| value.get());
    let suggestions = RwSignal::new(Vec::<Suggestion>::new());
    let show_suggestions = RwSignal::new(false);
    let show_recents = RwSignal::new(false);
    let debounce_handle = RwSignal::new(Option::<i32>::None);

    let has_typed = RwSignal::new(false);
    let app_data = expect_context::<AppDataSignal>();

    let error = RwSignal::new(false);
    Effect::new(move |_| {
        area.track();
        suggestions.set(vec![]);
        show_recents.set(false);
        show_suggestions.set(false);
        has_typed.set(false);
        error.set(false);
    });
    let focused = RwSignal::new(false);
    let on_input = move |ev: web_sys::Event| {
        let target = ev.target().unwrap();
        let input: web_sys::HtmlInputElement = target.dyn_into().unwrap();
        let val = input.value();
        input_value.set(val.clone());
        selection.set(None);
        let current_area = area.get_untracked();
        show_suggestions.set(false);
        error.set(false);
        has_typed.set(true);
        show_recents.set(false);

        // Cancel previous debounce
        if let Some(handle) = debounce_handle.get_untracked() {
            web_sys::window().unwrap().clear_timeout_with_handle(handle);
        }

        if val.trim().chars().count() < 2 {
            suggestions.set(vec![]);
            show_suggestions.set(false);
            return;
        }

        // Debounce 300ms
        let handle = {
            let val = val.clone();
            let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
                spawn_local(async move {
                    if area.try_get_untracked() != Some(current_area)
                        || input_value.try_get_untracked().as_ref() != Some(&val)
                    {
                        return;
                    }
                    let response = fetch_stops(&val, current_area).await;
                    if area.try_get_untracked() != Some(current_area)
                        || selection.try_get_untracked().flatten().is_some()
                    {
                        return;
                    }
                    if input_value.try_get_untracked().as_ref() != Some(&val) {
                        return;
                    }
                    match response {
                        Ok(stops) => {
                            suggestions.set(stops);
                            show_suggestions.set(focused.get_untracked());
                        }
                        Err(_) => {
                            error.set(true);
                            show_suggestions.set(focused.get_untracked());
                            suggestions.set(vec![]);
                        }
                    }
                });
            });

            web_sys::window()
                .unwrap()
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    cb.as_ref().unchecked_ref(),
                    300,
                )
                .unwrap()
        };

        debounce_handle.set(Some(handle));
    };

    let on_focus = move |_| {
        focused.set(true);
        if selection.get_untracked().is_some() {
            return;
        }
        let current_val = input_value.get_untracked();
        if current_val.is_empty() || !has_typed.get_untracked() {
            // Show recents dropdown
            has_typed.set(false);
            show_recents.set(true);
            show_suggestions.set(false);
        } else if !suggestions.get_untracked().is_empty() {
            show_suggestions.set(true);
        }
    };

    let on_blur = move |_| {
        focused.set(false);
        // Small delay to allow mousedown on items to fire first
        let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
            show_recents.try_set(false);
            show_suggestions.try_set(false);
        });
        let _ = web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                cb.as_ref().unchecked_ref(),
                150,
            );
    };

    let select_stop = move |stop: Stop| {
        app_data.push_recent_stop(&stop);
        input_value.set(stop.name.clone());
        show_suggestions.set(false);
        show_recents.set(false);
        selection.set(Some(stop));
        has_typed.set(false);
    };

    // Filtered recents: exclude the stop selected in the opposite field
    let filtered_recents = move || {
        let recents = app_data.data.get().recent_stops;
        let exclude_id = opposite_stop.and_then(|sig| sig.get()).map(|s| s.id);
        recents
            .into_iter()
            .filter(|s| Area::of(&s.id) == area.get() && exclude_id.as_ref() != Some(&s.id))
            .collect::<Vec<_>>()
    };

    view! {
        <div class="stop-search">
            <label for=label.clone()>{label.clone()}</label>
            {here.map(|here| view!{
                <button class="here-choice" class:chosen=is_here type="button"
                    aria-pressed=move ||is_here().to_string()
                    on:click=move |_|{
                        let choose=!here.get_untracked();
                        selection.set(None);
                        input_value.set(String::new());
                        show_recents.set(false);
                        show_suggestions.set(false);
                        suggestions.set(vec![]);
                        has_typed.set(false);
                        here.set(choose);
                    }>
                    <Icon name="locate" />"Her eg er"
                    <span aria-hidden="true" hidden=move ||!is_here()>"×"</span>
                </button>
            })}
            <input
                type="text"
                id=label class="stop-input" hidden=is_here disabled=is_here
                prop:value=input_value
                on:input=on_input
                on:focus=on_focus
                on:blur=on_blur
                placeholder=move ||if area.get()==Area::London{"Stopp, adresse eller postnummer …"}else{"Søk etter stoppestad …"}
                autocomplete="off"
            />
            <Show when=move || show_recents.get() && !filtered_recents().is_empty()>
                <ul class="suggestions suggestions--recents">
                    {move || {
                        filtered_recents().into_iter().map(|stop| {
                            let name = stop.name.clone();
                            let stop_clone = stop.clone();
                            view! {
                                <li
                                    class="suggestion-item suggestion-item--recent"
                                    on:mousedown=move |_| {
                                        select_stop(stop_clone.clone());
                                    }
                                >
                                    <span class="recent-icon">"🕐"</span>
                                    <span class="stop-name">{name}</span>
                                </li>
                            }
                        }).collect_view()
                    }}
                </ul>
            </Show>
            <Show when=move || show_suggestions.get()>
                <ul class="suggestions">
                    <Show when=move ||suggestions.with(Vec::is_empty)>
                        <li class="suggestion-item" role="status">{move || if error.get(){"Klarte ikkje hente stopp. Prøv igjen."}else{"Ingen treff"}}</li>
                    </Show>
                    {move || {
                        let mut hits = suggestions.get();
                        if area.get()!=Area::Norway && bus_only.get() {
                            let query = input_value.get().trim().to_lowercase();
                            hits.sort_by_key(|s| {
                                let bus = matches!(s.stop.category.as_deref(), Some("bus"|"trolley"));
                                let name=s.stop.name.to_lowercase();
                                let exact=name.split(" · ").next()==Some(query.as_str());
                                match (bus,exact,name.starts_with(&query)) {
                                    (true,true,_)=>0,
                                    (true,_,true)=>1,
                                    _=>2,
                                }
                            });
                        }
                        hits.into_iter().map(|Suggestion{stop,lines}| {
                            let routes=if lines.len()>5 { format!("{} +{}", lines[..5].join(" · "), lines.len()-5) } else {lines.join(" · ")};
                            let name = stop.name.clone();
                            let category=if area.get()!=Area::Norway {
                                match stop.category.as_deref(){
                                    Some("metro")=>"Metro", Some("trolley")=>"Trolleybuss", Some("address")=>"Søk på adresse",Some("postcode")=>"Postnummer",Some("tube")=>"Tube",Some("bus")=>"Buss",Some("dlr")=>"DLR",Some("overground")=>"Overground",
                                    Some("national-rail")=>"Tog",Some("elizabeth-line")=>"Elizabeth",Some("tram")=>"Trikk",
                                    Some("river-bus")=>"Båt",_=>""
                                }
                            }else{""};
                            let stop_clone = stop.clone();
                            view! {
                                <li
                                    class="suggestion-item"
                                    on:mousedown=move |_| {
                                        select_stop(stop_clone.clone());
                                    }
                                >
                                    <span class="stop-name">{name}
                                        {(!routes.is_empty()).then(||view!{<small class="stop-lines">{routes}</small>})}
                                    </span>
                                    {(!category.is_empty()).then(||view!{<small class="stop-mode">{category}</small>})}
                                </li>
                            }
                        }).collect_view()
                    }}
                </ul>
            </Show>
        </div>
    }
}

async fn fetch_stops(query: &str, area: Area) -> Result<Vec<Suggestion>, String> {
    let url = format!(
        "{}/stops/search?q={}&area={}",
        if area == Area::Athens {
            "/api/athens"
        } else {
            API_BASE
        },
        urlencoding::encode(query),
        area.key()
    );

    let window = web_sys::window().unwrap();
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(&url))
        .await
        .map_err(|e| format!("{:?}", e))?;

    let resp: web_sys::Response = resp.dyn_into().map_err(|e| format!("{:?}", e))?;

    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }

    let json = wasm_bindgen_futures::JsFuture::from(resp.json().unwrap())
        .await
        .map_err(|e| format!("{:?}", e))?;

    if area == Area::Athens {
        return serde_wasm_bindgen::from_value(json).map_err(|e| format!("{e:?}"));
    }
    let stops: Vec<Stop> = serde_wasm_bindgen::from_value(json).map_err(|e| format!("{e:?}"))?;
    Ok(stops
        .into_iter()
        .map(|stop| Suggestion {
            stop,
            lines: vec![],
        })
        .collect())
}
