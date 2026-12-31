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
    KiswahiliKenya,
}

impl Language {
    fn parse(tag: &str) -> Option<Self> {
        // Honor links and preferences shared before the Kenyan locale
        // replaced the old slang option. Only emit the standard language tag.
        if tag.eq_ignore_ascii_case("sheng") {
            return Some(Self::KiswahiliKenya);
        }
        let mut subtags = tag.split('-');
        match subtags.next()?.to_ascii_lowercase().as_str() {
            "nn" => Some(Self::Nynorsk),
            "sw" => {
                let region = match subtags.next() {
                    Some(script) if script.len() == 4 => subtags.next(),
                    region => region,
                };
                if region.is_some_and(|r| r.eq_ignore_ascii_case("KE")) {
                    Some(Self::KiswahiliKenya)
                } else {
                    Some(Self::Kiswahili)
                }
            }
            _ => None,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Nynorsk => "nn",
            Self::Kiswahili => "sw",
            Self::KiswahiliKenya => "sw-KE",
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
    if matches!(current, Language::Kiswahili | Language::KiswahiliKenya)
        && let Ok(Some(manifest)) = document().query_selector("link[rel=manifest]")
    {
        let _ = manifest.set_attribute("href", "/public/manifest-sw.json");
    }
    // A saved legacy choice is migrated without making the browser's
    // default language a permanent preference. Preserve other URL data.
    let explicit = link.as_deref().and_then(Language::parse).is_some();
    let migrate = saved.as_deref().is_some_and(|tag| {
        Language::parse(tag) == Some(Language::KiswahiliKenya) && tag != current.code()
    });
    let stored =
        (explicit || migrate) && storage.is_some_and(|s| s.set_item(KEY, current.code()).is_ok());
    if explicit
        && stored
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
        (Language::KiswahiliKenya, "Kiswahili (Kenya)"),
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
    if matches!(ACTIVE.get(), Language::Kiswahili | Language::KiswahiliKenya) {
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

pub fn profile_hint() -> Option<&'static str> {
    match ACTIVE.get() {
        Language::Nynorsk => None,
        Language::Kiswahili | Language::KiswahiliKenya => {
            Some("Hifadhi safari na mipangilio yako ili uweze kuzitumia kwenye vifaa vingine.")
        }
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

// Kenyan Kiswahili shares most terms with the general Swahili catalogue.
// Only give an override where the regional wording differs.
macro_rules! kenyan {
    ($sw:literal) => {
        $sw
    };
    ($sw:literal, $override:literal) => {
        $override
    };
}

// Use literal formats so rustc checks named arguments in every translation.
macro_rules! messages {
    ($($key:ident: $nn:literal => $sw:literal $(, ke: $local:literal)?;)*) => {$(
        pub fn $key() -> &'static str {
            match ACTIVE.get() {
                Language::Nynorsk => $nn,
                Language::Kiswahili => $sw,
                Language::KiswahiliKenya => kenyan!($sw $(, $local)?),
            }
        }
    )*};
}

macro_rules! formatted {
    ($($key:ident($($arg:ident),+): $nn:literal => $sw:literal $(, ke: $local:literal)?;)*) => {$(
        pub fn $key($($arg: impl Display),+) -> String {
            match ACTIVE.get() {
                Language::Nynorsk => format!($nn, $($arg = $arg),+),
                Language::Kiswahili => format!($sw, $($arg = $arg),+),
                Language::KiswahiliKenya => format!(kenyan!($sw $(, $local)?), $($arg = $arg),+),
            }
        }
    )*};
}

messages! {
    // Global
    page_title: "Kyss — Finn din neste reise" => "Kyss — Tafuta safari yako inayofuata", ke: "Kyss — Unasafiri kwenda wapi?";
    language: "Språk" => "Lugha";
    sunday: "Søndag" => "Jumapili";
    monday: "Måndag" => "Jumatatu";
    tuesday: "Tysdag" => "Jumanne";
    wednesday: "Onsdag" => "Jumatano";
    thursday: "Torsdag" => "Alhamisi";
    friday: "Fredag" => "Ijumaa";
    saturday: "Laurdag" => "Jumamosi";
    home_link: "Kyss – framsida" => "Kyss – mwanzo", ke: "Kyss – ukurasa wa mwanzo";
    not_found: "Fann ikkje sida" => "Ukurasa haukupatikana", ke: "Ukurasa huu haukupatikana";
    back: "Tilbake" => "Rudi";
    home: "Framsida" => "Mwanzo";
    close: "Lukk" => "Funga";
    refresh: "Oppdater" => "Onyesha upya", ke: "Sasisha";
    retry: "Prøv igjen" => "Jaribu tena";
    save: "Lagre" => "Hifadhi";
    cancel: "Avbryt" => "Ghairi";
    loading: "Hentar …" => "Inapakia …";
    no_matches: "Ingen treff" => "Hakuna matokeo", ke: "Hakuna kilichopatikana";

    // Regions and access
    norway: "Noreg" => "Norway", ke: "Norwe";
    athens: "Aten" => "Athens";
    area: "Reiseområde" => "Eneo la safari", ke: "Unasafiri wapi?";
    bus_only: "Berre buss" => "Mabasi tu";
    tfl_terms: "Vilkår for TfL-data" => "Masharti ya data ya TfL";
    checking: "Sjekkar tilgang …" => "Inakagua ruhusa …";
    athens_login: "Prøveversjonen av Aten krev innlogging med Authentik." => "Ili kujaribu huduma ya Athens, ingia kupitia Authentik.", ke: "Ingia kupitia Authentik ili ujaribu huduma ya Athens.";
    athens_denied: "Kontoen din har ikkje tilgang til Aten." => "Akaunti yako haina ruhusa ya kutumia huduma ya Athens.", ke: "Akaunti yako haina ruhusa ya kutumia huduma za Athens.";
    athens_closed: "Aten er ikkje opna for bruk enno." => "Huduma ya Athens bado haijafunguliwa.", ke: "Huduma za Athens bado hazijaanza.";
    athens_error: "Fekk ikkje sjekka tilgangen til Aten. Prøv igjen seinare." => "Imeshindikana kuangalia ruhusa ya kutumia huduma ya Athens. Jaribu tena baadaye.", ke: "Hatukuweza kuthibitisha ruhusa yako ya kutumia huduma ya Athens. Jaribu tena baadaye.";
    login: "Logg inn med Authentik" => "Ingia kupitia Authentik";
    logout: "Logg ut av Kyss" => "Ondoka kwenye Kyss";
    athens_credits: "Aten · Staseis, OASA og STASY" => "Athens · Staseis, OASA na STASY";
    athens_data: "Sanntid for buss når det finst. Metro og trikk følgjer rettleiande rutetider. Kartposisjonar merkte «Estimert» er rekna frå rutetabellen." => "Taarifa za moja kwa moja za mabasi huonyeshwa zikipatikana. Nyakati za metro na tramu ni za makadirio. Alama za «Makadirio» kwenye ramani hutegemea ratiba.", ke: "Tunaonyesha taarifa za wakati halisi za mabasi zinapopatikana. Nyakati za metro na tramu ni za kukadiria. Alama ya «Makadirio» kwenye ramani inaonyesha mahali gari linapotarajiwa kuwa kulingana na ratiba.";
    stasy_times: "Rutetider hos STASY" => "Ratiba za STASY";

    // Favourites
    find_trip: "Finn ei reise" => "Tafuta safari", ke: "Unasafiri kwenda wapi?";
    favourites: "Favorittar" => "Vipendwa", ke: "Safari zangu";
    done: "Ferdig" => "Nimemaliza", ke: "Tayari";
    edit: "Rediger" => "Hariri";
    intro: "Lagre ei reise som favoritt for å sjå neste avgang her." => "Hifadhi safari kwenye vipendwa ili uone hapa muda wa safari inayofuata.", ke: "Hifadhi safari unayopenda ili uone hapa wakati wa kuondoka kwa safari inayofuata.";
    search_trip: "Søk etter ei reise" => "Tafuta safari";
    add_favourite: "+ Ny favoritt" => "+ Ongeza kipendwa", ke: "+ Ongeza safari";
    search_another: "Søk etter ei anna reise" => "Tafuta safari nyingine";
    open_trip: "Finn reise" => "Tafuta safari", ke: "Angalia safari";
    remove: "Fjern" => "Ondoa";
    new_favourite: "Ny favoritt" => "Kipendwa kipya", ke: "Hifadhi safari";
    name: "Namn" => "Jina", ke: "Jina la safari";
    work_example: "F.eks. 'Til jobb'" => "Mfano ‘Kwenda kazini’", ke: "Kwa mfano «Kwenda kazini»";
    icon: "Ikon" => "Aikoni";
    edit_favourite: "Rediger favoritt" => "Hariri kipendwa", ke: "Hariri safari";
    coming_soon: "Kjem snart …" => "Inakuja hivi karibuni …";
    choose_icon: "Vel ikon" => "Chagua aikoni";
    work: "Jobb" => "Kazi", ke: "Kazini";
    house: "Heim" => "Nyumbani";
    friday_beer: "Fredagspils" => "Bia ya Ijumaa";
    friends: "Vener" => "Marafiki";
    stroll: "Gåtur" => "Matembezi";
    party: "Fest" => "Sherehe";
    shopping: "Handel" => "Ununuzi";
    training: "Trening" => "Mazoezi";
    hotel_hint: "Til dømes «Til hotellet»" => "Mfano «Kwenda hotelini»", ke: "Kwa mfano «Kurudi hotelini»";
    work_hint: "Til dømes «Til jobb»" => "Mfano «Kwenda kazini»", ke: "Kwa mfano «Kwenda kazini»";
    bus_prefix: "Buss · " => "Basi · ";

    // Search
    same_area: "Vel eit reisemål i same reiseområde." => "Chagua unakoenda katika eneo hilo hilo.", ke: "Chagua unakoenda katika eneo ulilochagua.";
    departures: "Avgangar" => "Safari";
    from: "Frå" => "Kutoka";
    to: "Til" => "Kwenda", ke: "Hadi";
    reverse: "Snu reisa" => "Geuza safari", ke: "Badilisha mwelekeo";
    departures_from: "Sjå avgangar frå " => "Angalia safari kutoka ";
    live_from: "Sjå sanntid frå " => "Angalia taarifa za moja kwa moja kutoka ", ke: "Taarifa za wakati halisi kutoka ";
    athens_hint: "Lokal tid i Aten · Søk med greske eller latinske bokstavar" => "Saa za Athens · Tafuta kwa herufi za Kigiriki au Kilatini", ke: "Saa za Athens · Tafuta ukitumia herufi za Kigiriki au Kilatini";
    london_hint: "London-tid · TfL reknar ut bytetida" => "Saa za London · TfL hukokotoa muda wa kubadili usafiri", ke: "Saa za London · TfL hukadiria muda wa kubadilisha usafiri";
    show_departures: "Vis avgangar" => "Onyesha safari";
    edit_search: "Endre søk" => "Badili utafutaji";
    here: "Her eg er" => "Nilipo sasa", ke: "Mahali nilipo";
    london_bus: "Berre buss · London-tid · Trykk på eit stopp for sanntid" => "Mabasi tu · Saa za London · Gusa kituo kwa taarifa za moja kwa moja", ke: "Mabasi tu · Saa za London · Gusa kituo kuona taarifa za wakati halisi";
    london_live: "London-tid · Trykk på eit stopp for sanntid" => "Saa za London · Gusa kituo kwa taarifa za moja kwa moja", ke: "Saa za London · Gusa kituo kuona taarifa za wakati halisi";
    athens_bus: "Berre buss · Aten-tid" => "Mabasi tu · Saa za Athens";
    athens_times: "Aten-tid · Rettleiande tider for metro og trikk. Sjekk siste avgang hos STASY." => "Saa za Athens · Nyakati za metro na tramu ni za makadirio. Angalia safari ya mwisho kwenye STASY.", ke: "Saa za Athens · Nyakati za metro na tramu ni za kukadiria. Thibitisha safari ya mwisho kupitia STASY.";
    from_time: "Frå %d.%m. kl. %H:%M" => "Kuanzia %d/%m %H:%M";
    next_departures: "Neste avgangar" => "Safari zinazofuata";
    refresh_location: "Oppdater posisjon" => "Sasisha mahali nilipo", ke: "Tafuta nilipo tena";
    past: "Tidlegare avgangar med dei meldingane som er tilgjengelege no." => "Safari zilizopita pamoja na taarifa zinazopatikana sasa.", ke: "Safari zilizopita pamoja na taarifa tulizo nazo sasa.";
    locating: "Finn posisjonen din …" => "Inatafuta mahali ulipo …", ke: "Tunatafuta mahali ulipo …";
    loading_departures: "Hentar avgangar …" => "Inatafuta safari …", ke: "Tunatafuta safari …";
    min_transfer: "Minste bytetid" => "Muda wa kubadili usafiri (angalau)", ke: "Muda wa kubadilisha usafiri (angalau)";
    london_input: "Stopp, adresse eller postnummer …" => "Kituo, anwani, msimbo wa posta", ke: "Kituo, anwani au msimbo wa posta";
    norway_input: "Stopp, adresse eller stad …" => "Kituo, anwani au mahali";
    athens_input: "Søk etter stoppestad …" => "Tafuta kituo …";
    stop_error: "Klarte ikkje hente stopp. Prøv igjen." => "Imeshindikana kupata vituo. Jaribu tena.", ke: "Hatukuweza kupata vituo. Jaribu tena.";
    trolley: "Trolleybuss" => "Basi la umeme";
    address_search: "Søk på adresse" => "Tafuta kwa anwani";
    postcode: "Postnummer" => "Msimbo wa posta";
    bus: "Buss" => "Basi";
    train: "Tog" => "Treni";
    tram: "Trikk" => "Tramu";
    boat: "Båt" => "Boti";
    near_address: "Finn stopp ved adressa" => "Tafuta vituo karibu na anwani", ke: "Tafuta vituo karibu na anwani hii";
    address_or_place: "Søk etter adresse eller stad" => "Tafuta anwani au mahali";

    // Places
    location_missing: "Fann ikkje posisjonen i dette området. Prøv med stadnamn." => "Mahali ulipo hapakupatikana katika eneo hili. Jaribu jina la mahali.", ke: "Hatukupata mahali ulipo katika eneo hili. Tafuta kwa jina la mahali.";
    places: "Adresser og stader" => "Anwani na maeneo";
    near_first: "Prioriterer nærområdet" => "Maeneo ya karibu kwanza";
    other_results: "Andre treff" => "Matokeo mengine";
    nearby: "Nær meg" => "Karibu nami";
    close_places: "Lukk adressesøk" => "Funga utafutaji wa anwani";
    use_place: "Bruk staden og finn beste stopp for reisa" => "Tumia mahali hapa kutafuta kituo kinachofaa zaidi kwa safari", ke: "Chagua mahali hapa tukutafutie kituo kinachokufaa";
    finding_stops: "Finn stopp i nærleiken …" => "Inatafuta vituo vya karibu …", ke: "Tunatafuta vituo vya karibu …";
    use_place_anyway: "Klarte ikkje hente stopp. Du kan framleis bruke staden." => "Imeshindikana kupata vituo. Bado unaweza kutumia mahali hapa.", ke: "Hatukupata vituo. Bado unaweza kuchagua mahali hapa.";
    no_stops: "Ingen stopp like ved. Vel staden for å søkje vidare." => "Hakuna vituo karibu. Chagua mahali hapa ili uendelee kutafuta.", ke: "Hakuna kituo karibu. Chagua mahali hapa uendelee kutafuta.";
    pick_stop: "Eller vel eit stopp · luftlinje" => "Au chagua kituo · umbali wa moja kwa moja";
    finding_places: "Leitar etter adresser og stader …" => "Inatafuta anwani na maeneo …", ke: "Tunatafuta anwani na maeneo …";
    no_response: "Fekk ikkje svar. Prøv igjen" => "Hakuna jibu. Jaribu tena", ke: "Hatukupata jibu. Jaribu tena";
    no_places: "Ingen treff. Prøv fullt gatenamn, postnummer eller stadnamn." => "Hakuna matokeo. Jaribu jina kamili la mtaa, msimbo wa posta au jina la mahali.", ke: "Hatukupata mahali hapo. Jaribu jina kamili la barabara, msimbo wa posta au jina la eneo.";

    // Time
    when: "Når" => "Wakati", ke: "Unataka kuondoka lini?";
    now_chip: "⏱️ No" => "⏱️ Sasa";
    morning: "Morgon" => "Asubuhi";
    mid_morning: "Formiddag" => "Kabla ya adhuhuri";
    lunch: "Lunsj" => "Mchana", ke: "Chakula cha mchana";
    afternoon: "Ettermiddag" => "Alasiri";
    after_work: "Frå jobb" => "Kutoka kazini";
    evening: "Kveld" => "Jioni";
    departure_time: "Avgangstid" => "Muda wa kuondoka", ke: "Wakati wa kuondoka";
    use_now: "Bruk noverande tid" => "Tumia muda wa sasa";
    now: "No" => "Sasa";
    tomorrow: "I morgon" => "Kesho";
    date: "%d.%m." => "%d/%m";
    full_date: "%d.%m.%Y" => "%d/%m/%Y";

    // Search errors
    location_error: "Fann ikkje posisjonen din. Vel eit stopp." => "Mahali ulipo hapakupatikana. Chagua kituo.", ke: "Hatukupata mahali ulipo. Chagua kituo.";
    location_retry: "Fann ikkje posisjonen din. Prøv igjen." => "Mahali ulipo hapakupatikana. Jaribu tena.", ke: "Hatukupata mahali ulipo. Jaribu tena.";
    stop_area_error: "Vel to stopp i same reiseområde." => "Chagua vituo viwili katika eneo moja.", ke: "Chagua vituo viwili vilivyo katika eneo moja.";
    start_error: "Klarte ikkje starte søket" => "Imeshindikana kuanza kutafuta", ke: "Hatukuweza kuanza kutafuta safari.";
    invalid_search: "Ugyldig søk" => "Utafutaji si sahihi";
    planner_error: "Ingen kontakt med reiseplanleggjaren. Prøv igjen." => "Imeshindikana kuwasiliana na huduma ya kupanga safari. Jaribu tena.", ke: "Hatukuweza kuwasiliana na huduma ya kupanga safari. Jaribu tena.";
    invalid_response: "Ugyldig svar" => "Jibu si sahihi";
    athens_expired: "Tilgangen til Aten er utløpt. Gå til framsida og logg inn på nytt." => "Muda wa ruhusa ya Athens umeisha. Rudi mwanzo na uingie tena.";
    departure_error: "Klarte ikkje hente avgangar. Prøv igjen." => "Imeshindikana kupata safari. Jaribu tena.", ke: "Hatukuweza kupata orodha ya safari. Jaribu tena.";
    no_data: "Ingen reisedata. Prøv igjen." => "Hakuna taarifa za safari. Jaribu tena.";
    read_error: "Klarte ikkje lese avgangane." => "Imeshindikana kusoma taarifa za safari.", ke: "Hatukuweza kusoma taarifa za safari.";
    no_address_trip: "Fann inga reise til eller frå adressa. Prøv eit stopp i nærleiken." => "Hakuna safari kwenda au kutoka kwenye anwani hii. Jaribu kituo cha karibu.", ke: "Hatukupata safari ya kwenda au kutoka kwenye anwani hii. Jaribu kituo cha karibu.";

    // Results, disruptions and timeline
    foot: "Til fots" => "Kwa miguu";
    one_change: "1 byte" => "Badiliko 1", ke: "Badili mara moja";
    direct: "Direkte" => "Moja kwa moja";
    cancelled: "Innstilt" => "Imefutwa";
    advisory: "Sjå avvik" => "Angalia mabadiliko", ke: "Taarifa ya safari";
    scheduled: "Rutetid" => "Ratiba";
    under_minute: "under 1 min" => "chini ya dakika 1";
    one_less: "eitt byte færre" => "punguza badiliko moja", ke: "utabadilisha mara moja pungufu";
    stale: "Søket er over ein time gammalt. Trykk på «Oppdater» for å hente nye avgangar." => "Ulitafuta zaidi ya saa moja iliyopita. Gusa «Onyesha upya» kupata safari mpya.", ke: "Ulitafuta safari hii zaidi ya saa moja iliyopita. Gusa «Sasisha» ili uone safari zinazofuata.";
    no_trips: "Ingen reiser funne. Prøv ei anna tid." => "Hakuna safari zilizopatikana. Jaribu wakati mwingine.", ke: "Hatukupata safari. Jaribu wakati mwingine.";
    walk: "Gange" => "Kwa miguu";
    passed: "Tid passert" => "Muda umepita";
    open_trip_detail: "Vis heile reisa" => "Onyesha safari nzima", ke: "Angalia safari nzima";
    map_gesture: "Bruk to fingrar på kartet" => "Tumia vidole viwili kwenye ramani";
    full_trip: "Heile reisa" => "Safari nzima";
    show_plan: "Vis reiseplan" => "Onyesha mpango wa safari";
    hide_plan: "Skjul reiseplan" => "Ficha mpango wa safari";
    route_map: "Rutekart" => "Ramani ya safari";
    walk_to: "Gå til " => "Tembea hadi ";
    stops: "Haldeplassar" => "Vituo", ke: "Vituo vya safari";
    arriving: "Kjem" => "Inawasili", ke: "Itawasili";
    as_scheduled: "Etter ruta" => "Kulingana na ratiba";
    departure: "Avgang" => "Kuondoka", ke: "Itaondoka";
    cancel_suffix: " · Innstilt" => " · Imefutwa";
    cancel_lower: "innstilt" => "imefutwa";
    disruption: "avvik" => "mabadiliko";
    late_bus: "Forseinka buss på veg inn" => "Basi lililochelewa linakaribia", ke: "Basi lililochelewa linakaribia kituo";
    roadwork: "Vegarbeid nær ruta" => "Matengenezo ya barabara karibu na njia";
    nearby_alert: "Trafikkmelding nær ruta" => "Taarifa ya trafiki karibu na njia", ke: "Taarifa ya trafiki karibu na njia yako";
    realtime: "Sanntid" => "Taarifa za sasa", ke: "Wakati halisi";
    already_passed: "Passert" => "Imepita";
    tfl_alert: "TfL melder avvik på denne strekninga." => "TfL imeripoti mabadiliko kwenye njia hii.";

    // Transit explorer
    pick_departure: "Vel ei tid for å sjå den enkelte bussen med sanntid." => "Chagua muda kuona taarifa za moja kwa moja za basi husika.", ke: "Chagua wakati wa kuondoka ili uone taarifa za basi hilo kwa wakati halisi.";
    line_map: "Linjekart" => "Ramani ya njia";
    no_runs: "Ingen turar på denne rutedagen." => "Hakuna safari siku hii.", ke: "Hakuna safari siku hiyo.";
    direction: "Retning og trasé" => "Mwelekeo na njia";
    delayed_update: "Oppdatering forseinka. Viser siste melding." => "Taarifa mpya zimechelewa. Inaonyesha taarifa ya mwisho.", ke: "Taarifa mpya zimechelewa. Hizi ndizo za mwisho tulizopokea.";
    athens_trip_stops: "Stopp på turen · Aten-tid" => "Vituo vya safari · Saa za Athens";
    athens_next: "Neste passeringar · Aten-tid" => "Safari zinazofuata · Saa za Athens";
    london_next: "Neste melde stopp · London-tid" => "Vituo vinavyofuata · Saa za London";
    london_eta: "Venta framkomst · Neste 15 minutt · London-tid" => "Makadirio ya kuwasili · Dakika 15 zijazo · Saa za London", ke: "Wakati wa kuwasili unaokadiriwa · Dakika 15 zijazo · Saa za London";
    tfl_times: "Tidene frå TfL sprikjer. Stoppa er viste i linjerekkjefølgje." => "Nyakati za TfL hazilingani. Vituo vinaonyeshwa kwa mpangilio wa njia.";
    some_platforms: "Viser eit utval av plattformene på denne stasjonen." => "Baadhi tu ya majukwaa ya kituo hiki yanaonyeshwa.", ke: "Ni baadhi tu ya majukwaa ya kituo hiki yanayoonyeshwa.";
    estimated_bus: "Omtrentleg bussposisjon" => "Makadirio ya mahali basi lilipo";
    estimated_tfl: "Omtrentleg posisjon frå TfL-prognosar · utan GPS" => "Makadirio ya eneo kulingana na utabiri wa TfL · bila GPS", ke: "Makadirio ya mahali basi lilipo kulingana na utabiri wa TfL · bila GPS";
    no_departures: "Ingen avgangar her no." => "Hakuna safari zinazoondoka hapa sasa.";
    no_live_tfl: "TfL har ingen komande sanntidsmeldingar her no." => "TfL haina taarifa za moja kwa moja za safari zijazo hapa kwa sasa.", ke: "TfL haina taarifa za wakati halisi za safari zinazofuata hapa kwa sasa.";
    tap_departures: "Trykk på eit stopp for avgangar" => "Gusa kituo kuona safari zinazoondoka", ke: "Gusa kituo uone safari zinazofuata";
    tap_live: "Vanleg trasé · Trykk på eit stopp for sanntid" => "Njia ya kawaida · Gusa kituo kwa taarifa za moja kwa moja", ke: "Njia ya kawaida · Gusa kituo kuona taarifa za wakati halisi";
    athens_line: "Linje i Aten" => "Njia ya Athens";
    athens_run: "Tur i Aten" => "Safari ya Athens";
    london_line: "Linje i London" => "Njia ya London";
    london_live_title: "Sanntid i London" => "Taarifa za moja kwa moja za London", ke: "Taarifa za wakati halisi za London";
    direction_marker: " · mot " => " · kuelekea ";
    stop: "Haldeplass" => "Kituo";
    bus_departure: "Bussavgang" => "Safari ya basi";
    bus_line: "Busslinje" => "Njia ya basi";
    route_error: "Fann ikkje rutedata. " => "Taarifa za njia hazikupatikana. ", ke: "Hatukupata taarifa za njia hii. ";
    loading_route: "Hentar rutedata …" => "Inapakia taarifa za njia …", ke: "Tunatafuta taarifa za njia …";
    arrived: "Kom" => "Imewasili";
    departed: "Gjekk" => "Imeondoka";
    estimate: "Estimat" => "Makadirio";
    at_stop: "På haldeplassen" => "Kituoni";
    expected: "Venta" => "Inatarajiwa";
    terminus: "Endestopp" => "Kituo cha mwisho";
    alight_only: "berre avstiging" => "kushuka tu", ke: "abiria hushuka tu";
    slow_update: "Oppdatering forseinka" => "Taarifa zimechelewa";
    previous_five: "Siste 5 minutt" => "Dakika 5 zilizopita";
    next_fifteen: "Neste 15 minutt" => "Dakika 15 zijazo";
    no_buses: "Ingen bussar melde i dette tidsrommet." => "Hakuna mabasi yaliyoripotiwa kwa muda huu.", ke: "Hakuna basi lililoripotiwa katika kipindi hiki.";
    too_many: "Svært mange bussar. Lista kan vere ufullstendig." => "Kuna mabasi mengi sana. Huenda orodha haijakamilika.", ke: "Kuna mabasi mengi. Huenda baadhi yake yasionekane kwenye orodha.";

    // Profile
    synced: "Profil · synkronisert" => "Akaunti yangu · imeoanishwa";
    syncing: "Profil · synkroniserer …" => "Akaunti yangu · inaoanishwa …";
    conflict: "Profil · sjå endringar" => "Akaunti yangu · angalia mabadiliko";
    check_sync: "Profil · sjekk synkronisering" => "Akaunti yangu · angalia tatizo";
    reauth: "Profil · logg inn på nytt" => "Akaunti yangu · ingia tena";
    profile: "Profil og synkronisering" => "Akaunti yangu";
    bring_favourites: "Ta med favorittane dine" => "Beba vipendwa vyako", ke: "Tumia safari zako kwenye vifaa vingine";
    loading_profile: "Hentar profil …" => "Inapakia wasifu …";
    sync_intro: "Med Authentik kan du synkronisere favorittar og innstillingar mellom einingar. Du kan framleis bruke Kyss utan konto." => "Ingia kupitia Authentik. Unaweza pia kutumia Kyss bila akaunti.";
    merge_info: "Du har ein lagra profil. Ved samanslåing tek vi med favorittane her og brukar innstillingane frå profilen." => "Una wasifu uliohifadhiwa. Ukiunganisha, tutaongeza vipendwa vya hapa na kutumia mipangilio ya wasifu.", ke: "Tayari una wasifu uliohifadhiwa. Ukiunganisha, tutaongeza safari za kifaa hiki na kutumia mipangilio ya wasifu wako.";
    sync_info: "Slå på synk for å lagre favorittar og innstillingar i profilen din." => "Washa uoanishaji ili kuhifadhi vipendwa na mipangilio katika wasifu wako.", ke: "Washa uoanishaji ili uhifadhi safari na mipangilio yako katika wasifu wako.";
    conflict_info: "Det er endringar på fleire einingar. Slå saman for å behalde favorittane frå begge." => "Kuna mabadiliko kwenye vifaa kadhaa. Unganisha ili kubaki na vipendwa vya vifaa vyote.", ke: "Kuna mabadiliko kwenye vifaa kadhaa. Unganisha ili uhifadhi safari kutoka kwenye vifaa vyote.";
    profile_error: "Fekk ikkje kontakt med profilen. Favorittane er framleis på denne eininga." => "Imeshindikana kufikia wasifu. Vipendwa bado vipo kwenye kifaa hiki.", ke: "Hatukuweza kufikia wasifu wako. Safari ulizohifadhi bado zipo kwenye kifaa hiki.";
    profile_limit: "Profilen er for stor eller inneheld reisemål kontoen ikkje har tilgang til." => "Wasifu ni mkubwa mno au una maeneo ambayo akaunti yako haina ruhusa ya kutumia.";
    storage_error: "Nettlesaren kunne ikkje lagre synkroniseringsvalet." => "Kivinjari hakikuweza kuhifadhi chaguo la uoanishaji.";
    synced_info: "Favorittar og innstillingar er synkroniserte." => "Vipendwa na mipangilio vimeoanishwa.", ke: "Tumekamilisha kuoanisha safari na mipangilio yako.";
    deleted_info: "Profilen er sletta frå tenaren. Favorittane er framleis på denne eininga." => "Wasifu umefutwa kwenye seva. Vipendwa bado vipo kwenye kifaa hiki.", ke: "Wasifu umefutwa kwenye seva. Safari ulizohifadhi bado zipo kwenye kifaa hiki.";
    privacy: "Posisjon og søkjehistorikk blir ikkje synkroniserte. Favorittane blir verande på eininga når du loggar ut." => "Mahali ulipo na historia ya utafutaji havioanishwi. Vipendwa vitabaki kwenye kifaa ukiondoka kwenye akaunti.", ke: "Mahali ulipo na historia ya utafutaji havioanishwi. Safari ulizohifadhi zitabaki kwenye kifaa hiki ukiondoka kwenye akaunti.";
    merge: "Slå saman og synkroniser" => "Unganisha na uoanishe";
    enable_sync: "Slå på synkronisering" => "Washa uoanishaji";
    use_remote_confirm: "Erstatte favorittar og innstillingar på denne eininga med profilen frå tenaren?" => "Ubadilishe vipendwa na mipangilio ya kifaa hiki kwa wasifu kutoka kwenye seva?", ke: "Ungependa kutumia wasifu ulio kwenye seva badala ya safari na mipangilio iliyohifadhiwa kwenye kifaa hiki?";
    use_remote: "Bruk berre den lagra profilen" => "Tumia wasifu uliohifadhiwa tu";
    refresh_profile: "Oppdater profil" => "Sasisha wasifu";
    stop_sync: "Stopp synk på denne eininga" => "Sitisha uoanishaji kwenye kifaa hiki";
    delete_profile: "Slett profil frå tenaren" => "Futa wasifu kwenye seva";
    delete_confirm: "Slette den felles Kyss-profilen? Lokale kopiar og Authentik-kontoen blir verande." => "Ufute wasifu wa Kyss unaotumiwa kwenye vifaa vyako? Nakala kwenye vifaa na akaunti ya Authentik zitabaki.";
    delete_yes: "Ja, slett frå tenaren" => "Ndiyo, futa kwenye seva";
}

formatted! {
    clock(day, time): "{day} kl. {time}" => "{day} {time}";
    share_favourite(provider): "Når du opnar favoritten, deler Kyss posisjonen din med {provider} éin gong." => "Ukifungua kipendwa hiki, Kyss itatuma mahali ulipo kwa {provider} mara moja.", ke: "Ukifungua safari hii, Kyss itatuma mahali ulipo kwa {provider} mara moja.";
    share_search(provider): "Når du søkjer, deler Kyss posisjonen din med {provider} éin gong." => "Ukitafuta safari, Kyss itatuma mahali ulipo kwa {provider} mara moja.";
    empty_favourites(area): "Du har ingen favorittar i {area} enno." => "Bado huna vipendwa katika eneo la {area}.", ke: "Bado hujahifadhi safari katika eneo la {area}.";
    move_up(name): "Flytt {name} opp" => "Sogeza {name} juu";
    move_down(name): "Flytt {name} ned" => "Sogeza {name} chini";
    remove_favourite(name): "Fjern {name} frå favorittane" => "Ondoa {name} kwenye vipendwa", ke: "Ondoa {name} kwenye safari zangu";
    update_favourite(name): "Oppdater «{name}»" => "Sasisha «{name}»";
    profile_name(name): "Profil · {name}" => "Wasifu · {name}";
    outside(area): "Posisjonen er utanfor {area}. Endre reiseområde eller vel eit stopp." => "Uko nje ya eneo la {area}. Badili eneo la safari au chagua kituo.", ke: "Uko nje ya eneo la {area}. Badilisha eneo la safari au uchague kituo.";
    minutes(m): "{m} min" => "dakika {m}";
    hours(h): "{h} t" => "saa {h}";
    duration(h, m): "{h} t {m} min" => "saa {h} na dakika {m}";
    changes(n): "{n} byte" => "Mabadiliko {n}", ke: "Badili mara {n}";
    planned_time(t): "Planlagt {t}" => "Ratiba {t}";
    in_minutes(minutes): "Om {minutes} min" => "Baada ya dakika {minutes}";
    in_time(time): "Om {time}" => "Baada ya {time}";
    short_transfer(place): "{place} · for kort bytetid" => "{place} · muda hautoshi kubadili usafiri", ke: "{place} · muda hautoshi kubadilisha usafiri";
    quick_transfer(place): "{place} · under 1 min bytetid" => "{place} · chini ya dakika 1 kubadili usafiri", ke: "{place} · chini ya dakika 1 ya kubadilisha usafiri";
    transfer_time(place, minutes): "{place} · {minutes} min bytetid" => "{place} · dakika {minutes} kubadili usafiri", ke: "{place} · dakika {minutes} za kubadilisha usafiri";
    transfer_at(place): "Byte på {place}" => "Badili usafiri {place}", ke: "Badilisha usafiri katika kituo cha {place}";
    planned_work(body): "Planlagt arbeid · {body}" => "Kazi zilizopangwa · {body}";
    alert(time): "Trafikkmelding{time}" => "Taarifa ya trafiki{time}";
    reported(time): " · meldt {time}" => " · iliripotiwa {time}";
    fewer(changes): "{changes} færre byte" => "punguza mabadiliko {changes}", ke: "utabadilisha mara {changes} pungufu";
    tradeoff(saved, delay): "Tilrådd · {saved} · fram {delay} seinare" => "Pendekezo · {saved} · utafika {delay} baadaye";
    view_line(line): "Vis linje {line}" => "Onyesha njia {line}";
    line_time(line, time): "{line} kl. {time}" => "{line} {time}";
    last_walk(time): " · gå\u{a0}{time}" => " · tembea\u{a0}{time}";
    first_walk(time): "Gå {time} til " => "Tembea kwa {time} hadi ";
    towards(s): "Mot {s}" => "Kuelekea {s}";
    soon(label): "{label} om under 1 min" => "{label} baada ya chini ya dakika 1", ke: "{label} baada ya chini ya dakika moja";
    eta(label, minutes): "{label} om {minutes} min" => "{label} baada ya dakika {minutes}";
    on_map(name): "Vis {name} på kartet" => "Onyesha {name} kwenye ramani", ke: "Angalia {name} kwenye ramani";
    line_status(line, time, status): "Linje {line} kl. {time} · {status}" => "Njia {line} {time} · {status}";
    platform_suffix(p): " · plattform {p}" => " · jukwaa {p}";
    other_bus(time, line, headsign, stop): "{time} · Buss {line} {headsign}{stop}" => "{time} · Basi {line} {headsign}{stop}";
    due(planned, arrival): "Planlagt {planned} · framme {arrival}" => "Ratiba {planned} · kuwasili {arrival}";
    every(gap): "Kvart {gap}. minutt" => "Kila dakika {gap}";
    schedule(stop, day): "Rutetider frå {stop} · {day}" => "Ratiba kutoka {stop} · {day}", ke: "Ratiba ya kuondoka {stop} · {day}";
    via(from, to, stop): "{from} → {to} via {stop}" => "{from} → {to} kupitia {stop}";
    variant(from, to, index): "{from} → {to} · variant {index}" => "{from} → {to} · njia mbadala {index}";
    line_stops(from, to, count): "{from} → {to} · {count} stopp" => "{from} → {to} · vituo {count}";
    stop_number(s): "Stopp {s}" => "Kituo {s}", ke: "Kituo namba {s}";
    line_details(code): "Sjå rute og avgangar for linje {code}" => "Angalia ramani na ratiba ya njia {code}";
    planned_label(time): "planlagt {time}" => "ratiba {time}";
    platform(p): "plattform {p}" => "jukwaa {p}";
    arrives(details, time): "{details} · kjem {time}" => "{details} · inawasili {time}";
    updated(h, m, s): "Oppdatert kl. {h:02}:{m:02}:{s:02}" => "Imesasishwa {h:02}:{m:02}:{s:02}";
    stop_count(n): "{n} stopp" => "Vituo {n}";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journey::{Connection, duration as trip_duration};

    #[test]
    fn preference_is_independent_of_the_travel_area() {
        use Language::*;
        assert_eq!(preferred(None, None, Some("sw-KE")), KiswahiliKenya);
        assert_eq!(preferred(None, None, Some("sw-Latn-KE")), KiswahiliKenya);
        assert_eq!(preferred(None, None, Some("sw-TZ")), Kiswahili);
        assert_eq!(preferred(Some("sw-ke"), Some("nn"), None), KiswahiliKenya);
        assert_eq!(preferred(Some("sw"), Some("sw-KE"), None), Kiswahili);
        assert_eq!(preferred(None, Some("sw"), Some("sw-KE")), Kiswahili);
        assert_eq!(preferred(None, Some("nn"), Some("sw-TZ")), Nynorsk);
        assert_eq!(preferred(Some("sw"), Some("nn"), None), Kiswahili);
        assert_eq!(preferred(Some("nn"), Some("sw"), None), Nynorsk);
        assert_eq!(preferred(Some("xx"), Some("sw"), None), Kiswahili);
        assert_eq!(preferred(None, None, Some("sv-SE")), Nynorsk);
        assert_eq!(preferred(None, None, None), Nynorsk);
    }

    #[test]
    fn old_links_and_saved_preferences_open_kenyan_kiswahili() {
        for tag in ["sheng", "sw-KE-x-sheng", "SW-ke-X-SHENG", "sw-KE"] {
            assert_eq!(preferred(Some(tag), Some("nn"), None).code(), "sw-KE");
            assert_eq!(preferred(None, Some(tag), Some("sw")).code(), "sw-KE");
        }
    }

    #[test]
    fn swahili_account_labels_explain_cross_device_access() {
        let previous = ACTIVE.replace(Language::Nynorsk);
        assert_eq!(profile(), "Profil og synkronisering");
        assert_eq!(profile_hint(), None);
        for language in [Language::Kiswahili, Language::KiswahiliKenya] {
            ACTIVE.set(language);
            assert_eq!(profile(), "Akaunti yangu");
            assert_eq!(
                profile_hint(),
                Some("Hifadhi safari na mipangilio yako ili uweze kuzitumia kwenye vifaa vingine.")
            );
            for label in [synced(), syncing(), conflict(), check_sync(), reauth()] {
                assert!(label.starts_with(profile()));
            }
            assert!(sync_intro().contains("Authentik"));
        }
        ACTIVE.set(previous);
    }

    #[test]
    fn kenyan_kiswahili_uses_standard_transport_terms_and_keeps_user_data() {
        let previous = ACTIVE.replace(Language::KiswahiliKenya);
        assert_eq!(find_trip(), "Unasafiri kwenda wapi?");
        assert_eq!(norway(), "Norwe");
        assert_eq!(stop_name("Her eg er"), "Mahali nilipo");
        assert_eq!(
            stop_name("Fulham · mot Victoria"),
            "Fulham · kuelekea Victoria"
        );
        assert_eq!(bus(), "Basi");
        assert_eq!(friends(), "Marafiki");
        assert_eq!(update_favourite("Til hotellet"), "Sasisha «Til hotellet»");
        assert_eq!(Connection::Changes(1).label(), "Badili mara moja");
        assert_eq!(Connection::Changes(2).label(), "Badili mara 2");
        assert_eq!(stop_count(19), "Vituo 19");
        assert_eq!(stop_number("19"), "Kituo namba 19");
        assert_eq!(trip_duration(3900), "saa 1 na dakika 5");
        assert_eq!(
            transfer_time("Victoria", 5),
            "Victoria · dakika 5 za kubadilisha usafiri"
        );
        assert_eq!(clock(friday(), "00:10"), "Ijumaa 00:10");
        assert_eq!(
            share_search("TfL"),
            "Ukitafuta safari, Kyss itatuma mahali ulipo kwa TfL mara moja."
        );
        assert_eq!(notice("Route 11".into()), "Route 11");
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
