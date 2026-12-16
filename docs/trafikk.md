# Trafikk i Kyss

## Kva utløyser eit oppslag?

* **Favorittar på framsida** hentar vanlege reiseforslag med meldingar frå [Entur](https://developer.entur.no/docs/open-services/journey-planner). Favorittane startar ingen eigne oppslag mot Vegvesenet eller haldeplasstavla.
* **Søk og Oppdater** hentar meldingar for turen, delstrekningane og på- og avstiginga. For buss sjekkar tenesta òg vegmeldingar langs traseen, sjølv om kartet er slått av.
* **Søk med «No»** sjekkar bussar frå starthaldeplassen medan resultatet er synleg, om lag kvart 25. sekund i opptil ein time. «Oppdater» startar eit nytt søk. Eit søk med valt klokkeslett viser berre data for den reisa.

Tenesta i Kyss deler svar i minnet per prosess. Samtidige førespurnader om same haldeplass eller område delar eitt oppslag. Svara kan brukast i 20 sekund for haldeplassar (32 plassar) og fire minutt for vegmeldingar (16 område). Kvar kjelde kan ha fire samtidige oppslag. Utgåtte svar blir fjerna ved neste oppslag. Ingen bakgrunnsjobb fornyar dei. Tenesta lagrar ingen personleg søkjehistorikk.

## Når skal Kyss varsle?

**Innstilling og forseinking.** Vis både venta og planlagd tid ved forseinking. Hald rutetid, prognose og faktisk avgang frå kvarandre. Bruk strukturerte innstillingar når dei finst. Ei eksplisitt Skyss-melding om full innstilling kan òg utløyse «Innstilt» når både tur-ID og driftsdato stemmer. Ei generell melding om linja er berre informasjon.

**Tidlegare buss.** Sjekk [sanntidsdata frå Entur](https://developer.entur.no/open-data/realtime) i to separate tidsvindauge på 20 minutt, inntil 45 komande og 20 tidlegare avgangar. Samanlikn tur-ID, driftsdato og posisjon i stoppmønsteret. Ein ekstra buss må ha passert planlagd avgangstid, ha ein brukbar prognose dei neste ti minutta, gå før det første aktuelle reiseforslaget og tillate avstiging på søkt mål blant dei neste 50 stoppa. Vi føreslår berre direktebussar utan kjende avvik. Prognosen garanterer ikkje at bussen kjem.

**Vegmeldingar.** [Statens vegvesen](https://www.vegvesen.no/fag/teknologi/apne-data/et-utvalg-apne-data/ogc-karttjenester/kartlag/) får avgrensa kartutsnitt via WFS, laget `SituationSimple`. Kyss sjekkar gyldig tid og eventuell arbeidsperiode opp mot bussreisa, og krev at punkt eller linje ligg innan om lag 35 meter frå traseen. Ein parallellveg eller ein tunnel kan gi treff. Vi seier «nær ruta» og lèt prognosen frå kollektivselskapet stå. Tenesta avgrensar arbeidet til fire kartutsnitt, 12 bussetappar og to meldingar per etappe. Lange reiser kan få delvis dekning. Ved tidsavbrot eller feil fell tilleggsinformasjonen bort.

## Kontroll av linje 23 den 15. desember 2026

Turen `SKY:ServiceJourney:23-210581-20946272` skulle gå frå Straume kl. 06.32 og Storavatnet kl. 06.48. [Skyss si løpande SIRI-SX-kjelde hos Entur](https://api.entur.io/realtime/v1/rest/sx?datasetId=SKY) oppgav opprettingstid 07.07.52 norsk tid for `SKY:SituationNumber:TX1263597`. Ved etterkontroll var meldinga knytt til turen medan stoppet mangla innstillingsflagg. Testen `late_skyss_bulletin_is_scoped_to_that_run_and_day` dekkjer dette tilfellet. Eit tidlegare klokkeslett i `/search` via `date_time` (RFC 3339) viser det kjelda framleis har tilgjengeleg. Det gir ingen historikk over kva prognosen var på søkjetidspunktet.

## Fleire regionar

Hald stopp-ID, driftsdag, tidssone, geografisk dekning og tolking av avvik i kvar kjelde. I Noreg brukar vi NSR-stopp og avgrensar kartutsnitta geografisk. Ved utviding må kjelde og region inngå i nøklane før fleire kjelder deler hurtiglager. London har [TfL Unified API](https://tops.tfl.gov.uk/) med [ankomstar og vegmeldingar](https://tfl.gov.uk/info-for/open-data-users/our-open-data). I Aten viser [OASA Telematics](https://www.oasa.gr/en/passenger-service/tools/telematics-app/) ankomstar, bussposisjonar og avvik. Tilgang og bruksvilkår for vidarebruk må avklarast før integrasjon. Ingen av dei utanlandske kjeldene er aktiverte.
