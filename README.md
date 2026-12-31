# Send RS · Rust + Valkey

Send tworzy wygasające linki do zaszyfrowanych plików. Ten port bazuje na społecznościowej wersji Firefox Send z repozytorium [wiktor-jozwiak/send-rust](https://github.com/wiktor-jozwiak/send-rust) z rewizji `8bd4ccb0`. Autorzy oryginału są wymienieni w [CONTRIBUTORS](CONTRIBUTORS). Obowiązuje licencja [MPL 2.0](LICENSE).

Repozytorium `send-rs` ma własną gałąź `main`. Zachowuje historię zmian i licencję oryginału. Po publikacji ustaw `SEND_FOOTER_SOURCE_URL` na adres nowego repozytorium. Do tego czasu odsyłacz w stopce prowadzi do timvisee/send, jak w send.wojkas.pl.

## Start lokalny

Otwórz `send-rs.code-workspace` lub uruchom polecenia z katalogu projektu.

```sh
docker compose up -d --build
curl -f http://localhost:1444/__heartbeat__
```

Otwórz **[http://localhost:1444](http://localhost:1444)**. Wybierz plik lub przeciągnij kilka plików do okna. Po wysłaniu skopiuj cały adres wraz z fragmentem po znaku `#`. Odbiorca potrzebuje go do odszyfrowania danych. Domyślny limit przesyłki wynosi 1 GiB. Dostępne czasy ważności to godzina, dzień, 7 lub 30 dni. Domyślnie link pozwala na jedno pobranie i działa przez 24 godziny. Po ustawieniu hasła przekaż je osobnym kanałem.

Polecenie `docker compose stop` zatrzymuje usługi. Polecenie `docker compose start` je wznawia. Wolumeny `files` i `state` przechowują odpowiednio zaszyfrowane pliki oraz stan Valkey z AOF. Sam serwer WWW nasłuchuje na interfejsie lokalnym. Valkey pozostaje w sieci Compose.

## Kod

| Katalog | Odpowiedzialność |
| --- | --- |
| [crates/server](crates/server/src/main.rs) | Axum i Tokio, HTTP, WebSocket, konta, magazyn obiektów, wygasanie |
| [crates/protocol](crates/protocol/src/lib.rs) | Format rekordów Send v3, AES-128-GCM, HKDF, PBKDF2 i HMAC-SHA-256 |
| [crates/web](crates/web/src/lib.rs) | Rust kompilowany do WebAssembly, szyfrowanie w przeglądarce, ZIP, hasła, kod QR i lokalna historia |
| [static](static) | HTML, CSS, uruchomienie WASM i przekazanie strumienia do przeglądarki |
| [android](android/README.md), [ios](ios) | Natywne widoki Kotlin i Swift używające tego samego klienta WWW |

Klucz pliku powstaje w przeglądarce. Serwer odbiera szyfrogram, zaszyfrowane metadane i klucz uwierzytelniający. Zobacz [opis protokołu](docs/encryption.md). Historia w przeglądarce zawiera pełne linki i tokeny właściciela. Używaj zaufanego profilu przeglądarki.

Valkey obsługuje TTL metadanych, liczniki, kolejkę sprzątania i sesje. Serwer rezerwuje pobranie atomowo. Po przekazaniu ostatniego fragmentu do odpowiedzi zalicza transfer, a po wcześniejszym przerwaniu zwalnia rezerwację. Stan dotyczy przesłania danych przez serwer. Nie gwarantuje zapisania pliku na dysku odbiorcy. Serwer sprawdza kolejkę fizycznego usuwania co 5 sekund. Zachowuj kopie obu wolumenów razem.

## Konfiguracja

Dla własnej domeny ustaw `BASE_URL=https://send.example.org` i skonfiguruj reverse proxy z TLS i obsługą WebSocket pod `/api/ws`. Adres ma zawierać tylko protokół, host i ewentualny port. Serwer porównuje z nim nagłówek Origin. Poza localhost klient wymaga HTTPS.

Compose przekazuje zmienne wymienione w [docker-compose.yml](docker-compose.yml). Pozostałe dodaj do `services.send.environment` lub ustaw bezpośrednio w środowisku procesu Rust.

| Zmienne | Działanie |
| --- | --- |
| `VALKEY_URL` | Adres w formacie `redis://host:6379/0` lub `rediss://…` dla TLS. Nazwę schematu narzuca klient protokołu RESP. |
| `FILE_DIR` | Katalog danych, domyślnie `data` |
| `S3_BUCKET`, `S3_ENDPOINT`, `S3_USE_PATH_STYLE_ENDPOINT`, `GCS_BUCKET` | Alternatywny magazyn przez object_store. Ustaw poświadczenia dostawcy i wybierz jeden magazyn. |
| `MAX_FILE_SIZE`, `MAX_FILES_PER_ARCHIVE`, `MAX_ARCHIVES_PER_USER` | Domyślnie 1073741824 bajty, 64 pliki oraz 16 wpisów historii |
| `MAX_DOWNLOADS`, `DEFAULT_DOWNLOADS`, `DOWNLOAD_COUNTS` | Maksimum, wartość początkowa i lista opcji oddzielonych przecinkiem |
| `MAX_EXPIRE_SECONDS`, `DEFAULT_EXPIRE_SECONDS`, `EXPIRE_TIMES_SECONDS` | Analogicznie dla czasu ważności w sekundach |
| `ARCHIVE_NAME_PREFIX`, `ARCHIVE_NAME_TEMPLATE` | Nazwa ZIP, np. `{prefix}-{datetime}-{filename}` |
| `CUSTOM_LOCALE`, `CUSTOM_TITLE`, `CUSTOM_DESCRIPTION`, `SHOW_DELETE_CONFIRM`, `SEND_FOOTER_SOURCE_URL` | Ustawienia strony. Dla języka polskiego wpisz `pl`. |
| `FXA_URL`, `FXA_CLIENT_ID`, `FXA_KEY_SCOPE`, `FXA_REQUIRED` | Opcjonalne logowanie OAuth z PKCE, zwrot do `/oauth`. Wymaga dostawcy obsługującego weryfikację tokenu FxA. |

## Konta, historia i wygląd

[Konfiguracja Firefox Accounts i migracja danych](docs/accounts.md) opisuje wymagania dostawcy, przepływ kluczy, odświeżanie tokenów, odzyskiwanie historii i zgodność ze starszymi listami.

Interfejs zawiera wybór, przeciąganie i wklejanie plików lub tekstu, podgląd hasła, ograniczenia i anulowanie transferu, szczegóły archiwum, kopiowanie, kody QR oraz udostępnianie systemowe tam, gdzie jest dostępne. W historii sprawdzisz liczbę pobrań i czas pozostały do wygaśnięcia, zmienisz limit lub usuniesz plik. Przycisk ↻ wymusza odświeżenie.

Klient używa słowników Fluent z fallbackiem do en-US i trybu ciemnego według ustawień urządzenia. Do zmiany wyglądu służą zmienne `UI_COLOR_*`, `UI_CUSTOM_ASSETS_*` i `UI_CUSTOM_CSS`. Własny arkusz CSS udostępnij z tej samej domeny. Stopkę konfigurują `SEND_FOOTER_*_URL` i `CUSTOM_FOOTER_*`. Pola `SEND_*_NOTICE_HTML` przyjmują HTML od zaufanego administratora. Można włączyć `SHOW_THUNDERBIRD_SPONSOR` i ankietę `SURVEY_URL`. Pełna lista nazw jest w pliku Compose.

## Praca bez Dockera dla serwera WWW

Potrzebujesz stabilnego Rusta z rustup i uruchomionego Valkey. Poniższe polecenia zakładają wolny port 1443 oraz Valkey na porcie 6379.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
./build-web.sh
VALKEY_URL=redis://127.0.0.1:6379/ cargo run --locked
```

Uruchamiaj serwer z katalogu głównego projektu. Po zmianie kodu klienta ponownie wykonaj `./build-web.sh`. Po zmianie `static/index.html` przebuduj również serwer.

## Testy

[Wyniki pomiarów i procedura testowa](docs/performance.md) obejmują API, gotowość klienta i przesyłanie plików w Chromium.


```sh
cargo test --locked --workspace
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy -p send-web --target wasm32-unknown-unknown -- -D warnings
```

Testy integracyjne wymagają działającej instancji z domyślnymi limitami i Node.js 22.15+ z WebSocket. Testy przeglądarkowe wymagają także programu unzip. Aplikacja działa bez Node.js.

```sh
npm ci --prefix tests
(cd tests && npx playwright install chromium)
export BASE_URL=http://localhost:1444  # Docker Compose, dla serwera natywnego użyj portu 1443
node tests/layout.mjs
BROWSER=1 node tests/api.mjs
node tests/browser.mjs
NO_STREAMS=1 node tests/browser.mjs
node tests/interrupted.mjs
```

Dodatkowe testy uruchamiają własne serwery na portach 18446–18448 oraz lokalny symulator dostawcy. Użyj osobnej bazy testowej Valkey. Testy wymagają wcześniej zbudowanego klienta WASM.

```sh
cargo build --locked
export VALKEY_URL=redis://127.0.0.1:6379/1
export FILE_DIR="$(mktemp -d)"
node tests/accounts.mjs
node tests/sync.mjs
node tests/ui.mjs
```

## Zakres migracji

- Zaszyfrowaną historię zweryfikowano w dwóch profilach Chromium z lokalnym symulatorem FxA, w tym przy jednoczesnych zapisach i niepełnym szyfrogramie. Bez konfiguracji FxA działa tryb anonimowy. Port nie wysyła telemetrii do Sentry.
- Przeglądarki z obsługą przekazywania strumieni do service workera zapisują odszyfrowane dane i archiwa ZIP na bieżąco. W pozostałych przeglądarkach wynik powstaje jako Blob. Dla plików powyżej 256 MiB klient wyświetla wtedy ostrzeżenie.
- Nie wykonano migracji istniejącej produkcyjnej bazy. Przed podłączeniem starych danych sprawdź ich kopię i retencję według instrukcji w dokumencie o kontach.
- Testy obejmują lokalny magazyn, Valkey, Chromium i symulator OAuth. S3, GCS, produkcyjny FxA i pełna zgodność z ffsend wymagają osobnej weryfikacji.
- Android wymaga adresu zaufanej instancji HTTPS. Dla iOS ustaw ten sam `SendOrigin` w obu plikach Info.plist i skonfiguruj podpis w Xcode. Klienci mobilni ładują moduł WASM z serwera. APK debug zbudowano bez testu na telefonie. Projektu iOS nie skompilowano na Linuksie.
