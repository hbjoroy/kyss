//! The secondary lookup is mounted only after the user asks for it.
//! Disposing it also discards late results when the text or area changes.
use super::{area::Area, icon::Icon};
use kyss_shared::{Position, Stop, places::Nearby};
use leptos::{prelude::*, task::spawn_local};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

pub(super) async fn post<T: serde::de::DeserializeOwned>(
    path: &str,
    body: serde_json::Value,
) -> Result<T, ()> {
    let controller = web_sys::AbortController::new().map_err(|_| ())?;
    let opts = web_sys::RequestInit::new();
    opts.set_method("POST");
    opts.set_body(&JsValue::from_str(&body.to_string()));
    opts.set_signal(Some(&controller.signal()));
    let req = web_sys::Request::new_with_str_and_init(path, &opts).map_err(|_| ())?;
    req.headers()
        .set("Content-Type", "application/json")
        .map_err(|_| ())?;
    let _timeout = gloo_timers::callback::Timeout::new(9000, move || controller.abort());
    let res = JsFuture::from(window().fetch_with_request(&req))
        .await
        .map_err(|_| ())?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| ())?;
    if !res.ok() {
        return Err(());
    }
    let json = JsFuture::from(res.json().map_err(|_| ())?)
        .await
        .map_err(|_| ())?;
    serde_wasm_bindgen::from_value(json).map_err(|_| ())
}

#[derive(Clone)]
enum Results {
    Loading,
    Failed,
    Choices(Vec<Stop>),
}

#[component]
pub fn PlacePicker(
    area: Area,
    query: String,
    opposite: Option<Stop>,
    bus_only: RwSignal<bool>,
    open: RwSignal<bool>,
    choose: Callback<Stop>,
) -> impl IntoView {
    let results = RwSignal::new(Results::Loading);
    let active = RwSignal::new(None::<Stop>);
    let nearby = RwSignal::new(None::<Result<Vec<Nearby>, ()>>);
    let local = RwSignal::new(false);
    let note = RwSignal::new(None::<&'static str>);
    let query = StoredValue::new(query);
    let hint = opposite
        .map(|s| Position {
            latitude: s.lat,
            longitude: s.lon,
        })
        .filter(|p| p.in_area(area == Area::London));
    let inspect = Callback::new(move |place: Stop| {
        let id = place.id.clone();
        nearby.set(None);
        active.set(Some(place));
        spawn_local(async move {
            let r = post("/api/places/nearby", serde_json::json!({"id":id})).await;
            if active.try_with_untracked(|s| s.as_ref().is_some_and(|p| p.id == id)) == Some(true) {
                nearby.try_set(Some(r));
            }
        });
    });
    let search = Callback::new(move |ask: bool| {
        results.set(Results::Loading);
        active.set(None);
        note.set(None);
        spawn_local(async move {
            let position = crate::journey::search_focus(area, ask).await;
            let Some(text) = query.try_get_value() else {
                return;
            };
            if !local.is_disposed() {
                local.set(position.is_some());
                if ask && position.is_none() {
                    note.set(Some(
                        "Fann ikkje posisjonen i dette området. Prøv med stadnamn.",
                    ))
                }
            } else {
                return;
            }
            let focus = position.or(hint).map(|p| Position {
                latitude: (p.latitude * 20.).round() / 20.,
                longitude: (p.longitude * 20.).round() / 20.,
            });
            let body = serde_json::json!({"query":text,"area":area.key(),"focus":focus});
            let found = post::<Vec<Stop>>("/api/places", body).await;
            if results.is_disposed() {
                return;
            }
            match found {
                Err(()) => results.set(Results::Failed),
                Ok(places) => {
                    if places.len() == 1 {
                        inspect.run(places[0].clone())
                    }
                    results.set(Results::Choices(places));
                }
            }
        });
    });
    search.run(false);
    let multiple = move || results.with(|v| matches!(v,Results::Choices(p) if p.len()>1));
    view! {
        <section class="place-picker" aria-label="Adresser og stader">
            <div class="place-tools">
                <Show when=move||multiple() && active.with(Option::is_some)
                    fallback=move||view!{<span>{move||if local.get() && active.with(Option::is_none) {"Prioriterer nærområdet"}else{area.label()}}</span>}>
                    <button type="button" on:click=move |_|active.set(None)><Icon name="back"/>"Andre treff"</button>
                </Show>
                <Show when=move|| !local.get() && active.with(Option::is_none) && !results.with(|r|matches!(r,Results::Loading))>
                    <button type="button" on:click=move |_|search.run(true)><Icon name="locate"/>"Nær meg"</button>
                </Show>
                <button type="button" aria-label="Lukk adressesøk" on:click=move |_|open.set(false)>"×"</button>
            </div>
            <Show when=move ||note.with(Option::is_some)><p role="status">{move||note.get()}</p></Show>
            {move ||if let Some(place)=active.get(){
                let name=place.name.clone();
                view!{
                    <button type="button" class="place-use" on:click=move |_|choose.run(place.clone())>
                        <Icon name="pin"/><span><strong>{name}</strong><small>"Bruk staden og finn beste stopp for reisa"</small></span><span aria-hidden="true">"›"</span>
                    </button>
                    {move || match nearby.get(){
                        None=>view!{<p role="status">"Finn stopp i nærleiken …"</p>}.into_any(),
                        Some(Err(()))=>view!{<p role="status">"Klarte ikkje hente stopp. Du kan framleis bruke staden."</p>}.into_any(),
                        Some(Ok(mut stops))=>{
                            if bus_only.get() && area==Area::London {
                                stops.retain(|v|v.stop.category.as_deref()==Some("bus"));
                            }
                            if stops.is_empty(){
                                return view!{<p role="status">"Ingen stopp like ved. Vel staden for å søkje vidare."</p>}.into_any()
                            }
                            view!{
                                <p>"Eller vel eit stopp · luftlinje"</p>
                                <div class="place-list">
                                    {stops.into_iter().map(|s|{
                                        let label=s.stop.name.clone();
                                        let lines=s.lines.into_iter().take(5).collect::<Vec<_>>().join(" · ");
                                        view!{
                                            <button type="button" on:click=move |_|choose.run(s.stop.clone())>
                                                <span>{label}{(!lines.is_empty()).then(||view!{<small>{lines}</small>})}</span>
                                                <strong>{format!("{} m",s.metres)}</strong>
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                            }.into_any()
                        }
                    }}
                }.into_any()
            }else{
                match results.get(){
                    Results::Loading=>view!{<p role="status">"Leitar etter adresser og stader …"</p>}.into_any(),
                    Results::Failed=>view!{<button type="button" class="place-retry" on:click=move |_|search.run(false)>"Fekk ikkje svar. Prøv igjen"</button>}.into_any(),
                    Results::Choices(v) if v.is_empty()=>view!{<p role="status">"Ingen treff. Prøv fullt gatenamn, postnummer eller stadnamn."</p>}.into_any(),
                    Results::Choices(v)=>view!{
                        <div class="place-list">
                            {v.into_iter().map(|s|{
                                let label=s.name.clone();
                                view!{<button type="button" on:click=move |_|inspect.run(s.clone())>
                                    <Icon name="pin"/><span>{label}</span><span aria-hidden="true">"›"</span>
                                </button>}
                            }).collect_view()}
                        </div>
                    }.into_any()
                }
            }}
        </section>
    }
}
