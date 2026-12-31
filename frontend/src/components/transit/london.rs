use super::{Navigation, Page, fetch, line::stops, load, waiting};
use crate::{
    components::{
        area::{AthensCredit, Attribution},
        icon::Icon,
    },
    journey::{format_time, timestamp},
};
use kyss_shared::london::{Arrival, Board, LondonLine, Route};
use leptos::{prelude::*, task::spawn_local_scoped_with_cancellation};
use urlencoding::encode;

fn short(s: &str) -> &str {
    [" Underground Station", " DLR Station", " Rail Station"]
        .into_iter()
        .find_map(|suffix| s.strip_suffix(suffix))
        .unwrap_or(s)
}

fn visit(r: &Arrival, vehicle: bool) -> impl IntoView + use<> {
    let nav = expect_context::<Navigation>();
    let line = Page::CityLine {
        id: r.line.clone(),
        from: r.stop.clone(),
        to: String::new(),
    };
    let page = if vehicle {
        Page::Stop(r.stop.clone())
    } else {
        r.vehicle.clone().map(Page::CityVehicle).unwrap_or(line)
    };
    let title = if vehicle {
        short(&r.name)
    } else {
        short(&r.towards)
    };
    let platform = match r.platform.as_str() {
        "" => String::new(),
        s if s.len() <= 3 => format!("Stopp {s}"),
        s => s.to_string(),
    };
    let meta = [
        platform.as_str(),
        if vehicle && !r.stop.starts_with(kyss_shared::athens::STOP) {
            ""
        } else {
            &r.location
        },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    view! {
        <button class="visit tfl-visit" on:click=move |_|nav.open(page.clone())>
            <strong class="visit-time">{format_time(&r.expected)}</strong>
            <span class="visit-label">
                {(!vehicle).then(||view!{<span class="line-chip">{r.code.clone()}</span>})}
                <strong>{title.to_owned()}</strong>
                {(!meta.is_empty()).then(||view!{<small>{meta}</small>})}
            </span>
            <Icon name="chevron"/>
        </button>
    }
}

#[component]
pub(super) fn ArrivalView(id: String, vehicle: bool) -> impl IntoView {
    let nav = expect_context::<Navigation>();
    let endpoint = if vehicle { "vehicle" } else { "stop" };
    let athens = id.starts_with("ATH:");
    let city = if athens { "athens" } else { "london" };
    let url = format!("/api/{city}/{endpoint}?id={}", encode(&id));
    let clock = expect_context::<crate::app::Clock>().0;
    let (data, set) = signal(None::<Option<Board>>);
    let (stale, mark) = signal(false);
    spawn_local_scoped_with_cancellation(async move {
        loop {
            if !document().hidden() {
                let board = if vehicle && crate::components::route_map::map_available() {
                    fetch::<Board>(&format!("{url}&map=true")).await
                } else {
                    fetch::<Board>(&url).await
                };
                let has_previous = data.with_untracked(|d| matches!(d, Some(Some(_))));
                mark.set(board.is_none() && has_previous);
                if board.is_some() || !has_previous {
                    set.set(Some(board))
                }
                gloo_timers::future::TimeoutFuture::new(20000).await;
            } else {
                gloo_timers::future::TimeoutFuture::new(2000).await
            }
        }
    });
    let estimate = Memo::new(move |_| {
        data.with(|v| {
            let board = v.as_ref()?.as_ref()?;
            let forecast = board.estimate.as_ref()?;
            (forecast.expires_ms > clock.get()).then(|| forecast.clone())
        })
    });
    view! {
        <Show when=move ||stale.get()><p class="bulletin">"Oppdatering forseinka. Viser siste melding."</p></Show>
        {move ||data.with(|v|{
            let Some(Some(b))=v else{return waiting(v.is_some())};
            let inconsistent = !athens && vehicle && b.arrivals.windows(2).any(|w|
                timestamp(&w[0].expected).zip(timestamp(&w[1].expected)).is_some_and(|(a,b)|a>b));
            let heading=if vehicle{short(&b.name)}else{&b.name};
            let first=b.arrivals.first();
            let chip=first.filter(|_|vehicle).map(|r|{
                let to=b.arrivals.last().map(|s|s.stop.clone()).unwrap_or_default();
                let line=Page::CityLine{id:r.line.clone(),from:r.stop.clone(),to};
                let label=format!("Vis linje {}",r.code);
                view!{<button class="line-chip" aria-label=label on:click=move |_|nav.open(line.clone())>{r.code.clone()}</button>}
            });
            let location=first.filter(|_|vehicle && !athens).map(|r|r.location.clone()).filter(|s|!s.is_empty());
            view!{
                <h1 class="bus-heading">{chip}{heading.to_owned()}</h1>
                <p class="station-update">{if athens{if vehicle{"Stopp på turen · Aten-tid"}else{"Neste passeringar · Aten-tid"}}else if vehicle{"Neste melde stopp · London-tid"}else{"Venta framkomst · Neste 15 minutt · London-tid"}}</p>
                {inconsistent.then(||view!{<p class="station-update">"Tidene frå TfL sprikjer. Stoppa er viste i linjerekkjefølgje."</p>})}
                {location.map(|s|view!{<p class="live-location">{s}</p>})}
                {b.partial.then(||view!{<p class="station-update">"Viser eit utval av plattformene på denne stasjonen."</p>})}
            }.into_any()
        })}
        <Show when=move ||estimate.with(Option::is_some)>
            <div class="forecast-map">
                <kyss-route-map role="region" aria-label="Omtrentleg bussposisjon"
                    data-estimate=move || estimate.with(|e|serde_json::to_string(e).unwrap_or_default())
                    data-code=move || data.with(|v|v.as_ref().and_then(|v|v.as_ref()).and_then(|b|b.arrivals.first()).map(|a|a.code.clone()).unwrap_or_default())
                    data-route="[]" data-services="[]" />
                <div class="forecast-caption">
                    <strong>"Omtrentleg posisjon frå TfL-prognosar · utan GPS"</strong>
                    {move ||estimate.with(|e|e.as_ref().map(|e|format!("{} → {}",e.previous,e.next)))}
                </div>
            </div>
        </Show>
        {move ||data.with(|v|{
            let b=v.as_ref()?.as_ref()?;
            Some(view!{
                <div class="visit-list">
                    {b.arrivals.is_empty().then(||view!{<p class="no-results">{if athens{"Ingen avgangar her no."}else{"TfL har ingen komande sanntidsmeldingar her no."}}</p>})}
                    {b.arrivals.iter().map(|r|visit(r,vehicle)).collect_view()}
                </div>
            })
        })}
        {if athens{view!{<AthensCredit/>}.into_any()}else{view!{<Attribution/>}.into_any()}}
    }
}

fn branch(routes: &[Route], from: &str, to: &str) -> usize {
    let includes = |r: &Route| r.stops.iter().position(|s| s.id == from);
    routes
        .iter()
        .position(|r| includes(r).is_some_and(|i| r.stops[i + 1..].iter().any(|s| s.id == to)))
        .or_else(|| routes.iter().position(|r| includes(r).is_some()))
        .unwrap_or(0)
}

#[component]
pub(super) fn RouteView(id: String, from: String, to: String) -> impl IntoView {
    let athens = id.starts_with(kyss_shared::athens::LINE);
    let city = if athens { "athens" } else { "london" };
    let data = load::<LondonLine>(format!("/api/{city}/line?id={}", encode(&id)));
    move || {
        data.with(|result|{
        let Some(Some(line))=result else{return waiting(result.is_some())};
        let initial=branch(&line.routes,&from,&to);
        let variant=RwSignal::new(initial);
        let options=line.routes.iter().enumerate().map(|(i,r)|view!{
            <option value=i.to_string() selected=i==initial>{r.name.clone()}</option>
        }).collect_view();
        view!{
            <h1 class="bus-heading"><span class="line-chip">{line.code.clone()}</span>{if athens{"Aten"}else{"London"}}</h1>
            <label class="variant-label">"Retning og trasé"
                <select on:change=move |ev| {if let Ok(i)=event_target_value(&ev).parse::<usize>(){variant.set(i)}}>
                    {options}
                </select>
            </label>
            <p class="station-update">{if athens{"Trykk på eit stopp for avgangar"}else{"Vanleg trasé · Trykk på eit stopp for sanntid"}}</p>
            {move ||data.with(|result|{
                let r=result.as_ref()?.as_ref()?.routes.get(variant.get())?;
                Some(stops(&r.stops,r.path.as_deref()))
            })}
            {if athens{view!{<AthensCredit/>}.into_any()}else{view!{<Attribution/>}.into_any()}}
        }.into_any()
    })
    }
}
