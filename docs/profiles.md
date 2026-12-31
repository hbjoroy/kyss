# Profilar i Kyss

Vanleg reiseplanlegging i Noreg og London fungerer utan konto. Dei som vil bruke same favorittar på fleire einingar, opnar «Profil og synkronisering» på framsida og loggar inn med den eksisterande Authentik-kontoen. Brukaren må velje å slå på synk på kvar eining. Det er ingen eigen passord-, passkey- eller registreringsdatabase i Kyss.

## Kva som blir lagra

* Serveren held éin versjonert profil per stabilt OIDC-subjekt. Profilen inneheld favorittar, rekkjefølgje, faste stopp eller adresser, tidsperiodar og minste bytetid. Namn frå Authentik er til vising. «Her eg er» blir lagra som eit val. GPS-fiksar, nylege stopp, søkjehistorikk og områdeval er utelatne.
* Endringar blir sende etter redigering. Den aktive eininga sjekkar ved oppstart, ved fokus og kvart 90. sekund. Ved utilgjengeleg tenar kan gjesten og innlogga halde fram med sine lokale data. Den siste synkroniserte kopien og versjonen ligg i nettlesaren. Utlogging eller stans fjernar koplinga og lèt lokale favorittar liggje. Bruk privat nettlesar på eit delt apparat.
* Samtidige endringar stoppar automatisk skriving. Brukaren kan slå saman favorittane eller velje tenarkopien. Ved samanslåing vinn innstillingane på tenaren. Andre einingar skal ikkje gjenopprette ein sletta profil automatisk. «Slett profil frå tenaren» fjernar Kyss-dokumentet etter stadfesting. Sikkerheitskopiar går ut etter driftsmiljøet si oppbevaringstid.
* API-et aksepterer høgst 64 KiB per skriving. Det er plass til 80 favorittar og 24 tidsperiodar. Oppretting brukar ein unik nøkkel. Oppdatering og sletting krev rett revisjon. Utdaterte revisjonar gir 409. Tenaren avleier alltid eigar frå godkjend innlogging og sjekkar opphav og klienthovud ved skriving.

## Identitet og drift

Bruk [Authentik OIDC](https://docs.goauthentik.io/add-secure-apps/providers/oauth2/) med eigen konfidensiell klient, eksakt returadresse på Kyss, autorisasjonskode, PKCE S256 og refresh token. Leverandøren brukar stabil hashed user ID, signerte ID-token og scopane `openid kyss offline_access`. Eiga scope-mapping gir berre preferred_username og gruppa kyss-athens dersom brukaren er medlem. Ingen andre gruppenamn treng å følgje med.

[OAuth2 Proxy](https://oauth2-proxy.github.io/oauth2-proxy/configuration/overview/) handterer innlogging, nonce, tokenvalidering og øktfornying. Nettlesaren held kryptert økt i ein Secure/HttpOnly-cookie. Kyss-koden og localStorage treng ingen refresh-token. Tilgangstoken varer 15 minutt. Proxyen prøver fornying ved aktivitet etter åtte minutt. Økt og refresh-token er konfigurerte med 30 dagar. Authentik kan krevje innlogging tidlegare. Det er inga endring i reglane for andre applikasjonar.

Legg klienthemmelegheit og cookienøkkel i Secret `kyss-login`, felta `client` og `cookie`. Bruk eigen PostgreSQL-rolle med berre lesing og skriving på `profiles` i databasen kyss og passord i `kyss-profile`, felt `password`. Skjemaet er dokumentert i [profile.sql](profile.sql). Éi tilkopling per prosess, tidsavgrensa venting. Tenesta krev eit tiltrudd internt klyngjenett. Slå av innlogging med `kyss.auth.enabled=false`. Bevar profiltabellen ved tilbakeføring.

## Fleire Bjosoft-appar

Del identiteten hos Authentik no. Kyss eig reisevala. Ein eventuell felles profilteneste bør skilje felles innstillingar som språk frå appspesifikke dokument. Tilgang må vere avgrensa til rett teneste og brukar, med samtykke for deling. Gjenbruk versjonskontroll og sletting. Vurder utskiljing når ein andre app har same behov og avklar kven som eig drift og sletting. Ingen andre appar får lese reisevala gjennom denne integrasjonen.

## Bygg

Heart Factory køyrer Rust-testane på Linux ARM64. GitHub Actions byggjer Trunk/WASM og ARM64-biletet og publiserer bilete og Helm-pakke til Rocket. Hald begge løpa til ei erstatning har vist tilsvarande leveranse på same revisjon.
