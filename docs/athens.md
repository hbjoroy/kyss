# Aten i Kyss

Aten er ein lukka prøveversjon. Noreg og London brukar framleis dei opne endepunkta. Fråvær av konfigurasjon stengjer både innlogging og data for Aten. Det skjer inga innhenting av data frå Aten før ein godkjend førespurnad.

## Innlogging

[Aktivert profilsynk](profiles.md) og Aten brukar same Authentik-identitet. Innlogging åleine gir ingen tilgang til rutedata frå Aten. Kyss validerer økta hos den interne OAuth2 Proxy-tenesta for kvar førespurnad. Den offentlege reiseplanleggjaren, helsesjekken og statiske filer er uavhengige av innlogging.

1. Bruk eigen Kyss-klient hos Authentik som skildra i [profiloppsettet](profiles.md). Den avgrensa påstanden `groups` inneheld berre eventuelt medlemskap i `kyss-athens`.
2. Legg berre til godkjende deltakarar i gruppa `kyss-athens`. Kontroller at gruppa ikkje gir andre rettar.
3. Helm les felta `access` og `subject` frå ConfigMap `kyss-athens` ved oppstart. Hald brukaridentifikatorane utanfor git. Endra verdi krev ny oppstart av Kyss-podane.

| Feltet `access` | Tilgang til Aten |
| --- | --- |
| Manglar, tomt eller ugyldig | Stengt |
| `user:<brukarnamn>` | Gruppa, eksakt brukarnamn og samsvarande OIDC `sub` i feltet `subject` |
| `group` | Alle godkjende medlemer i gruppa |

Start med éin brukar. Avklar dataløyva før deling med andre. Sjå [brevutkasta](athens-permissions.md). Gruppevalet gir aldri anonym tilgang. Ein header frå nettlesaren kan ikkje innvilge tilgang. Utlogging fjernar Kyss-økta. Ei overordna Authentik-økt kan framleis vere aktiv.

## Verifisering

* Utan konfigurasjon skal `GET /api/athens/access` gi 404. Med konfigurasjon og utan økt skal det gi 401. Ein godkjend brukar skal få 204. Feil gruppe eller konto skal avvisast, også ved direkte kall til stopp, linjer, turar og posisjonar. Når Authentik ikkje svarar, skal inga reise bli henta.
* Test innlogging i eit privat vindauge. Vel Aten og søk etter «Syntagma» eller «Σύνταγμα» til «flyplassen». Søk etter «Syntagma X95» for å finne den rette haldeplassen mellom fleire med same namn. Samanlikn M3 med X95, prøv «Berre buss» og opne ei linje, eit stopp og ein avgang.
* Sjekk at bytte til London skjuler favorittane frå Aten. Logg ut, last sida på nytt og sjekk at reiseplanlegginga i Aten er låst. Test med ein konto utanfor gruppa.
* For å stengje tilgangen, ta brukaren ut av gruppa og trekk tilbake aktuelle økter i Authentik. Fjern verdien i ConfigMap og start Kyss på nytt for å slå av heile prøveversjonen.

## Data og avgrensingar

[Staseis sitt v2-API](https://github.com/angelospk/staseis-rt/blob/main/docs/openapi/openapi.yaml) leverer stopp, reiseplanar, ruter, avgangstavler, turar, meldingar og posisjonar. Søk skjer på stopp og stasjonar. Det er inga adresseoppslagsteneste i Aten. Klokkeslett følgjer `Europe/Athens`. Kyss avgrensar talet på kall og held korte mellomlager for delte data. Kartet hentar berre posisjonar medan det er synleg. Reiser, innloggingssvar og posisjonar skal haldast utanfor offentlege mellomlager.

* Bussar får GPS-markør når linje og tur samsvarar og posisjonen er under 120 sekund gammal. Ved ulike tur-ID-ar for dagsplanen og GPS-kjelda må også avgangstid, dato, rutevariant og alle planlagde stopp og tider samsvare.
* Trikk og metro kan få markøren «Estimert» frå rutetabellen. Slike punkt går ut etter 45 sekund. Tidene er rettleiande. Sjekk særleg siste avgang hos [STASY](https://www.stasy.gr/en/timetables/).
* Detaljsøk hentar mellomstopp for inntil fire ulike turar og tek med linjemeldingar når dei finst. Ein manglande posisjon eller ei tom meldingsliste seier ingenting om bussen er i rute.
* «Her eg er» sender éin posisjon via Kyss til Staseis ved eit aktivt søk. Favoritten lagrar valet på eininga utan å lagre posisjonen. Nylege stopp blir verande i nettlesaren. Favorittar kan synkroniserast når brukaren vel det.

Sjå [vilkåra til OASA Telematics](https://telematics.oasa.gr/en/terms.php) og [vilkåra for STASY sin nettstad](https://www.stasy.gr/en/terms-of-use/). Kvar datakjelde kan ha eigne lisensvilkår. Avklar vidarebruk av sanntidsdata, rutetabellar og avleidde estimat kvar for seg.
