//! UI language belongs to this browser, independently of the travel area and profile.
//! Resolve it before mounting. Switching on the home screen reloads the app, so
//! existing components and the map always use the same language.
use leptos::prelude::*;
use std::cell::Cell;
use std::fmt::Display;

const KEY: &str = "kyss.language.v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    Nynorsk,
    Kiswahili,
    Sheng,
}

impl Language {
    fn parse(tag: &str) -> Option<Self> {
        // A Kenyan system locale still means standard Kiswahili. Use Sheng
        // only on explicit selection or via the shareable ?lang=sheng link.
        if tag.eq_ignore_ascii_case("sheng") || tag.eq_ignore_ascii_case(Self::Sheng.code()) {
            return Some(Self::Sheng);
        }
        match tag.split('-').next()?.to_ascii_lowercase().as_str() {
            "nn" => Some(Self::Nynorsk),
            "sw" => Some(Self::Kiswahili),
            _ => None,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Nynorsk => "nn",
            Self::Kiswahili => "sw",
            Self::Sheng => "sw-KE-x-sheng",
        }
    }
}

thread_local! {
    static ACTIVE: Cell<Language> = const { Cell::new(Language::Nynorsk) };
}

fn preferred(link: Option<&str>, saved: Option<&str>, browser: Option<&str>) -> Language {
    [link, saved, browser]
        .into_iter()
        .flatten()
        .find_map(Language::parse)
        .unwrap_or(Language::Nynorsk)
}

pub fn init() {
    let url = window()
        .location()
        .href()
        .ok()
        .and_then(|s| web_sys::Url::new(&s).ok());
    let link = url.as_ref().and_then(|u| u.search_params().get("lang"));
    let storage = window().local_storage().ok().flatten();
    let saved = storage
        .as_ref()
        .and_then(|s| s.get_item(KEY).ok().flatten());
    let current = preferred(
        link.as_deref(),
        saved.as_deref(),
        window().navigator().language().as_deref(),
    );
    ACTIVE.set(current);
    if let Some(root) = document().document_element() {
        let _ = root.set_attribute("lang", current.code());
    }
    document().set_title(page_title());
    if matches!(current, Language::Kiswahili | Language::Sheng)
        && let Ok(Some(manifest)) = document().query_selector("link[rel=manifest]")
    {
        let _ = manifest.set_attribute("href", "/public/manifest-sw.json");
    }
    // A language link is a one-off choice. Keep other query parameters and
    // transit deep links intact, even when browser storage is unavailable.
    if link.as_deref().and_then(Language::parse).is_some()
        && let Some(storage) = storage
        && storage.set_item(KEY, current.code()).is_ok()
        && let (Some(url), Ok(history)) = (url, window().history())
    {
        url.search_params().delete("lang");
        let _ = history.replace_state_with_url(
            &history.state().unwrap_or_default(),
            "",
            Some(&url.href()),
        );
    }
}

#[component]
pub fn LanguageSwitch() -> impl IntoView {
    let items = [
        (Language::Nynorsk, "Nynorsk"),
        (Language::Kiswahili, "Kiswahili"),
        (Language::Sheng, "Sheng"),
    ];
    view! {
        <div class="language-choice" role="group" aria-label=language()>
            {items.into_iter().map(|(lang, name)| {
                let current = ACTIVE.get() == lang;
                view! {
                    <button type="button" lang=lang.code() aria-pressed=current.to_string()
                        on:click=move |_| if !current {
                            let _ = window().location().replace(&format!("/?lang={}", lang.code()));
                        }>{name}</button>
                }
            }).collect_view()}
        </div>
    }
}

// Only these Kyss-authored fragments in provider results are localized. Do
// not rewrite saved stops, user-entered favourite names or provider notices.
pub fn stop_name(name: &str) -> String {
    if matches!(ACTIVE.get(), Language::Kiswahili | Language::Sheng) {
        if name == "Her eg er" {
            return here().to_owned();
        }
        return name.replacen(" · mot ", direction_marker(), 1);
    }
    name.to_owned()
}

pub fn notice(text: String) -> String {
    if text == "TfL melder avvik på denne strekninga." {
        tfl_alert().to_owned()
    } else if let Some(body) = text.strip_prefix("Planlagt arbeid · ") {
        planned_work(body)
    } else {
        text
    }
}

pub fn athens_status(status: &str) -> &str {
    match status {
        "Rutetid" => scheduled(),
        "Sanntid" => realtime(),
        "Passert" => already_passed(),
        _ => status,
    }
}

// The colloquial register inherits standard Kiswahili when no override is
// needed, including for consent, privacy and confirmation of deletion.
macro_rules! sheng {
    ($sw:literal) => {
        $sw
    };
    ($sw:literal, $override:literal) => {
        $override
    };
}

// Use literal formats so rustc checks named arguments in every translation.
macro_rules! messages {
    ($($key:ident: $nn:literal => $sw:literal $(, sheng: $local:literal)?;)*) => {$(
        pub fn $key() -> &'static str {
            match ACTIVE.get() {
                Language::Nynorsk => $nn,
                Language::Kiswahili => $sw,
                Language::Sheng => sheng!($sw $(, $local)?),
            }
        }
    )*};
}

macro_rules! formatted {
    ($($key:ident($($arg:ident),+): $nn:literal => $sw:literal $(, sheng: $local:literal)?;)*) => {$(
        pub fn $key($($arg: impl Display),+) -> String {
            match ACTIVE.get() {
                Language::Nynorsk => format!($nn, $($arg = $arg),+),
                Language::Kiswahili => format!($sw, $($arg = $arg),+),
                Language::Sheng => format!(sheng!($sw $(, $local)?), $($arg = $arg),+),
            }
        }
    )*};
}

messages! {
    // Global
    page_title: "Kyss — Finn din neste reise" => "Kyss — Tafuta safari yako inayofuata", sheng: "Kyss — Leo tunaishia wapi?";
    language: "Språk" => "Lugha";
    sunday: "Søndag" => "Jumapili";
    monday: "Måndag" => "Jumatatu";
    tuesday: "Tysdag" => "Jumanne";
    wednesday: "Onsdag" => "Jumatano";
    thursday: "Torsdag" => "Alhamisi";
    friday: "Fredag" => "Ijumaa";
    saturday: "Laurdag" => "Jumamosi";
    home_link: "Kyss – framsida" => "Kyss – mwanzo", sheng: "Kyss – home";
    not_found: "Fann ikkje sida" => "Ukurasa haukupatikana", sheng: "Hii page haiko";
    back: "Tilbake" => "Rudi";
    home: "Framsida" => "Mwanzo", sheng: "Home";
    close: "Lukk" => "Funga";
    refresh: "Oppdater" => "Onyesha upya", sheng: "Refresh";
    retry: "Prøv igjen" => "Jaribu tena";
    save: "Lagre" => "Hifadhi", sheng: "Save";
    cancel: "Avbryt" => "Ghairi", sheng: "Cancel";
    loading: "Hentar …" => "Inapakia …", sheng: "Inaload …";
    no_matches: "Ingen treff" => "Hakuna matokeo", sheng: "Hakuna result";

    // Regions and access
    norway: "Noreg" => "Norway";
    athens: "Aten" => "Athens";
    area: "Reiseområde" => "Eneo la safari", sheng: "Area ya safari";
    bus_only: "Berre buss" => "Mabasi tu", sheng: "Bus tu";
    tfl_terms: "Vilkår for TfL-data" => "Masharti ya data ya TfL";
    checking: "Sjekkar tilgang …" => "Inakagua ruhusa …", sheng: "Tunacheki access …";
    athens_login: "Prøveversjonen av Aten krev innlogging med Authentik." => "Ili kujaribu huduma ya Athens, ingia kupitia Authentik.", sheng: "Ku-try Athens, ingia na Authentik.";
    athens_denied: "Kontoen din har ikkje tilgang til Aten." => "Akaunti yako haina ruhusa ya kutumia huduma ya Athens.", sheng: "Account yako haina access ya Athens.";
    athens_closed: "Aten er ikkje opna for bruk enno." => "Huduma ya Athens bado haijafunguliwa.", sheng: "Athens bado haijafunguliwa.";
    athens_error: "Fekk ikkje sjekka tilgangen til Aten. Prøv igjen seinare." => "Imeshindikana kuangalia ruhusa ya kutumia huduma ya Athens. Jaribu tena baadaye.", sheng: "Hatukuweza kucheki access ya Athens. Jaribu tena baadaye.";
    login: "Logg inn med Authentik" => "Ingia kupitia Authentik", sheng: "Ingia na Authentik";
    logout: "Logg ut av Kyss" => "Ondoka kwenye Kyss", sheng: "Log out";
    athens_credits: "Aten · Staseis, OASA og STASY" => "Athens · Staseis, OASA na STASY";
    athens_data: "Sanntid for buss når det finst. Metro og trikk følgjer rettleiande rutetider. Kartposisjonar merkte «Estimert» er rekna frå rutetabellen." => "Taarifa za moja kwa moja za mabasi huonyeshwa zikipatikana. Nyakati za metro na tramu ni za makadirio. Alama za «Makadirio» kwenye ramani hutegemea ratiba.", sheng: "Tunaonyesha bus live tukipata data. Time za metro na tram ni makadirio. «Estimate» kwa map inatoka kwa timetable.";
    stasy_times: "Rutetider hos STASY" => "Ratiba za STASY", sheng: "Timetable ya STASY";

    // Favourites
    find_trip: "Finn ei reise" => "Tafuta safari", sheng: "Leo tunaishia wapi?";
    favourites: "Favorittar" => "Vipendwa", sheng: "Route zangu";
    done: "Ferdig" => "Nimemaliza", sheng: "Sawa";
    edit: "Rediger" => "Hariri", sheng: "Edit";
    intro: "Lagre ei reise som favoritt for å sjå neste avgang her." => "Hifadhi safari kwenye vipendwa ili uone hapa muda wa safari inayofuata.", sheng: "Save route yako hapa uone ya next inatoka saa ngapi.";
    search_trip: "Søk etter ei reise" => "Tafuta safari", sheng: "Cheki route";
    add_favourite: "+ Ny favoritt" => "+ Ongeza kipendwa", sheng: "+ Save route";
    search_another: "Søk etter ei anna reise" => "Tafuta safari nyingine", sheng: "Cheki route ingine";
    open_trip: "Finn reise" => "Tafuta safari", sheng: "Cheki route";
    remove: "Fjern" => "Ondoa", sheng: "Toa";
    new_favourite: "Ny favoritt" => "Kipendwa kipya", sheng: "Save route mpya";
    name: "Namn" => "Jina";
    work_example: "F.eks. 'Til jobb'" => "Mfano ‘Kwenda kazini’", sheng: "Kama «Waks»";
    icon: "Ikon" => "Aikoni", sheng: "Icon";
    edit_favourite: "Rediger favoritt" => "Hariri kipendwa", sheng: "Edit route";
    coming_soon: "Kjem snart …" => "Inakuja hivi karibuni …", sheng: "Inakam …";
    choose_icon: "Vel ikon" => "Chagua aikoni", sheng: "Chagua icon";
    work: "Jobb" => "Kazi", sheng: "Waks";
    house: "Heim" => "Nyumbani", sheng: "Keja";
    friday_beer: "Fredagspils" => "Bia ya Ijumaa", sheng: "Pint ya Friday";
    friends: "Vener" => "Marafiki", sheng: "Mbogi";
    stroll: "Gåtur" => "Matembezi", sheng: "Kutembea";
    party: "Fest" => "Sherehe";
    shopping: "Handel" => "Ununuzi", sheng: "Shopping";
    training: "Trening" => "Mazoezi", sheng: "Gym";
    hotel_hint: "Til dømes «Til hotellet»" => "Mfano «Kwenda hotelini»", sheng: "Kama «Kurudi hotelini»";
    work_hint: "Til dømes «Til jobb»" => "Mfano «Kwenda kazini»", sheng: "Kama «Waks»";
    bus_prefix: "Buss · " => "Basi · ", sheng: "Bus · ";

    // Search
    same_area: "Vel eit reisemål i same reiseområde." => "Chagua unakoenda katika eneo hilo hilo.", sheng: "Chagua place iko kwa hii area pia.";
    departures: "Avgangar" => "Safari", sheng: "Trips";
    from: "Frå" => "Kutoka";
    to: "Til" => "Kwenda", sheng: "Hadi";
    reverse: "Snu reisa" => "Geuza safari", sheng: "Geuza route";
    departures_from: "Sjå avgangar frå " => "Angalia safari kutoka ", sheng: "Cheki trips za ";
    live_from: "Sjå sanntid frå " => "Angalia taarifa za moja kwa moja kutoka ", sheng: "Cheki live kwa ";
    athens_hint: "Lokal tid i Aten · Søk med greske eller latinske bokstavar" => "Saa za Athens · Tafuta kwa herufi za Kigiriki au Kilatini", sheng: "Time ya Athens · Tumia herufi za Kigiriki au Kilatini";
    london_hint: "London-tid · TfL reknar ut bytetida" => "Saa za London · TfL hukokotoa muda wa kubadili usafiri", sheng: "Time ya London · TfL inahesabu time ya kuchange";
    show_departures: "Vis avgangar" => "Onyesha safari", sheng: "Nishow route";
    edit_search: "Endre søk" => "Badili utafutaji", sheng: "Badili search";
    here: "Her eg er" => "Nilipo sasa", sheng: "Niko hapa";
    london_bus: "Berre buss · London-tid · Trykk på eit stopp for sanntid" => "Mabasi tu · Saa za London · Gusa kituo kwa taarifa za moja kwa moja", sheng: "Bus tu · Time ya London · Tap stage ucheki live";
    london_live: "London-tid · Trykk på eit stopp for sanntid" => "Saa za London · Gusa kituo kwa taarifa za moja kwa moja", sheng: "Time ya London · Tap stage ucheki live";
    athens_bus: "Berre buss · Aten-tid" => "Mabasi tu · Saa za Athens", sheng: "Bus tu · Time ya Athens";
    athens_times: "Aten-tid · Rettleiande tider for metro og trikk. Sjekk siste avgang hos STASY." => "Saa za Athens · Nyakati za metro na tramu ni za makadirio. Angalia safari ya mwisho kwenye STASY.", sheng: "Time ya Athens · Time za metro na tram ni makadirio. Cheki trip ya mwisho kwa STASY.";
    from_time: "Frå %d.%m. kl. %H:%M" => "Kuanzia %d/%m %H:%M";
    next_departures: "Neste avgangar" => "Safari zinazofuata", sheng: "Trips za next";
    refresh_location: "Oppdater posisjon" => "Sasisha mahali nilipo", sheng: "Cheki location tena";
    past: "Tidlegare avgangar med dei meldingane som er tilgjengelege no." => "Safari zilizopita pamoja na taarifa zinazopatikana sasa.", sheng: "Trips zilizopita na updates za saa hii.";
    locating: "Finn posisjonen din …" => "Inatafuta mahali ulipo …", sheng: "Tunacheki uko wapi …";
    loading_departures: "Hentar avgangar …" => "Inatafuta safari …", sheng: "Tunacheki trips …";
    min_transfer: "Minste bytetid" => "Muda wa kubadili usafiri (angalau)", sheng: "Time ya kuchange (minimum)";
    london_input: "Stopp, adresse eller postnummer …" => "Kituo, anwani, msimbo wa posta", sheng: "Stage, address ama postcode";
    norway_input: "Stopp, adresse eller stad …" => "Kituo, anwani au mahali", sheng: "Stage, address ama place";
    athens_input: "Søk etter stoppestad …" => "Tafuta kituo …", sheng: "Tafuta stage …";
    stop_error: "Klarte ikkje hente stopp. Prøv igjen." => "Imeshindikana kupata vituo. Jaribu tena.", sheng: "Hatujapata stage. Jaribu tena.";
    trolley: "Trolleybuss" => "Basi la umeme", sheng: "Trolleybus";
    address_search: "Søk på adresse" => "Tafuta kwa anwani", sheng: "Tafuta na address";
    postcode: "Postnummer" => "Msimbo wa posta", sheng: "Postcode";
    bus: "Buss" => "Basi", sheng: "Bus";
    train: "Tog" => "Treni", sheng: "Train";
    tram: "Trikk" => "Tramu", sheng: "Tram";
    boat: "Båt" => "Boti", sheng: "Boat";
    near_address: "Finn stopp ved adressa" => "Tafuta vituo karibu na anwani", sheng: "Cheki stage karibu na hii address";
    address_or_place: "Søk etter adresse eller stad" => "Tafuta anwani au mahali", sheng: "Tafuta address ama place";

    // Places
    location_missing: "Fann ikkje posisjonen i dette området. Prøv med stadnamn." => "Mahali ulipo hapakupatikana katika eneo hili. Jaribu jina la mahali.", sheng: "Hatujapata location yako kwa hii area. Jaribu jina la place.";
    places: "Adresser og stader" => "Anwani na maeneo", sheng: "Address na place";
    near_first: "Prioriterer nærområdet" => "Maeneo ya karibu kwanza", sheng: "Za karibu kwanza";
    other_results: "Andre treff" => "Matokeo mengine", sheng: "Zingine";
    nearby: "Nær meg" => "Karibu nami", sheng: "Karibu na mimi";
    close_places: "Lukk adressesøk" => "Funga utafutaji wa anwani", sheng: "Funga search ya address";
    use_place: "Bruk staden og finn beste stopp for reisa" => "Tumia mahali hapa kutafuta kituo kinachofaa zaidi kwa safari", sheng: "Chagua hapa tukutafutie stage poa ya hii route";
    finding_stops: "Finn stopp i nærleiken …" => "Inatafuta vituo vya karibu …", sheng: "Tunacheki stage za karibu …";
    use_place_anyway: "Klarte ikkje hente stopp. Du kan framleis bruke staden." => "Imeshindikana kupata vituo. Bado unaweza kutumia mahali hapa.", sheng: "Hatujapata stage. Unaweza kutumia hii place tu.";
    no_stops: "Ingen stopp like ved. Vel staden for å søkje vidare." => "Hakuna vituo karibu. Chagua mahali hapa ili uendelee kutafuta.", sheng: "Hakuna stage karibu. Chagua hii place tuendelee kutafuta.";
    pick_stop: "Eller vel eit stopp · luftlinje" => "Au chagua kituo · umbali wa moja kwa moja", sheng: "Ama chagua stage · umbali direct";
    finding_places: "Leitar etter adresser og stader …" => "Inatafuta anwani na maeneo …", sheng: "Tunatafuta address na place …";
    no_response: "Fekk ikkje svar. Prøv igjen" => "Hakuna jibu. Jaribu tena";
    no_places: "Ingen treff. Prøv fullt gatenamn, postnummer eller stadnamn." => "Hakuna matokeo. Jaribu jina kamili la mtaa, msimbo wa posta au jina la mahali.", sheng: "Hatujapata hiyo place. Jaribu jina la street, postcode ama jina la mtaa.";

    // Time
    when: "Når" => "Wakati", sheng: "Unaishia saa ngapi?";
    now_chip: "⏱️ No" => "⏱️ Sasa", sheng: "⏱️ Saa hii";
    morning: "Morgon" => "Asubuhi";
    mid_morning: "Formiddag" => "Kabla ya adhuhuri", sheng: "Kabla ya lunch";
    lunch: "Lunsj" => "Mchana", sheng: "Lunch";
    afternoon: "Ettermiddag" => "Alasiri", sheng: "After lunch";
    after_work: "Frå jobb" => "Kutoka kazini", sheng: "Kutoka waks";
    evening: "Kveld" => "Jioni";
    departure_time: "Avgangstid" => "Muda wa kuondoka", sheng: "Time ya kutoka";
    use_now: "Bruk noverande tid" => "Tumia muda wa sasa", sheng: "Tumia saa hii";
    now: "No" => "Sasa", sheng: "Saa hii";
    tomorrow: "I morgon" => "Kesho";
    date: "%d.%m." => "%d/%m";
    full_date: "%d.%m.%Y" => "%d/%m/%Y";

    // Search errors
    location_error: "Fann ikkje posisjonen din. Vel eit stopp." => "Mahali ulipo hapakupatikana. Chagua kituo.", sheng: "Hatujapata location yako. Chagua stage.";
    location_retry: "Fann ikkje posisjonen din. Prøv igjen." => "Mahali ulipo hapakupatikana. Jaribu tena.", sheng: "Hatujapata location yako. Jaribu tena.";
    stop_area_error: "Vel to stopp i same reiseområde." => "Chagua vituo viwili katika eneo moja.", sheng: "Chagua stage mbili za area moja.";
    start_error: "Klarte ikkje starte søket" => "Imeshindikana kuanza kutafuta", sheng: "Search haijaanza. Jaribu tena.";
    invalid_search: "Ugyldig søk" => "Utafutaji si sahihi", sheng: "Cheki search yako tena";
    planner_error: "Ingen kontakt med reiseplanleggjaren. Prøv igjen." => "Imeshindikana kuwasiliana na huduma ya kupanga safari. Jaribu tena.", sheng: "Hatujaweza kuconnect na service ya kuplan route. Jaribu tena.";
    invalid_response: "Ugyldig svar" => "Jibu si sahihi", sheng: "Kuna shida na data ya trip";
    athens_expired: "Tilgangen til Aten er utløpt. Gå til framsida og logg inn på nytt." => "Muda wa ruhusa ya Athens umeisha. Rudi mwanzo na uingie tena.", sheng: "Access ya Athens imeisha. Rudi home uingie tena.";
    departure_error: "Klarte ikkje hente avgangar. Prøv igjen." => "Imeshindikana kupata safari. Jaribu tena.", sheng: "Hatujapata trips. Jaribu tena.";
    no_data: "Ingen reisedata. Prøv igjen." => "Hakuna taarifa za safari. Jaribu tena.", sheng: "Hakuna data ya hii trip. Jaribu tena.";
    read_error: "Klarte ikkje lese avgangane." => "Imeshindikana kusoma taarifa za safari.", sheng: "Data ya trips haisomeki.";
    no_address_trip: "Fann inga reise til eller frå adressa. Prøv eit stopp i nærleiken." => "Hakuna safari kwenda au kutoka kwenye anwani hii. Jaribu kituo cha karibu.", sheng: "Hatujapata route ya hii address. Jaribu stage ya karibu.";

    // Results, disruptions and timeline
    foot: "Til fots" => "Kwa miguu";
    one_change: "1 byte" => "Badiliko 1", sheng: "1 change";
    direct: "Direkte" => "Moja kwa moja", sheng: "Direct";
    cancelled: "Innstilt" => "Imefutwa", sheng: "Cancelled";
    advisory: "Sjå avvik" => "Angalia mabadiliko", sheng: "Cheki updates";
    scheduled: "Rutetid" => "Ratiba", sheng: "Timetable";
    under_minute: "under 1 min" => "chini ya dakika 1";
    one_less: "eitt byte færre" => "punguza badiliko moja", sheng: "unaepuka change moja";
    stale: "Søket er over ein time gammalt. Trykk på «Oppdater» for å hente nye avgangar." => "Ulitafuta zaidi ya saa moja iliyopita. Gusa «Onyesha upya» kupata safari mpya.", sheng: "Hii search imepita saa moja. Tap «Refresh» ucheki trips za sasa.";
    no_trips: "Ingen reiser funne. Prøv ei anna tid." => "Hakuna safari zilizopatikana. Jaribu wakati mwingine.", sheng: "Hatujapata trip. Jaribu time ingine.";
    walk: "Gange" => "Kwa miguu";
    passed: "Tid passert" => "Muda umepita", sheng: "Time imepita";
    open_trip_detail: "Vis heile reisa" => "Onyesha safari nzima", sheng: "Cheki trip yote";
    map_gesture: "Bruk to fingrar på kartet" => "Tumia vidole viwili kwenye ramani", sheng: "Tumia vidole viwili kwa map";
    full_trip: "Heile reisa" => "Safari nzima", sheng: "Trip yote";
    show_plan: "Vis reiseplan" => "Onyesha mpango wa safari", sheng: "Onyesha plan ya trip";
    hide_plan: "Skjul reiseplan" => "Ficha mpango wa safari", sheng: "Ficha plan ya trip";
    route_map: "Rutekart" => "Ramani ya safari", sheng: "Map ya route";
    walk_to: "Gå til " => "Tembea hadi ";
    stops: "Haldeplassar" => "Vituo", sheng: "Stage";
    arriving: "Kjem" => "Inawasili", sheng: "Inafika";
    as_scheduled: "Etter ruta" => "Kulingana na ratiba", sheng: "Kwa timetable";
    departure: "Avgang" => "Kuondoka", sheng: "Inatoka";
    cancel_suffix: " · Innstilt" => " · Imefutwa", sheng: " · Cancelled";
    cancel_lower: "innstilt" => "imefutwa", sheng: "cancelled";
    disruption: "avvik" => "mabadiliko", sheng: "kuna change";
    late_bus: "Forseinka buss på veg inn" => "Basi lililochelewa linakaribia", sheng: "Bus ilichelewa, iko karibu";
    roadwork: "Vegarbeid nær ruta" => "Matengenezo ya barabara karibu na njia", sheng: "Kuna kazi kwa barabara karibu na route";
    nearby_alert: "Trafikkmelding nær ruta" => "Taarifa ya trafiki karibu na njia", sheng: "Update ya traffic karibu na route";
    realtime: "Sanntid" => "Taarifa za sasa", sheng: "Live";
    already_passed: "Passert" => "Imepita";
    tfl_alert: "TfL melder avvik på denne strekninga." => "TfL imeripoti mabadiliko kwenye njia hii.", sheng: "TfL wamesema kuna shida kwa hii route.";

    // Transit explorer
    pick_departure: "Vel ei tid for å sjå den enkelte bussen med sanntid." => "Chagua muda kuona taarifa za moja kwa moja za basi husika.", sheng: "Chagua time ucheki hiyo bus live.";
    line_map: "Linjekart" => "Ramani ya njia", sheng: "Map ya line";
    no_runs: "Ingen turar på denne rutedagen." => "Hakuna safari siku hii.", sheng: "Hakuna trip hiyo siku.";
    direction: "Retning og trasé" => "Mwelekeo na njia", sheng: "Direction na route";
    delayed_update: "Oppdatering forseinka. Viser siste melding." => "Taarifa mpya zimechelewa. Inaonyesha taarifa ya mwisho.", sheng: "Update imechelewa. Hii ndiyo update ya mwisho tulipata.";
    athens_trip_stops: "Stopp på turen · Aten-tid" => "Vituo vya safari · Saa za Athens", sheng: "Stage za trip · Time ya Athens";
    athens_next: "Neste passeringar · Aten-tid" => "Safari zinazofuata · Saa za Athens", sheng: "Trips za next · Time ya Athens";
    london_next: "Neste melde stopp · London-tid" => "Vituo vinavyofuata · Saa za London", sheng: "Stage za next · Time ya London";
    london_eta: "Venta framkomst · Neste 15 minutt · London-tid" => "Makadirio ya kuwasili · Dakika 15 zijazo · Saa za London", sheng: "Time ya kufika · Dakika 15 zijazo · Time ya London";
    tfl_times: "Tidene frå TfL sprikjer. Stoppa er viste i linjerekkjefølgje." => "Nyakati za TfL hazilingani. Vituo vinaonyeshwa kwa mpangilio wa njia.", sheng: "Time za TfL hazimatch. Tumepanga stage kulingana na route.";
    some_platforms: "Viser eit utval av plattformene på denne stasjonen." => "Baadhi tu ya majukwaa ya kituo hiki yanaonyeshwa.", sheng: "Hizi ni baadhi ya platform za hii station.";
    estimated_bus: "Omtrentleg bussposisjon" => "Makadirio ya mahali basi lilipo", sheng: "Estimate ya location ya bus";
    estimated_tfl: "Omtrentleg posisjon frå TfL-prognosar · utan GPS" => "Makadirio ya eneo kulingana na utabiri wa TfL · bila GPS", sheng: "Estimate ya location kutoka kwa utabiri wa TfL · bila GPS";
    no_departures: "Ingen avgangar her no." => "Hakuna safari zinazoondoka hapa sasa.", sheng: "Hakuna trip inatoka hapa saa hii.";
    no_live_tfl: "TfL har ingen komande sanntidsmeldingar her no." => "TfL haina taarifa za moja kwa moja za safari zijazo hapa kwa sasa.", sheng: "TfL hawana live updates za hapa saa hii.";
    tap_departures: "Trykk på eit stopp for avgangar" => "Gusa kituo kuona safari zinazoondoka", sheng: "Tap stage ucheki trips";
    tap_live: "Vanleg trasé · Trykk på eit stopp for sanntid" => "Njia ya kawaida · Gusa kituo kwa taarifa za moja kwa moja", sheng: "Route ya kawaida · Tap stage ucheki live";
    athens_line: "Linje i Aten" => "Njia ya Athens", sheng: "Line ya Athens";
    athens_run: "Tur i Aten" => "Safari ya Athens", sheng: "Trip ya Athens";
    london_line: "Linje i London" => "Njia ya London", sheng: "Line ya London";
    london_live_title: "Sanntid i London" => "Taarifa za moja kwa moja za London", sheng: "London live";
    direction_marker: " · mot " => " · kuelekea ", sheng: " · inaenda ";
    stop: "Haldeplass" => "Kituo", sheng: "Stage";
    bus_departure: "Bussavgang" => "Safari ya basi", sheng: "Trip ya bus";
    bus_line: "Busslinje" => "Njia ya basi", sheng: "Line ya bus";
    route_error: "Fann ikkje rutedata. " => "Taarifa za njia hazikupatikana. ", sheng: "Hatujapata data ya route. ";
    loading_route: "Hentar rutedata …" => "Inapakia taarifa za njia …", sheng: "Tunacheki route …";
    arrived: "Kom" => "Imewasili", sheng: "Imefika";
    departed: "Gjekk" => "Imeondoka", sheng: "Imetoka";
    estimate: "Estimat" => "Makadirio", sheng: "Estimate";
    at_stop: "På haldeplassen" => "Kituoni", sheng: "Iko stage";
    expected: "Venta" => "Inatarajiwa";
    terminus: "Endestopp" => "Kituo cha mwisho", sheng: "Stage ya mwisho";
    alight_only: "berre avstiging" => "kushuka tu";
    slow_update: "Oppdatering forseinka" => "Taarifa zimechelewa", sheng: "Update imechelewa";
    previous_five: "Siste 5 minutt" => "Dakika 5 zilizopita";
    next_fifteen: "Neste 15 minutt" => "Dakika 15 zijazo";
    no_buses: "Ingen bussar melde i dette tidsrommet." => "Hakuna mabasi yaliyoripotiwa kwa muda huu.", sheng: "Hakuna bus imeripotiwa hii time.";
    too_many: "Svært mange bussar. Lista kan vere ufullstendig." => "Kuna mabasi mengi sana. Huenda orodha haijakamilika.", sheng: "Kuna bus mob. Zingine zinaweza kukosa kwa list.";

    // Profile
    synced: "Profil · synkronisert" => "Wasifu · umeoanishwa", sheng: "Profile · sync iko sawa";
    syncing: "Profil · synkroniserer …" => "Wasifu · unaoanishwa …", sheng: "Profile · inasync …";
    conflict: "Profil · sjå endringar" => "Wasifu · angalia mabadiliko", sheng: "Profile · cheki changes";
    check_sync: "Profil · sjekk synkronisering" => "Wasifu · kagua uoanishaji", sheng: "Profile · cheki sync";
    reauth: "Profil · logg inn på nytt" => "Wasifu · ingia tena", sheng: "Profile · ingia tena";
    profile: "Profil og synkronisering" => "Wasifu na uoanishaji", sheng: "Profile na sync";
    bring_favourites: "Ta med favorittane dine" => "Beba vipendwa vyako", sheng: "Beba route zako";
    loading_profile: "Hentar profil …" => "Inapakia wasifu …", sheng: "Inaload profile …";
    sync_intro: "Med Authentik kan du synkronisere favorittar og innstillingar mellom einingar. Du kan framleis bruke Kyss utan konto." => "Kupitia Authentik unaweza kuoanisha vipendwa na mipangilio kwenye vifaa vyako. Bado unaweza kutumia Kyss bila akaunti.", sheng: "Ukiingia na Authentik unaweza kusync route na settings zako kwa vifaa vyako. Unaweza tumia Kyss bila account pia.";
    merge_info: "Du har ein lagra profil. Ved samanslåing tek vi med favorittane her og brukar innstillingane frå profilen." => "Una wasifu uliohifadhiwa. Ukiunganisha, tutaongeza vipendwa vya hapa na kutumia mipangilio ya wasifu.", sheng: "Uko na profile tayari. Ukiunganisha, tutaongeza route za hapa na kutumia settings za profile.";
    sync_info: "Slå på synk for å lagre favorittar og innstillingar i profilen din." => "Washa uoanishaji ili kuhifadhi vipendwa na mipangilio katika wasifu wako.", sheng: "Washa sync usave route na settings kwa profile yako.";
    conflict_info: "Det er endringar på fleire einingar. Slå saman for å behalde favorittane frå begge." => "Kuna mabadiliko kwenye vifaa kadhaa. Unganisha ili kubaki na vipendwa vya vifaa vyote.", sheng: "Kuna changes kwa vifaa tofauti. Unganisha ubaki na route za zote.";
    profile_error: "Fekk ikkje kontakt med profilen. Favorittane er framleis på denne eininga." => "Imeshindikana kufikia wasifu. Vipendwa bado vipo kwenye kifaa hiki.", sheng: "Hatujapata profile. Route zako bado ziko kwa hii device.";
    profile_limit: "Profilen er for stor eller inneheld reisemål kontoen ikkje har tilgang til." => "Wasifu ni mkubwa mno au una maeneo ambayo akaunti yako haina ruhusa ya kutumia.", sheng: "Profile ni kubwa sana ama kuna place huna access ya kutumia.";
    storage_error: "Nettlesaren kunne ikkje lagre synkroniseringsvalet." => "Kivinjari hakikuweza kuhifadhi chaguo la uoanishaji.", sheng: "Browser haikuweza kusave chaguo la sync.";
    synced_info: "Favorittar og innstillingar er synkroniserte." => "Vipendwa na mipangilio vimeoanishwa.", sheng: "Route na settings zako ziko in sync.";
    deleted_info: "Profilen er sletta frå tenaren. Favorittane er framleis på denne eininga." => "Wasifu umefutwa kwenye seva. Vipendwa bado vipo kwenye kifaa hiki.";
    privacy: "Posisjon og søkjehistorikk blir ikkje synkroniserte. Favorittane blir verande på eininga når du loggar ut." => "Mahali ulipo na historia ya utafutaji havioanishwi. Vipendwa vitabaki kwenye kifaa ukiondoka kwenye akaunti.";
    merge: "Slå saman og synkroniser" => "Unganisha na uoanishe", sheng: "Unganisha na usync";
    enable_sync: "Slå på synkronisering" => "Washa uoanishaji", sheng: "Washa sync";
    use_remote_confirm: "Erstatte favorittar og innstillingar på denne eininga med profilen frå tenaren?" => "Ubadilishe vipendwa na mipangilio ya kifaa hiki kwa wasifu kutoka kwenye seva?";
    use_remote: "Bruk berre den lagra profilen" => "Tumia wasifu uliohifadhiwa tu", sheng: "Tumia profile iliyohifadhiwa pekee";
    refresh_profile: "Oppdater profil" => "Sasisha wasifu", sheng: "Refresh profile";
    stop_sync: "Stopp synk på denne eininga" => "Sitisha uoanishaji kwenye kifaa hiki", sheng: "Zima sync kwa hii device";
    delete_profile: "Slett profil frå tenaren" => "Futa wasifu kwenye seva";
    delete_confirm: "Slette den felles Kyss-profilen? Lokale kopiar og Authentik-kontoen blir verande." => "Ufute wasifu wa Kyss unaotumiwa kwenye vifaa vyako? Nakala kwenye vifaa na akaunti ya Authentik zitabaki.";
    delete_yes: "Ja, slett frå tenaren" => "Ndiyo, futa kwenye seva";
}

formatted! {
    clock(day, time): "{day} kl. {time}" => "{day} {time}";
    share_favourite(provider): "Når du opnar favoritten, deler Kyss posisjonen din med {provider} éin gong." => "Ukifungua kipendwa hiki, Kyss itatuma mahali ulipo kwa {provider} mara moja.";
    share_search(provider): "Når du søkjer, deler Kyss posisjonen din med {provider} éin gong." => "Ukitafuta safari, Kyss itatuma mahali ulipo kwa {provider} mara moja.";
    empty_favourites(area): "Du har ingen favorittar i {area} enno." => "Bado huna vipendwa katika eneo la {area}.", sheng: "Bado hujasave route za {area}.";
    move_up(name): "Flytt {name} opp" => "Sogeza {name} juu", sheng: "Pandisha {name}";
    move_down(name): "Flytt {name} ned" => "Sogeza {name} chini", sheng: "Shusha {name}";
    remove_favourite(name): "Fjern {name} frå favorittane" => "Ondoa {name} kwenye vipendwa", sheng: "Toa {name} kwa route zangu";
    update_favourite(name): "Oppdater «{name}»" => "Sasisha «{name}»", sheng: "Update «{name}»";
    profile_name(name): "Profil · {name}" => "Wasifu · {name}", sheng: "Profile · {name}";
    outside(area): "Posisjonen er utanfor {area}. Endre reiseområde eller vel eit stopp." => "Uko nje ya eneo la {area}. Badili eneo la safari au chagua kituo.", sheng: "Uko nje ya {area}. Badili area ama chagua stage.";
    minutes(m): "{m} min" => "dakika {m}", sheng: "{m} min";
    hours(h): "{h} t" => "saa {h}", sheng: "{h} hr";
    duration(h, m): "{h} t {m} min" => "saa {h} na dakika {m}", sheng: "{h} hr {m} min";
    changes(n): "{n} byte" => "Mabadiliko {n}", sheng: "{n} changes";
    planned_time(t): "Planlagt {t}" => "Ratiba {t}", sheng: "Timetable {t}";
    in_minutes(minutes): "Om {minutes} min" => "Baada ya dakika {minutes}", sheng: "Bado {minutes} min";
    in_time(time): "Om {time}" => "Baada ya {time}", sheng: "Bado {time}";
    short_transfer(place): "{place} · for kort bytetid" => "{place} · muda hautoshi kubadili usafiri", sheng: "{place} · time ya kuchange haitoshi";
    quick_transfer(place): "{place} · under 1 min bytetid" => "{place} · chini ya dakika 1 kubadili usafiri", sheng: "{place} · chini ya dakika 1 ya kuchange";
    transfer_time(place, minutes): "{place} · {minutes} min bytetid" => "{place} · dakika {minutes} kubadili usafiri", sheng: "{place} · {minutes} min za kuchange";
    transfer_at(place): "Byte på {place}" => "Badili usafiri {place}", sheng: "Change kwa {place}";
    planned_work(body): "Planlagt arbeid · {body}" => "Kazi zilizopangwa · {body}";
    alert(time): "Trafikkmelding{time}" => "Taarifa ya trafiki{time}", sheng: "Update ya traffic{time}";
    reported(time): " · meldt {time}" => " · iliripotiwa {time}", sheng: " · ilitoka {time}";
    fewer(changes): "{changes} færre byte" => "punguza mabadiliko {changes}", sheng: "unaepuka changes {changes}";
    tradeoff(saved, delay): "Tilrådd · {saved} · fram {delay} seinare" => "Pendekezo · {saved} · utafika {delay} baadaye", sheng: "Hii ni poa · {saved} · utafika {delay} baadaye";
    view_line(line): "Vis linje {line}" => "Onyesha njia {line}", sheng: "Cheki line {line}";
    line_time(line, time): "{line} kl. {time}" => "{line} {time}";
    last_walk(time): " · gå\u{a0}{time}" => " · tembea\u{a0}{time}";
    first_walk(time): "Gå {time} til " => "Tembea kwa {time} hadi ", sheng: "Tembea {time} hadi ";
    towards(s): "Mot {s}" => "Kuelekea {s}", sheng: "Inaenda {s}";
    soon(label): "{label} om under 1 min" => "{label} baada ya chini ya dakika 1";
    eta(label, minutes): "{label} om {minutes} min" => "{label} baada ya dakika {minutes}", sheng: "{label} in {minutes} min";
    on_map(name): "Vis {name} på kartet" => "Onyesha {name} kwenye ramani", sheng: "Cheki {name} kwa map";
    line_status(line, time, status): "Linje {line} kl. {time} · {status}" => "Njia {line} {time} · {status}", sheng: "Line {line} {time} · {status}";
    platform_suffix(p): " · plattform {p}" => " · jukwaa {p}", sheng: " · platform {p}";
    other_bus(time, line, headsign, stop): "{time} · Buss {line} {headsign}{stop}" => "{time} · Basi {line} {headsign}{stop}", sheng: "{time} · Bus {line} {headsign}{stop}";
    due(planned, arrival): "Planlagt {planned} · framme {arrival}" => "Ratiba {planned} · kuwasili {arrival}", sheng: "Timetable {planned} · inafika {arrival}";
    every(gap): "Kvart {gap}. minutt" => "Kila dakika {gap}", sheng: "Kila {gap} min";
    schedule(stop, day): "Rutetider frå {stop} · {day}" => "Ratiba kutoka {stop} · {day}", sheng: "Timetable ya {stop} · {day}";
    via(from, to, stop): "{from} → {to} via {stop}" => "{from} → {to} kupitia {stop}";
    variant(from, to, index): "{from} → {to} · variant {index}" => "{from} → {to} · njia mbadala {index}", sheng: "{from} → {to} · option {index}";
    line_stops(from, to, count): "{from} → {to} · {count} stopp" => "{from} → {to} · vituo {count}", sheng: "{from} → {to} · {count} stages";
    stop_number(s): "Stopp {s}" => "Kituo {s}", sheng: "Stage {s}";
    line_details(code): "Sjå rute og avgangar for linje {code}" => "Angalia ramani na ratiba ya njia {code}", sheng: "Cheki route na timetable ya line {code}";
    planned_label(time): "planlagt {time}" => "ratiba {time}", sheng: "timetable {time}";
    platform(p): "plattform {p}" => "jukwaa {p}", sheng: "platform {p}";
    arrives(details, time): "{details} · kjem {time}" => "{details} · inawasili {time}", sheng: "{details} · inafika {time}";
    updated(h, m, s): "Oppdatert kl. {h:02}:{m:02}:{s:02}" => "Imesasishwa {h:02}:{m:02}:{s:02}", sheng: "Update ya {h:02}:{m:02}:{s:02}";
    stop_count(n): "{n} stopp" => "Vituo {n}", sheng: "{n} stages";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journey::{Connection, duration as trip_duration};

    #[test]
    fn preference_is_independent_of_the_travel_area() {
        use Language::*;
        assert_eq!(preferred(None, None, Some("sw-KE")), Kiswahili);
        assert_eq!(preferred(Some("sheng"), Some("nn"), None), Sheng);
        assert_eq!(preferred(None, Some(Sheng.code()), Some("sw")), Sheng);
        assert_eq!(preferred(Some("sw"), Some(Sheng.code()), None), Kiswahili);
        assert_eq!(Language::parse("SW-ke-X-SHENG"), Some(Sheng));
        assert_eq!(preferred(None, Some("nn"), Some("sw-TZ")), Nynorsk);
        assert_eq!(preferred(Some("sw"), Some("nn"), None), Kiswahili);
        assert_eq!(preferred(Some("nn"), Some("sw"), None), Nynorsk);
        assert_eq!(preferred(Some("xx"), Some("sw"), None), Kiswahili);
        assert_eq!(preferred(None, None, Some("sv-SE")), Nynorsk);
        assert_eq!(preferred(None, None, None), Nynorsk);
    }

    #[test]
    fn sheng_changes_the_register_but_keeps_trip_data_and_consent_intact() {
        let previous = ACTIVE.replace(Language::Kiswahili);
        let consent = share_search("TfL");
        let privacy_note = privacy();
        let deletion = delete_confirm();
        ACTIVE.set(Language::Sheng);
        assert_eq!(find_trip(), "Leo tunaishia wapi?");
        assert_eq!(stop_name("Her eg er"), "Niko hapa");
        assert_eq!(
            stop_name("Fulham · mot Victoria"),
            "Fulham · inaenda Victoria"
        );
        assert_eq!(update_favourite("Til hotellet"), "Update «Til hotellet»");
        assert_eq!(Connection::Changes(1).label(), "1 change");
        assert_eq!(Connection::Changes(2).label(), "2 changes");
        assert_eq!(stop_count(19), "19 stages");
        assert_eq!(stop_number("19"), "Stage 19");
        assert_eq!(trip_duration(3900), "1 hr 5 min");
        assert_eq!(transfer_time("Victoria", 5), "Victoria · 5 min za kuchange");
        assert_eq!(clock(friday(), "00:10"), "Ijumaa 00:10");
        assert_eq!(share_search("TfL"), consent);
        assert_eq!(privacy(), privacy_note);
        assert_eq!(delete_confirm(), deletion);
        ACTIVE.set(previous);
    }

    #[test]
    fn travel_labels_and_data_stay_distinct() {
        let previous = ACTIVE.replace(Language::Kiswahili);
        assert_eq!(clock(friday(), "00:10"), "Ijumaa 00:10");
        assert_eq!(updated(6, 4, 1), "Imesasishwa 06:04:01");
        assert_eq!(trip_duration(3900), "saa 1 na dakika 5");
        assert_eq!(Connection::Changes(1).label(), "Badiliko 1");
        assert_eq!(Connection::Changes(2).label(), "Mabadiliko 2");
        assert_eq!(stop_name("Her eg er"), "Nilipo sasa");
        assert_eq!(stop_name("Stad · mot Victoria"), "Stad · kuelekea Victoria");
        assert_eq!(stop_name("Søre Straume"), "Søre Straume");
        assert_eq!(notice("Road closed".into()), "Road closed");
        assert_eq!(
            notice("Planlagt arbeid · Road closed".into()),
            "Kazi zilizopangwa · Road closed"
        );
        assert_eq!(athens_status("Rutetid"), "Ratiba");
        assert_eq!(athens_status("Passert"), "Imepita");
        assert_eq!(update_favourite("Til jobb"), "Sasisha «Til jobb»");
        ACTIVE.set(previous);
        assert_eq!(Connection::Changes(1).label(), "1 byte");
        assert_eq!(stop_name("Stad · mot Victoria"), "Stad · mot Victoria");
    }
}
