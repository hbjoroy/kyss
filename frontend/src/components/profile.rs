//! Opt in per device. A stored baseline makes concurrent changes visible
//! and keeps an offline edit from being silently replaced on reconnect.
use crate::storage::AppDataSignal;
use kyss_shared::profile::{Profile, Snapshot};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

const KEY: &str = "kyss.sync.v1";
fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}
pub fn disconnect() {
    if let Some(s) = storage() {
        let _ = s.remove_item(KEY);
    }
}
fn baseline() -> Option<Snapshot> {
    serde_json::from_str(&storage()?.get_item(KEY).ok()??).ok()
}
fn remember(s: &Snapshot) -> bool {
    storage()
        .and_then(|store| store.set_item(KEY, &serde_json::to_string(s).ok()?).ok())
        .is_some()
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Idle,
    Busy,
    Login,
    Ready,
    Synced,
    Conflict,
    Failed,
    Deleted,
    Limit,
    Local,
}
#[derive(Clone, Copy)]
enum Action {
    Refresh,
    Merge,
    UseCloud,
    Delete,
}
#[derive(Clone, Copy)]
struct ProfileSync {
    app: AppDataSignal,
    status: RwSignal<Status>,
    preview: RwSignal<Option<Snapshot>>,
    open: RwSignal<bool>,
    confirm: RwSignal<bool>,
    last: RwSignal<Option<Snapshot>>,
}
async fn request(method: &str, input: Option<&Snapshot>) -> Result<Snapshot, Status> {
    let controller = web_sys::AbortController::new().map_err(|_| Status::Failed)?;
    let opts = web_sys::RequestInit::new();
    opts.set_method(method);
    opts.set_signal(Some(&controller.signal()));
    if let Some(s) = input {
        opts.set_body(&JsValue::from_str(
            &serde_json::to_string(s).map_err(|_| Status::Failed)?,
        ));
    }
    let req = web_sys::Request::new_with_str_and_init("/api/profile", &opts)
        .map_err(|_| Status::Failed)?;
    if input.is_some() {
        req.headers()
            .set("Content-Type", "application/json")
            .map_err(|_| Status::Failed)?;
        req.headers()
            .set("X-Kyss-Profile", "1")
            .map_err(|_| Status::Failed)?;
    }
    let _timer = gloo_timers::callback::Timeout::new(12000, move || controller.abort());
    let response = JsFuture::from(window().fetch_with_request(&req))
        .await
        .map_err(|_| Status::Failed)?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| Status::Failed)?;
    match response.status() {
        401 | 403 => return Err(Status::Login),
        409 => return Err(Status::Conflict),
        413 | 422 => return Err(Status::Limit),
        200 => (),
        _ => return Err(Status::Failed),
    }
    let json = JsFuture::from(response.json().map_err(|_| Status::Failed)?)
        .await
        .map_err(|_| Status::Failed)?;
    serde_wasm_bindgen::from_value(json).map_err(|_| Status::Failed)
}

enum Reconcile {
    Offer,
    Same,
    Pull,
    Push,
    Conflict,
    Removed,
}
fn reconcile(base: Option<&Snapshot>, cloud: &Snapshot, local: &Profile) -> Reconcile {
    let Some(base) = base.filter(|b| b.account == cloud.account) else {
        return Reconcile::Offer;
    };
    if cloud.profile.is_none() {
        return Reconcile::Removed;
    }
    if cloud.profile.as_ref() == Some(local) {
        return Reconcile::Same;
    }
    if base.revision == cloud.revision {
        return Reconcile::Push;
    }
    if base.profile.as_ref() == Some(local) {
        Reconcile::Pull
    } else {
        Reconcile::Conflict
    }
}
impl ProfileSync {
    fn local(self) -> Profile {
        self.app.data.with_untracked(Profile::from_local)
    }
    fn run(self, action: Action) {
        if self.status.get_untracked() == Status::Busy {
            return;
        }
        self.status.set(Status::Busy);
        self.confirm.set(false);
        leptos::task::spawn_local(async move {
            let mut status = self.sync(action).await.unwrap_or_else(|s| s);
            if status == Status::Conflict
                && let Ok(remote) = request("GET", None).await
            {
                self.preview.set(Some(remote));
            }
            if status == Status::Login {
                self.preview.set(None)
            }
            if status == Status::Synced
                && self.last.with_untracked(|s| {
                    s.as_ref().and_then(|x| x.profile.as_ref()) != Some(&self.local())
                })
            {
                status = Status::Conflict;
            }
            self.status.set(status);
        });
    }
    async fn sync(self, action: Action) -> Result<Status, Status> {
        let before = self.local();
        let base = self.last.get_untracked();
        let mut cloud = if matches!(action, Action::Refresh) {
            request("GET", None).await?
        } else {
            self.preview.get_untracked().ok_or(Status::Failed)?
        };
        self.preview.set(Some(cloud.clone()));
        if self.local() != before || baseline() != base {
            return Err(Status::Conflict);
        }
        let push = match action {
            Action::Refresh => match reconcile(base.as_ref(), &cloud, &before) {
                Reconcile::Offer => {
                    if base.is_some() {
                        disconnect();
                        self.last.set(None);
                    }
                    return Ok(Status::Ready);
                }
                Reconcile::Removed => {
                    disconnect();
                    self.last.set(None);
                    return Ok(Status::Deleted);
                }
                Reconcile::Conflict => return Err(Status::Conflict),
                Reconcile::Push => Some(before.clone()),
                Reconcile::Same | Reconcile::Pull => None,
            },
            Action::UseCloud => None,
            Action::Merge => Some(
                cloud
                    .profile
                    .as_ref()
                    .map_or_else(|| before.clone(), |p| p.merge(&before)),
            ),
            Action::Delete => {
                request("DELETE", Some(&cloud)).await?;
                disconnect();
                self.last.set(None);
                self.preview.set(None);
                return Ok(Status::Deleted);
            }
        };
        if let Some(data) = push
            && cloud.profile.as_ref() != Some(&data)
        {
            cloud.profile = Some(data);
            cloud = request("PUT", Some(&cloud)).await?;
        }
        if self.local() != before || baseline() != base {
            return Err(Status::Conflict);
        }
        let data = cloud.profile.clone().ok_or(Status::Failed)?;
        if !remember(&cloud) {
            return Err(Status::Local);
        }
        self.last.set(Some(cloud.clone()));
        self.preview.set(Some(cloud));
        if data != before {
            self.app.data.update(|d| data.apply(d))
        }
        Ok(Status::Synced)
    }
}

pub fn install(app: AppDataSignal) {
    let returning = window().location().search().as_deref() == Ok("?profile=1");
    let sync = ProfileSync {
        app,
        status: RwSignal::new(Status::Idle),
        preview: RwSignal::new(None),
        open: RwSignal::new(returning),
        confirm: RwSignal::new(false),
        last: RwSignal::new(baseline()),
    };
    provide_context(sync);
    if returning && let Ok(h) = window().history() {
        let _ = h.replace_state_with_url(&JsValue::NULL, "", Some("/"));
    }
    if returning || sync.last.with_untracked(Option::is_some) {
        sync.run(Action::Refresh)
    }
    let data = Memo::new(move |_| app.data.with(Profile::from_local));
    Effect::new(move |_| {
        let current = data.get();
        if sync.last.with_untracked(|s| {
            s.as_ref()
                .is_some_and(|b| b.profile.as_ref() != Some(&current))
        }) && !matches!(
            sync.status.get_untracked(),
            Status::Conflict | Status::Login | Status::Limit
        ) {
            sync.run(Action::Refresh)
        }
    });
    let check = move || {
        if !document().hidden()
            && sync.last.with_untracked(Option::is_some)
            && matches!(sync.status.get_untracked(), Status::Synced | Status::Failed)
        {
            sync.run(Action::Refresh)
        }
    };
    let focus = window_event_listener(leptos::ev::focus, move |_| check());
    on_cleanup(move || focus.remove());
    leptos::task::spawn_local_scoped_with_cancellation(async move {
        loop {
            gloo_timers::future::TimeoutFuture::new(90000).await;
            check();
        }
    });
}

#[component]
pub fn ProfilePanel() -> impl IntoView {
    let sync = expect_context::<ProfileSync>();
    let status = move || sync.status.get();
    let busy = move || status() == Status::Busy;
    let remote = move || {
        sync.preview
            .with(|s| s.as_ref().is_some_and(|p| p.profile.is_some()))
    };
    let connected = move || sync.last.with(Option::is_some);
    let stop = move || {
        disconnect();
        sync.last.set(None);
        sync.confirm.set(false);
        sync.status.set(Status::Ready);
    };
    view! {
        <div class="profile">
            <button class="text-button" aria-expanded=move||sync.open.get().to_string() on:click=move |_|{
                sync.open.update(|v|*v= !*v);
                if sync.open.get_untracked(){sync.run(Action::Refresh)}
            }>{move||match status(){
                Status::Synced=>"Profil · synkronisert",
                Status::Busy=>"Profil · synkroniserer …",
                Status::Conflict=>"Profil · sjå endringar",
                Status::Failed | Status::Limit | Status::Local=>"Profil · sjekk synkronisering",
                Status::Login if connected()=>"Profil · logg inn på nytt",
                _=>"Profil og synkronisering"
            }}</button>
            <Show when=move||sync.open.get()>
              <div class="profile-box">
                <strong>{move||sync.preview.with(|p|p.as_ref().map(|s|format!("Profil · {}",s.name)).unwrap_or_else(||"Ta med favorittane dine".into()))}</strong>
                <p role="status">{move||match status(){
                    Status::Idle|Status::Busy=>"Hentar profil …",
                    Status::Login=>"Med Authentik kan du synkronisere favorittar og innstillingar mellom einingar. Du kan framleis bruke Kyss utan konto.",
                    Status::Ready if remote()=>"Du har ein lagra profil. Ved samanslåing tek vi med favorittane her og brukar innstillingane frå profilen.",
                    Status::Ready=>"Slå på synk for å lagre favorittar og innstillingar i profilen din.",
                    Status::Conflict=>"Det er endringar på fleire einingar. Slå saman for å behalde favorittane frå begge.",
                    Status::Failed=>"Fekk ikkje kontakt med profilen. Favorittane er framleis på denne eininga.",
                    Status::Limit=>"Profilen er for stor eller inneheld reisemål kontoen ikkje har tilgang til.",
                    Status::Local=>"Nettlesaren kunne ikkje lagre synkroniseringsvalet.",
                    Status::Synced=>"Favorittar og innstillingar er synkroniserte.",
                    Status::Deleted=>"Profilen er sletta frå tenaren. Favorittane er framleis på denne eininga."
                }}</p>
                <small>"Posisjon og søkjehistorikk blir ikkje synkroniserte. Favorittane blir verande på eininga når du loggar ut."</small>
                <Show when=move||status()==Status::Login>
                    <a class="btn btn-primary" rel="external" href="/oauth2/start">"Logg inn med Authentik"</a>
                </Show>
                <Show when=move||matches!(status(),Status::Ready|Status::Conflict) && sync.preview.with(Option::is_some)>
                    <button class="btn btn-primary" on:click=move |_|sync.run(Action::Merge)>
                        {move||if remote(){"Slå saman og synkroniser"}else{"Slå på synkronisering"}}</button>
                    <Show when=remote>
                        <button class="text-button" on:click=move |_|{
                            if sync.local().trip_types.is_empty() || window().confirm_with_message("Erstatte favorittar og innstillingar på denne eininga med profilen frå tenaren?").unwrap_or(false) {sync.run(Action::UseCloud)}
                        }>"Bruk berre den lagra profilen"</button>
                    </Show>
                </Show>
                <Show when=move||matches!(status(),Status::Synced|Status::Failed|Status::Deleted|Status::Local|Status::Limit|Status::Conflict)>
                    <button class="text-button" on:click=move |_|sync.run(Action::Refresh)>"Oppdater profil"</button>
                </Show>
                <Show when=move||connected() && !busy()>
                    <button class="text-button" on:click=move |_|stop()>"Stopp synk på denne eininga"</button>
                </Show>
                <Show when=move||remote() && !busy()>
                    <Show when=move||sync.confirm.get() fallback=move||view!{
                        <button class="text-button" on:click=move |_|sync.confirm.set(true)>"Slett profil frå tenaren"</button>
                    }>
                        <p>"Slette den felles Kyss-profilen? Lokale kopiar og Authentik-kontoen blir verande."</p>
                        <button class="text-button" on:click=move |_|sync.run(Action::Delete)>"Ja, slett frå tenaren"</button>
                        <button class="text-button" on:click=move |_|sync.confirm.set(false)>"Avbryt"</button>
                    </Show>
                </Show>
                <Show when=move||!busy() && status()!=Status::Login>
                    <a class="text-button" rel="external" href="/oauth2/sign_out" on:click=move |_|stop()>"Logg ut av Kyss"</a>
                </Show>
              </div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(id: &str, rev: &str) -> Snapshot {
        Snapshot {
            account: id.into(),
            name: id.into(),
            revision: Some(rev.into()),
            profile: Some(Profile::from_local(&Default::default())),
        }
    }
    #[test]
    fn opt_in_is_per_account_and_concurrent_changes_require_a_choice() {
        let base = snapshot("a", "1");
        let mut next = snapshot("a", "2");
        next.profile.as_mut().unwrap().min_transfer_minutes = 9;
        let mut local = base.profile.clone().unwrap();
        assert!(matches!(reconcile(None, &next, &local), Reconcile::Offer));
        assert!(matches!(
            reconcile(Some(&base), &next, &local),
            Reconcile::Pull
        ));
        local.min_transfer_minutes = 8;
        assert!(matches!(
            reconcile(Some(&base), &base, &local),
            Reconcile::Push
        ));
        assert!(matches!(
            reconcile(Some(&base), &next, &local),
            Reconcile::Conflict
        ));
        next.account = "b".into();
        assert!(matches!(
            reconcile(Some(&base), &next, &local),
            Reconcile::Offer
        ));
        next.account = "a".into();
        next.profile = None;
        assert!(matches!(
            reconcile(Some(&base), &next, &local),
            Reconcile::Removed
        ));
    }
}
