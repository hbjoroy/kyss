# London

[Opne London-søket](https://kyss.bjoroy.me/search?area=london). Kyss foreslår
London for einingar med tidssona `Europe/London`. Manuelt val vert lagra per
tidssone. Ein favoritt opnar alltid i sitt eige område. Kyss spør ikkje
etter GPS-posisjon for å velje område.

## Datakjelder

[Transport for London](https://tfl.gov.uk/info-for/open-data-users) leverer
søk, reiseplanar, avvik, linjer og sanntidsprognosar via
[Unified API](https://api-portal.tfl.gov.uk/). Tidspunkt i planleggjaren
følgjer London-tid, også når brukaren er i utlandet. TfL reknar ut overgangar.

- `GET /api/stops/search?area=london&q=waterloo` søkjer i London-området
  med tillegg for Gatwick, Stansted og Luton Airport Parkway. Utan
  `area` går søket til Entur. Fullt britisk postnummer eller gatenamn med
  husnummer gir eit adresseval. TfL slår opp adressa ved sjølve reisesøket.
  Ei adresse har ingen sanntidstavle.
- `POST /api/journey` vel kjelde frå begge stopp-ID-ane. Eit London-stopp
  har formatet `TFL:Stop:<NaPTAN>[:<ICS>]`. ICS peikar på knutepunktet
  i reiseplanleggjaren. Adresser har formatet `TFL:Address:<adresse>`.
  Norske og britiske stopp kan ikkje kombinerast. «Berre buss» blir lagra
  per favoritt og kan òg veljast via `mode=bus` i lenkja til søkesida.
  API-feltet `bus_only` sender dette valet til TfL og krev minst éi
  bussetappe. Gangetappar til og frå bussen og mellom bussar er tillatne.
- `GET /api/london/stop?id=…` viser venta framkomst dei neste 15 minutta.
  Store knutepunkt kan vise eit utval på opptil seks delstopp.
- `GET /api/london/vehicle?id=…` bruker nøkkelen frå sanntidslista til
  å vise komande stopp og eventuelt siste posisjonsmelding. Prognosar
  stadfestar verken GPS-koordinatar eller faktiske avgangar i ettertid.
- `GET /api/london/line?id=TFL:Line:victoria` gir vanlege traséar og
  stopp per retning. Linjekartet kan avvike frå ei reise med omkøyring.

## Drift

Tenaren deler mellomlager og førespurnadsgrense per prosess. Utan nøkkel
slepp Kyss gjennom inntil 45 eksterne kall per minutt. Ved større trafikk kan
driftsansvarleg setje `TFL_APP_KEY` i miljøet til `kyss-bff` frå ei løynd
kjelde. Med nøkkel er grensa i Kyss 420 per minutt. Kontroller tildelt kvote
før bruk og ved endring av talet på replikaer. Nøkkelen skal aldri til klienten.

Powered by TfL Open Data. Contains OS data © Crown copyright and database rights 2016.
Geomni UK Map data © and database rights [2019].
[Vilkår for TfL-data](https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service).
