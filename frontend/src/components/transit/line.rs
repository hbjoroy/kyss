use super::{Navigation, Page, load, waiting};
use crate::components::icon::Icon;
use kyss_shared::transit::{Departure, Pattern, Timetable};
use leptos::prelude::*;
use urlencoding::encode;

fn intervals(departures: &[Departure]) -> Vec<(&[Departure], Option<u32>)> {
    let mut spans = Vec::new();
    let mut tail = departures;
    let gap = |a: &Departure, b: &Departure| {
        (a.second == b.second)
            .then(|| b.minute.checked_sub(a.minute))
            .flatten()
            .filter(|v| (1..20).contains(v))
    };
    while !tail.is_empty() {
        let step = tail.get(1).and_then(|b| gap(&tail[0], b));
        let mut n = 1;
        if step.is_some() {
            while n < tail.len() && gap(&tail[n - 1], &tail[n]) == step {
                n += 1
            }
        }
        if n < 3 {
            n = 1
        }
        spans.push((&tail[..n], step.filter(|_| n >= 3)));
        tail = &tail[n..];
    }
    spans
}

fn time(d: &Departure) -> String {
    let m = d.minute;
    let extra = if m >= 1440 {
        format!(" +{}", m / 1440)
    } else {
        String::new()
    };
    format!("{:02}:{:02}{extra}", m / 60 % 24, m % 60)
}

fn times(date: &str, pattern: &Pattern, journey: &str) -> impl IntoView + use<> {
    let nav = expect_context::<Navigation>();
    let button = |d: &Departure| {
        let run = Page::Run {
            id: d.journey.clone(),
            date: date.to_owned(),
            index: None,
        };
        let choice = d.journey.clone();
        view! {
            <button class="timetable-time" class:selected=d.journey==journey
                on:click=move |_|{
                    nav.remember_line(Some(&choice), true);
                    nav.open(run.clone());
                }>{time(d)}</button>
        }
    };
    let groups=intervals(&pattern.departures).into_iter().map(|(items,step)|{
        if let Some(gap)=step{
            let range=format!("{} – {}",time(&items[0]),time(items.last().unwrap()));
            let every=format!("Kvart {gap}. minutt");
            let chosen=items.iter().any(|item|item.journey==journey);
            view!{<details class="time-group" class:chosen=chosen>
                <summary><strong>{range}</strong><span>{every}</span><Icon name="chevron"/></summary>
                <div class="times-grid">{items.iter().map(button).collect_view()}</div>
            </details>}.into_any()
        }else{button(&items[0]).into_any()}
    }).collect_view();
    let label = format!("Rutetider frå {} · {}", pattern.stops[0].name, day(date));
    view! {<div class="times-panel">
        <h2 class="transit-heading">{label}</h2>
        <p class="station-update">"Vel ei tid for å sjå den enkelte bussen med sanntid."</p>
        <div class="times-grid">{groups}</div>
    </div>}
}
pub(super) fn day(date: &str) -> String {
    date.parse::<chrono::NaiveDate>()
        .map(|d| d.format("%d.%m.%Y").to_string())
        .unwrap_or_default()
}

pub(super) fn stops(
    stops: &[kyss_shared::transit::Place],
    path: Option<&str>,
) -> impl IntoView + use<> {
    let nav = expect_context::<Navigation>();
    let ready = RwSignal::new(false);
    let selected = RwSignal::new(None::<String>);
    let route=path.filter(|p|!p.is_empty()).map(|path|{
        serde_json::json!([{"walk":false,"path":path,"stops":stops.iter().map(|p|p.point).collect::<Vec<_>>()}]).to_string()
    });
    let ids = serde_json::json!(stops.iter().map(|s| &s.id).collect::<Vec<_>>()).to_string();
    let buttons=stops.iter().enumerate().map(|(i,s)|{
        let point=format!("{},{}",s.point[0],s.point[1]);
        let compare=point.clone();
        let page=Page::Stop(s.id.clone());
        let label=format!("Vis {} på kartet",s.name);
        view!{<li>
            <button class="pattern-stop" on:click=move |_|nav.open(page.clone())>
                <span>{i+1}</span><span>{s.name.clone()}</span><Icon name="chevron"/>
            </button>
            <button class="focus-stop" hidden=move ||!ready.get() aria-label=label data-point=point
                aria-pressed=move ||selected.with(|p|p.as_ref()==Some(&compare)).to_string()><Icon name="pin"/></button>
        </li>}
    }).collect_view();
    view! {<div class="pattern-stops">
        {route.map(|data|view!{
            <kyss-route-map data-route=data data-stop-ids=ids data-services="[]" role="region" aria-label="Linjekart"
                on:change=move |ev|{
                    let target=event_target::<web_sys::Element>(&ev);
                    if nav.map_target(&target) { return; }
                    ready.set(target.has_attribute("data-ready"));
                    selected.set(target.get_attribute("data-selected"));
                }/>
        })}
        <ol>{buttons}</ol>
    </div>}
}

fn variant_label(patterns: &[Pattern], index: usize) -> String {
    let stops = &patterns[index].stops;
    let from = &stops[0].name;
    let to = &stops[stops.len() - 1].name;
    let matching = patterns
        .iter()
        .enumerate()
        .filter(|(i, p)| {
            *i != index && p.stops[0].name == *from && p.stops.last().is_some_and(|s| s.name == *to)
        })
        .map(|(_, p)| p)
        .collect::<Vec<_>>();
    if !matching.is_empty() {
        if let Some(via) = stops[1..stops.len() - 1].iter().find(|s| {
            matching
                .iter()
                .all(|p| !p.stops.iter().any(|other| other.name == s.name))
        }) {
            return format!("{from} → {to} via {}", via.name);
        }
        if matching.iter().any(|p| p.stops.len() == stops.len()) {
            return format!("{from} → {to} · variant {}", index + 1);
        }
    }
    format!("{from} → {to} · {} stopp", stops.len())
}

#[component]
pub(super) fn LineView(
    id: String,
    date: String,
    journey: String,
    departures: bool,
) -> impl IntoView {
    let nav = expect_context::<Navigation>();
    let data = load::<Timetable>(format!(
        "/api/transit/line?id={}&date={}",
        encode(&id),
        date
    ));
    let show_times = RwSignal::new(departures);
    move || {
        data.with(|result|{
        let Some(Some(line))=result else{return waiting(result.is_some())};
        let selected=line.patterns.iter().position(|p|p.departures.iter().any(|d|d.journey==journey));
        let variant=RwSignal::new(selected.unwrap_or(0));
        let date=date.clone();
        let journey=journey.clone();
        let options=line.patterns.iter().enumerate().map(|(i,_)|{
            let label=variant_label(&line.patterns,i);
            view!{<option value=i.to_string() selected=i==variant.get_untracked()>{label}</option>}
        }).collect_view();
        view!{
            <h1 class="bus-heading"><span class="line-chip">{line.line.public_code.clone()}</span>{line.line.name.clone()}</h1>
            {line.patterns.is_empty().then(||view!{<p class="no-results">"Ingen turar på denne rutedagen."</p>})}
            {(!line.patterns.is_empty()).then(move ||view!{
                <label class="variant-label">"Retning og trasé"
                    <select on:change=move |ev| { if let Ok(i)=event_target_value(&ev).parse::<usize>(){
                            data.with_untracked(|v| {
                                if let Some(first) = v.as_ref().and_then(Option::as_ref)
                                    .and_then(|t|t.patterns.get(i)).and_then(|p|p.departures.first()){
                                    nav.remember_line(Some(&first.journey),show_times.get_untracked());
                                }
                            });
                            variant.set(i)
                        } }>
                        {options}
                    </select>
                </label>
                <div class="transit-tabs">
                    <button aria-pressed=move ||(!show_times.get()).to_string() on:click=move |_|{nav.remember_line(None,false);show_times.set(false)}>"Haldeplassar"</button>
                    <button aria-pressed=move ||show_times.get().to_string() on:click=move |_|{nav.remember_line(None,true);show_times.set(true)}>"Avgangar"</button>
                </div>
                {move ||data.with(|value|{
                    let p=value.as_ref()?.as_ref()?.patterns.get(variant.get())?;
                    Some(if show_times.get(){times(&date,p,&journey).into_any()}else{stops(&p.stops,p.path.as_deref()).into_any()})
                })}
            })}
        }.into_any()
    })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_length_variants_with_same_terminals_show_distinct_via_stops() {
        let variants = ["Storøya skole", "IT Fornebu"].map(|via| Pattern {
            path: None,
            departures: vec![],
            stops: ["Fornebu vest", via, "Grorud T"]
                .iter()
                .map(|s| kyss_shared::transit::Place {
                    id: s.to_string(),
                    name: s.to_string(),
                    point: [0., 0.],
                })
                .collect(),
        });
        assert!(variant_label(&variants, 0).ends_with("via Storøya skole"));
        assert!(variant_label(&variants, 1).ends_with("via IT Fornebu"));
    }

    #[test]
    fn only_identical_intervals_shorter_than_twenty_minutes_are_folded() {
        let times = [0, 10, 20, 30, 50, 70, 80, 85, 90, 95, 96].map(|m| Departure {
            journey: m.to_string(),
            minute: m,
            second: 0,
        });
        let rows = intervals(&times);
        assert_eq!(
            rows.iter().map(|(s, n)| (s.len(), *n)).collect::<Vec<_>>(),
            [(4, Some(10)), (1, None), (1, None), (4, Some(5)), (1, None)]
        );
        assert_eq!(
            rows.iter().map(|(s, _)| s.len()).sum::<usize>(),
            times.len()
        );
        let midnight = Departure {
            journey: "x".into(),
            minute: 1450,
            second: 0,
        };
        assert_eq!(time(&midnight), "00:10 +1");
    }
}
