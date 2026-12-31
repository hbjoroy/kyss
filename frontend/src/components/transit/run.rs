use super::{Navigation, Page, line::day, load, waiting};
use crate::i18n as msg;
use crate::{components::route_detail::RouteDetailView, journey::format_time};
use kyss_shared::TripPattern;
use leptos::prelude::*;

#[derive(Clone, Copy)]
pub struct SelectedVisit(pub Option<usize>);

#[component]
pub(super) fn RunView(id: String, date: String, index: Option<usize>) -> impl IntoView {
    let data = load::<TripPattern>(format!(
        "/api/transit/run?id={}&date={}",
        urlencoding::encode(&id),
        date
    ));
    let nav = expect_context::<Navigation>();
    provide_context(SelectedVisit(index));
    move || {
        data.with(|result|{
        let Some(Some(p))=result else{return waiting(result.is_some())};
        let Some(leg)=p.legs.first() else{return waiting(true)};
        let Some(page)=Page::line(leg) else{return waiting(true)};
        let code=leg.line.as_ref().map(|l|l.public_code.clone()).unwrap_or_default();
        let title=msg::line_details(&code);
        let trip=format!("{} → {}",leg.from_name,leg.to_name);
        let details=format!("{} · {} – {}",day(&date),format_time(&leg.expected_start),format_time(&leg.expected_end));
        view!{
            <h1 class="bus-heading">
                <button class="line-chip" aria-label=title on:click=move |_|nav.open(page.clone())>{code}</button>
                {trip}
            </h1>
            <p class="station-update">{details}</p>
            <div class="run-card"><RouteDetailView pattern=p.clone() /></div>
        }.into_any()
    })
    }
}
