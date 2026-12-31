# Send w Rust i Valkey

Send tworzy wygasające linki do zaszyfrowanych plików. Ten port bazuje na społecznościowej wersji Firefox Send z repozytorium [wiktor-jozwiak/send-rust](https://github.com/wiktor-jozwiak/send-rust) z rewizji `8bd4ccb0`. Autorzy oryginału są wymienieni w [CONTRIBUTORS](CONTRIBUTORS). Obowiązuje licencja [MPL 2.0](LICENSE).

## Start lokalny

Otwórz `send-rust.code-workspace` lub uruchom polecenia z katalogu projektu.

```sh
docker compose up -d --build
curl -f http://localhost:1443/__heartbeat__
```

Otwórz **[http://localhost:1443](http://localhost:1443)**. Wybierz plik lub przeciągnij kilka plików do okna. Po wysłaniu skopiuj cały adres wraz z fragmentem po znaku `#`. Odbiorca potrzebuje go do odszyfrowania danych. Domyślnie link pozwala na jedno pobranie i działa przez 24 godziny. Po ustawieniu hasła przekaż je osobnym kanałem.

Polecenie `docker compose stop` zatrzymuje usługi. Polecenie `docker compose start` je wznawia. Wolumeny `files` i `state` przechowują odpowiednio zaszyfrowane pliki oraz stan Valkey z AOF. Sam serwer WWW nasłuchuje na interfejsie lokalnym. Valkey pozostaje w sieci Compose.

## Kod

| Katalog | Odpowiedzialność |
| --- | --- |
| [crates/server](crates/server/src/main.rs) | Axum i Tokio, HTTP, WebSocket, konta, magazyn obiektów, wygasanie |
| [crates/protocol](crates/protocol/src/lib.rs) | Format rekordów Send v3, AES-128-GCM, HKDF, PBKDF2 i HMAC-SHA-256 |
| [crates/web](crates/web/src/lib.rs) | Rust kompilowany do WebAssembly, szyfrowanie w przeglądarce, ZIP, hasła, kod QR i lokalna historia |
| [static](static) | HTML, CSS i uruchomienie modułu WASM |
| [android](android/README.md), [ios](ios) | Natywne widoki Kotlin i Swift używające tego samego klienta WWW |

Klucz pliku powstaje w przeglądarce. Serwer odbiera szyfrogram, zaszyfrowane metadane i klucz uwierzytelniający. Zobacz [opis protokołu](docs/encryption.md). Historia w przeglądarce zawiera pełne linki i tokeny właściciela. Używaj zaufanego profilu przeglądarki.

Valkey obsługuje TTL metadanych, liczniki, kolejkę sprzątania i sesje. Skrypt Lua atomowo sprawdza aktualność podpisanego wyzwania i rozlicza pobranie. **Rozpoczęte pobranie zużywa limit także po zerwaniu połączenia.** Ostatnie pobranie lub usunięcie linku blokuje kolejne żądania od razu. Serwer sprawdza kolejkę fizycznego usuwania co 5 sekund. Zachowuj kopie obu wolumenów razem.

## Konfiguracja

Dla własnej domeny ustaw `BASE_URL=https://send.example.org` i skonfiguruj reverse proxy z TLS i obsługą WebSocket pod `/api/ws`. Adres ma zawierać tylko protokół, host i ewentualny port. Serwer porównuje z nim nagłówek Origin. Poza localhost klient wymaga HTTPS.

Compose przekazuje zmienne wymienione w [docker-compose.yml](docker-compose.yml). Pozostałe dodaj do `services.send.environment` lub ustaw bezpośrednio w środowisku procesu Rust.

| Zmienne | Działanie |
| --- | --- |
| `VALKEY_URL` | Adres w formacie `redis://host:6379/0` lub `rediss://…` dla TLS. Nazwę schematu narzuca klient protokołu RESP. |
| `FILE_DIR` | Katalog danych, domyślnie `data` |
| `S3_BUCKET`, `S3_ENDPOINT`, `S3_USE_PATH_STYLE_ENDPOINT`, `GCS_BUCKET` | Alternatywny magazyn przez object_store. Ustaw poświadczenia dostawcy i wybierz jeden magazyn. |
| `MAX_FILE_SIZE`, `MAX_FILES_PER_ARCHIVE`, `MAX_ARCHIVES_PER_USER` | Domyślnie 2684354560 bajtów, 64 pliki oraz 16 wpisów historii |
| `MAX_DOWNLOADS`, `DEFAULT_DOWNLOADS`, `DOWNLOAD_COUNTS` | Maksimum, wartość początkowa i lista opcji oddzielonych przecinkiem |
| `MAX_EXPIRE_SECONDS`, `DEFAULT_EXPIRE_SECONDS`, `EXPIRE_TIMES_SECONDS` | Analogicznie dla czasu ważności w sekundach |
| `ARCHIVE_NAME_PREFIX`, `ARCHIVE_NAME_TEMPLATE` | Nazwa ZIP, np. `{prefix}-{datetime}-{filename}` |
| `CUSTOM_LOCALE`, `CUSTOM_TITLE`, `CUSTOM_DESCRIPTION`, `SHOW_DELETE_CONFIRM`, `SEND_FOOTER_SOURCE_URL` | Ustawienia strony. Dla języka polskiego wpisz `pl`. |
| `FXA_URL`, `FXA_CLIENT_ID`, `FXA_KEY_SCOPE`, `FXA_REQUIRED` | Opcjonalne logowanie OAuth z PKCE, zwrot do `/oauth`. Wymaga dostawcy obsługującego weryfikację tokenu FxA. |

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
BROWSER=1 node tests/api.mjs
node tests/browser.mjs
```

Test logowania uruchamia lokalny symulator dostawcy oraz własny serwer na porcie 18446. Użyj osobnej bazy testowej Valkey.

```sh
cargo build --locked
VALKEY_URL=redis://127.0.0.1:6379/1 node tests/accounts.mjs
```

## Zakres migracji

- Do wdrożenia użyj nowej bazy Valkey i katalogu danych. Port nie wykonuje migracji istniejących danych Redis ani list zapisanych w starym kliencie.
- Klient pobiera dane strumieniowo i składa wynik z obiektów Blob. Przy bardzo dużych plikach obowiązują ograniczenia pamięci i rozmiaru Blob przeglądarki. Nie przeniesiono zapisu przez stary service worker.
- Historia pozostaje lokalna. API list kont działa, ale interfejs nie synchronizuje ich pomiędzy urządzeniami. Sesje OAuth trwają maksymalnie godzinę. Nie przeniesiono odświeżania sesji, telemetrii, eksperymentów ani wszystkich opcji wyglądu i pełnego formatowania Fluent.
- Testy obejmują lokalny magazyn, Valkey, Chromium i symulator OAuth. S3, GCS, produkcyjny FxA i pełna zgodność z ffsend wymagają osobnej weryfikacji.
- Android wymaga adresu zaufanej instancji HTTPS. Dla iOS ustaw ten sam `SendOrigin` w obu plikach Info.plist i skonfiguruj podpis w Xcode. Klienci mobilni ładują moduł WASM z serwera. APK debug zbudowano bez testu na telefonie. Projektu iOS nie skompilowano na Linuksie.
