use crate::i18n as msg;
use leptos::prelude::*;

/// The saved emoji is still the storage key, including for older favourites.
fn favourite_icons() -> [(&'static str, &'static str); 9] {
    [
        ("🚌", msg::bus()),
        ("🏢", msg::work()),
        ("🏠", msg::house()),
        ("🍺", msg::friday_beer()),
        ("👫", msg::friends()),
        ("🚶", msg::stroll()),
        ("🎉", msg::party()),
        ("🛒", msg::shopping()),
        ("🏋️", msg::training()),
    ]
}

#[component]
pub fn Icon(#[prop(into)] name: String) -> impl IntoView {
    let path = match name.as_str() {
        "locate" => {
            "M12 1v4m0 14v4M1 12h4m14 0h4M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
        }
        "pin" => "M20 10c0 6-8 12-8 12S4 16 4 10a8 8 0 1 1 16 0ZM15 10a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
        "edit" => "M4 16 16 4a2.83 2.83 0 0 1 4 4L8 20l-5 1z M14 6l4 4",
        "check" => "m4 12 5 5L20 6",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0M15 15l6 6",
        "swap" => "M7 20V4L3 8M7 4l4 4m6-4v16l-4-4m4 4 4-4",
        "back" => "M20 12H4m7-7-7 7 7 7",
        "star" => "m12 3 2.9 5.8 6.4.9-4.6 4.5 1.1 6.4-5.8-3-5.8 3 1.1-6.4-4.6-4.5 6.4-.9z",
        "up" => "M12 20V4m-7 7 7-7 7 7",
        "down" => "M12 4v16m-7-7 7 7 7-7",
        "remove" => "M5 6h14M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
        "chevron" => "m6 9 6 6 6-6",
        "🏢" => "M9 7V4h6v3M4 7h16q1 0 1 2v9q0 2-2 2H5q-2 0-2-2V9q0-2 1-2ZM3 12q9 5 18 0M12 13v3",
        "🍺" => {
            "M5 8q-3-3 1-4 2-4 5-1 3-2 5 1 4 1 1 4H5v11q0 2 2 2h8q2 0 2-2V8m0 2h2q2 0 2 2v3q0 2-2 2h-2M9 11v6m4-6v6"
        }
        "👫" => {
            "M13 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M2 20v-1q0-4 7-4t7 4v1M16 4q6 4 0 8m2 3q4 1 4 5"
        }
        "🏠" => "M3 11l9-8 9 8M5 10v11h5v-7h4v7h5V10",
        "🚶" => {
            "M16 4a2 2 0 1 1-4 0 2 2 0 1 1 4 0M6 13l2-4 5-1 3 5h4M13 8l-2 7 5 2v5M11 15l-2 4-5 2"
        }
        "🎉" => "m3 21 5-15 10 10-15 5Zm4-10 6 6M13 6l1-3m4 8 3-1m-5-2 4-4",
        "🛒" => {
            "M2 4h3l3 12h11l3-9H6M10 20a1 1 0 1 1-2 0 1 1 0 1 1 2 0m9 0a1 1 0 1 1-2 0 1 1 0 1 1 2 0"
        }
        "🏋️" => "M2 10v4m3-7v10m3-12v14m8-14v14m3-12v10m3-7v4M8 12h8",
        "🚌" => "M5 18h14V6q0-3-7-3T5 6zM5 7h14M5 12h14M8 15h.1m7.9 0h.1M7 18v3m10-3v3",
        _ => return view! { <span aria-hidden="true">{name}</span> }.into_any(),
    };
    view! {
        <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true" fill="none"
            stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <path d=path />
        </svg>
    }
    .into_any()
}

#[component]
pub fn FavouriteIcon(#[prop(into)] name: String) -> impl IntoView {
    let tone = match name.as_str() {
        "🍺" | "🎉" => "amber",
        "👫" => "violet",
        "🏠" | "🚶" => "green",
        _ => "blue",
    };
    view! { <span class="fav-icon" data-tone=tone><Icon name=name /></span> }
}

#[component]
pub fn IconPicker(icon: RwSignal<String>) -> impl IntoView {
    view! {
        <div class="icon-picker" role="group" aria-label=msg::choose_icon()>
            {favourite_icons().into_iter().map(|(key,label)| view! {
                <button class="icon-btn" title=label aria-label=label
                    aria-pressed=move || (icon.get()==key).to_string()
                    class:selected=move || icon.get()==key
                    on:click=move |_| icon.set(key.to_owned())>
                    <Icon name=key />
                </button>
            }).collect_view()}
        </div>
    }
}
