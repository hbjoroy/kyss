# London

[Opne London-søket](https://kyss.bjoroy.me/search?area=london). Kyss foreslår
London for einingar med tidssona `Europe/London`. Manuelt val vert lagra per
tidssone. Ein favoritt opnar alltid i sitt eige område. Kyss spør ikkje
etter GPS-posisjon for å velje område.

## Favorittar og reiseområde

Framsida viser og hentar avgangar berre for det valde området. Du kan
byte mellom Noreg og London på framsida og i søket. Området følgjer
reisemålet, også for eldre favorittar og for «Her eg er». Når du flyttar
ein favoritt, endrar du berre rekkjefølgja i det området.

Områdeveljaren og filtreringa brukar same liste over støtta reiseområde.
Når Aten får rutedata, legg vi til området med eiga tidssone og attkjenning
av stopp-ID-ar. Lagringsformatet for favorittar kan vere uendra.

## Reisetid og byte

Kyss samanliknar venta framkomst med eit tillegg på seks minutt per byte.
Tillegget gjeld berre sorteringa. Ved lik poengsum kjem reisa med færrast
byte først. Gange til og mellom stopp tel ikkje som byte. Innstilte reiser
kjem sist. Dersom tilrådinga inneber seinare framkomst, viser det første
kortet kor mykje tid du brukar ekstra og kor mange byte du sparer.

For London ber Kyss om alternative reiser frå TfL. Når det beste forslaget
mellom to offentlege stopp har minst to byte, kan Kyss òg spørje etter ei
reise med færre byte. Dette ekstra søket har ei tidsgrense på to sekund
og blir hoppa over for posisjonar og adresser.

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

## Omtrentleg bussposisjon

Når kartet er ope, ber Kyss om `map=true` på køyretøyoppslaget. Kyss
viser eit oransje strekk og eit overslag langs den faktiske linjetraseen.
Framdrifta er rekna frå tida fram til neste stopp og medianfarten på
inntil fem komande strekningar. Særleg kø og lange opphald kan gi avvik.
Dette er ein prognose laga i Kyss. Han er ikkje ei GPS-måling frå TfL.

I reisekartet ser Kyss etter éin buss med rett linje og stopp innanfor
90 sekund frå avgangstida, frå ti minutt før påstiging. Begge stoppa må
liggje i rett rekkjefølgje på same tur. Ved tvil kan brukaren opne
ein bestemt buss i sanntidslista. Ingen nye køyretøy blir kopla til ein
tur medan brukaren følgjer han. Prognosen går ut seinast etter 90 sekund,
ved utløp frå TfL eller ti sekund etter venta framkomst ved neste stopp.

## Søk frå «Her eg er»

Vel «Her eg er» ved Frå og fyll ut Til som vanleg. «Vis avgangar» og
«Oppdater posisjon» ber kvar om éi måling. Søk frå telefonen fungerer
utan kart, også med «Berre buss». Første klokkeslett er når du bør gå.
Ved gange til eit stopp viser resultatet også når du skal gå om bord.

`POST /api/journey` godtek eit objekt med `latitude` og `longitude` i
`from` i tillegg til den vanlege stopp-ID-en. Nettlesaren rundar av til fem
desimalar. Både appen og tenaren sjekkar området før vidareformidling.
TfL planlegg London-reiser, Entur planlegg norske reiser. Posisjonen går
ikkje i Kyss-lenkjer, favorittar, nylege stopp eller delt mellomlager.
Ei måling eldre enn 30 sekund eller med uvisse over 250 m blir avvist.
Vel krysset i Frå-feltet for å byte tilbake til eit fast stopp.

Du kan lagre «Her eg er» frå søkeresultatet eller velje det i «Ny favoritt».
Favoritten lagrar `"here"` som startval saman med reisemålet og valet av
«Berre buss». Framsida viser «Finn reise» i staden for å hente avgangar
frå ein ukjend posisjon. Eitt trykk på kortet hentar ein ny posisjon og
søkjer i området til reisemålet. Ei lenkje til favoritten eller omlasting
av søkesida fyller berre ut skjemaet. Faste favorittar held fram med å
vise neste avgang automatisk.

## Finn fram til haldeplassen

«Vis meg» ber om posisjon medan kartet er synleg. Den blå prikken følgjer
telefonen. Sirkelen viser uvisse i meter, og pila viser rørsleretninga når
telefonen melder fart og kurs. Kartet har nord opp. Trykk på presisjonen
for å sentrere igjen. Kryss, lukking eller skjult kart stoppar målinga.

Det raude merket viser det første påstigingspunktet i reisa. For London-bussar
bruker Kyss koordinatane til avgangsstoppet og viser bokstaven frå skiltet når
TfL oppgir han. GPS kan vise feil side av gata. Sjekk skiltet og retninga.

«Vis meg» deler ingen nye GPS-koordinatar med Kyss eller TfL. Kartleverandørane
får som før vite kva kartfliser som blir lasta. Når du er nær starten på
første gangetappe, viser kartet den planlagde gangvegen direkte.
«Gangrute» og «Ny gangrute» ber om eige samtykke
før kvart oppslag. Etter stadfesting sender nettlesaren to koordinatpar til
`POST /api/london/walk` i meldingskroppen. Kyss rundar av til fem desimalar
og spør [TfL Journey Planner](https://api.tfl.gov.uk/swagger/docs/v1) om
ei gangrute utan å lagre eller mellomlagre posisjonen. Lilla strek, lengd og
tid gjeld ruta frå denne målinga. Ein ny start krev eit nytt oppslag.
Tilbodet gjeld innanfor 3 km med oppgitt uvisse på høgst 75 m.
Dersom gangruta manglar eller endar langt frå stoppet, viser Kyss berre
markørane.

På tregt nett kan brukaren be om London-kartet eksplisitt. På telefonar med
320–379 pikslar i breidda er det berre kart i «Vis heile reisa». Med
datainnsparing eller 2G hoppar Kyss framleis over kartet.

## Drift

Tenaren deler mellomlager og førespurnadsgrense per prosess. Utan nøkkel
slepp Kyss gjennom inntil 45 eksterne kall per minutt. Ved større trafikk kan
driftsansvarleg setje `TFL_APP_KEY` i miljøet til `kyss-bff` frå ei løynd
kjelde. Med nøkkel er grensa i Kyss 420 per minutt. Kontroller tildelt kvote
før bruk og ved endring av talet på replikaer. Nøkkelen skal aldri til klienten.

Powered by TfL Open Data. Contains OS data © Crown copyright and database rights 2016.
Geomni UK Map data © and database rights [2019].
[Vilkår for TfL-data](https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service).
