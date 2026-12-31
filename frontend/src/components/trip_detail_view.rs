use crate::i18n as msg;
use crate::journey::{duration, format_time};
use kyss_shared::TripPattern;
use leptos::prelude::*;

use crate::components::route_detail::RouteDetailView;

/// Context signal for the full-screen trip detail view.
/// Set to Some(pattern) to show the full view; None to dismiss.
#[derive(Clone, Copy)]
pub struct FullTripViewSignal(pub RwSignal<Option<TripPattern>>);

/// Full-screen trip detail view that takes over the main content area.
/// This component is the extensible container — add new sections/features here.
#[component]
pub fn TripDetailView(pattern: TripPattern) -> impl IntoView {
    let signal = expect_context::<FullTripViewSignal>();

    let duration = duration(pattern.duration);
    let start = format_time(&pattern.start_time);
    let end = format_time(&pattern.end_time);
    let nav = expect_context::<crate::components::transit::Navigation>();
    let key = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" && !nav.active_untracked() {
            signal.0.set(None);
        }
    });
    on_cleanup(move || key.remove());
    let summary = format!("{start} → {end} · {duration}");

    view! {
        <div class="trip-detail-fullview" role="dialog" aria-label=msg::full_trip() aria-modal="true">
            <div class="trip-detail-toolbar">
                <button
                    class="trip-detail-close"
                    on:click=move |_| signal.0.set(None)
                    title=msg::close() aria-label=msg::close()
                >
                    "✕"
                </button>
                <span class="trip-detail-summary">{summary}</span>
            </div>
            <div class="trip-detail-content">
                <RouteDetailView pattern=pattern fullscreen=true />
            </div>
        </div>
    }
}
