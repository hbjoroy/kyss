use crate::components::area::Area;
use crate::i18n as msg;
use chrono::{DateTime, NaiveTime, TimeZone, Utc};
use kyss_shared::TimePeriod;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::storage::AppDataSignal;

/// Returns the selected ISO-8601 datetime string, or None for "now".
#[component]
pub fn TimePicker(area: Area, selected_time: RwSignal<Option<String>>) -> impl IntoView {
    let app_data = expect_context::<AppDataSignal>();
    let active_period = RwSignal::new(Option::<String>::None);
    let show_adjust = RwSignal::new(false);
    let time_value = RwSignal::new(
        now()
            .with_timezone(&area.zone())
            .format("%H:%M")
            .to_string(),
    );

    // "Now" is the default
    let select_now = move |_| {
        selected_time.set(None);
        active_period.set(None);
        show_adjust.set(false);
    };

    let on_time_input = move |ev: web_sys::Event| {
        let target = ev.target().unwrap();
        let input: web_sys::HtmlInputElement = target.dyn_into().unwrap();
        let val = input.value();
        time_value.set(val.clone());
        selected_time.set(next_time(&val, area, now()));
        // Clear period highlight if time drifts outside the active period
        if let Some(pid) = active_period.get_untracked() {
            let periods = app_data.data.get_untracked().time_periods;
            if let Some(p) = periods.iter().find(|p| p.id == pid)
                && !time_in_period(&val, p)
            {
                active_period.set(None);
            }
        }
    };

    view! {
        <div class="time-picker">
            <label>{msg::when()}</label>
            <div class="time-periods">
                <button
                    class="period-chip"
                    class:active=move || selected_time.get().is_none()
                    on:click=select_now
                >
                    {msg::now_chip()}
                </button>
                {move || {
                    let periods = app_data.data.get().time_periods;
                    periods.into_iter().map(|p| {
                        let pid = p.id.clone();
                        let pid2 = p.id.clone();
                        let start = p.start.clone();
                        let icon = p.icon.clone();
                        let name = match p.name.as_str() {
                            "Morgen" | "Morgon" => msg::morning().to_owned(),
                            "Formiddag" => msg::mid_morning().to_owned(),
                            "Lunsj" => msg::lunch().to_owned(),
                            "Ettermiddag" => msg::afternoon().to_owned(),
                            "Kveld" => msg::evening().to_owned(),
                            "Fra jobb" | "Frå jobb" => msg::after_work().to_owned(),
                            _ => p.name.clone(),
                        };
                        view! {
                            <button
                                class="period-chip"
                                class:active=move || active_period.get().as_deref() == Some(&pid)
                                on:click=move |_| {
                                    time_value.set(start.clone());
                                    selected_time.set(next_time(&start,area,now()));
                                    active_period.set(Some(pid2.clone()));
                                    show_adjust.set(true);
                                }
                                title={format!("{} – {}", p.start, p.end)}
                            >
                                {icon}" "{name}
                            </button>
                        }
                    }).collect_view()
                }}
            </div>

            <Show when=move || show_adjust.get() || selected_time.get().is_some()>
                <div class="time-adjust">
                    <input
                        type="time"
                        class="time-input" aria-label=msg::departure_time()
                        prop:value=time_value
                        on:input=on_time_input
                    />
                    {move || {
                        let pid = active_period.get()?;
                        let periods = app_data.data.get().time_periods;
                        let period = periods.iter().find(|p| p.id == pid)?;
                        let range = format!("{} – {}", period.start, period.end);
                        Some(view! { <span class="period-range">{range}</span> })
                    }}
                    <button
                        class="time-clear"
                        on:click=select_now
                        title=msg::use_now()
                    >
                        "✕"
                    </button>
                </div>
            </Show>
        </div>
    }
}

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp_millis(js_sys::Date::now() as i64).unwrap_or_default()
}
fn next_time(hhmm: &str, area: Area, now: DateTime<Utc>) -> Option<String> {
    let zone = area.zone();
    let day = now.with_timezone(&zone).date_naive();
    let time = NaiveTime::parse_from_str(hhmm, "%H:%M").ok()?;
    for date in [day, day.succ_opt()?] {
        let local = date.and_time(time);
        // Resolve the next real occurrence across clock changes.
        let candidates = zone.from_local_datetime(&local);
        for t in [candidates.earliest(), candidates.latest()]
            .into_iter()
            .flatten()
        {
            if t.timestamp() + 60 > now.timestamp() {
                return Some(t.to_rfc3339());
            }
        }
    }
    None
}

fn time_in_period(hhmm: &str, period: &TimePeriod) -> bool {
    hhmm >= period.start.as_str() && hhmm <= period.end.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_departure_when_planning_from_another_country() {
        let now = "2026-06-01T11:00:00Z".parse().unwrap();
        assert_eq!(
            next_time("12:30", Area::London, now).unwrap(),
            "2026-06-01T12:30:00+01:00"
        );
        assert_eq!(
            next_time("12:30", Area::Norway, now).unwrap(),
            "2026-06-02T12:30:00+02:00"
        );
    }
}
