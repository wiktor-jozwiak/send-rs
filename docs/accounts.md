# Konta i synchronizacja

## Konfiguracja dostawcy

Bez danych dostawcy aplikacja działa anonimowo. Aby włączyć konta, zarejestruj aplikację OAuth typu public client z PKCE S256 i adresem zwrotnym odpowiadającym dokładnie `BASE_URL/oauth`. Wymagany jest dostawca zgodny z Firefox Accounts, w tym obsługa kluczy zakresu. Sam standard OIDC nie dostarcza klucza do historii Send.

Przykład zmiennych dla Compose z przykładowymi adresami zarezerwowanymi dla dokumentacji

```dotenv
BASE_URL=https://send.example.org
FXA_URL=https://accounts.example.org
FXA_CLIENT_ID=identyfikator-nadany-przez-dostawce
FXA_KEY_SCOPE=https://identity.mozilla.com/apps/send
FXA_REQUIRED=false
```

Wstaw właściwe wartości do lokalnego pliku `.env` i wykonaj `docker compose up -d`. Ustawienie `FXA_REQUIRED=true` wymaga konta przy przesyłaniu i zmianie limitów. Odbiorcy z linkiem nadal mogą pobierać bez konta. Aplikacja używa adresów zwróconych przez `/.well-known/openid-configuration` i zgodnie z pierwowzorem uzyskuje adres weryfikacji tokenu przez zastąpienie `jwks` przez `verify` w `jwks_uri`. Dostawca powinien zwracać identyfikator użytkownika i zakres uprawnień, a na żądanie z `keys_jwk` zwracać `keys_jwe` przy wymianie kodu. W konfiguracji produkcyjnej użyj HTTPS.

Włączenie kont nie jest równoznaczne z dostępnością usługi Mozilla dla konkretnej instancji. Testy korzystają z lokalnego symulatora. Działanie skonfigurowanego dostawcy można sprawdzić, logując to samo konto w dwóch oddzielnych profilach przeglądarki. Po przesłaniu pliku w pierwszym odśwież listę przyciskiem ↻ w drugim i porównaj linki. Sprawdź zmianę limitu, pobranie i usunięcie pliku. Zwykłe wylogowanie usuwa lokalne wpisy konta i klucz synchronizacji, a zaszyfrowana lista pozostaje dostępna po ponownym zalogowaniu.

## Przepływ danych

1. Przeglądarka generuje parę kluczy P-256. Prywatna część zostaje w sessionStorage na czas logowania. Serwer wiąże losowy stan OAuth i weryfikator PKCE z jednorazową transakcją w Valkey na pięć minut.
2. Po zwrocie kodu serwer weryfikuje tożsamość, pobiera profil i ustawia ciasteczko sesji HttpOnly z SameSite=Lax. Przy HTTPS ustawia również Secure. Tokeny pozostają w Valkey. Sesja z tokenem odświeżania może działać do 30 dni. Bez niego kończy się wraz z ważnością tokenu dostępu. Wylogowanie usuwa sesję i próbuje odwołać tokeny u dostawcy.
3. Klient otwiera pakiet JWE ECDH-ES/A256GCM i wyprowadza 16-bajtowy klucz przez HKDF-SHA-256 z etykietą `fileList`. Identyfikator listy to pierwszych 16 znaków zakodowanego w base64url skrótu SHA-256 klucza. Przeglądarka szyfruje wpisy w formacie rekordów Send v3 z nową solą przy każdym zapisie.
4. Klient odczytuje listę przy starcie, po operacjach na plikach, przy powrocie do okna i co dwie minuty. Łączy wpisy według identyfikatora, sprawdza aktualny stan każdego pliku przez API właściciela i usuwa wygasłe pozycje. Zapis warunkowy używa ETag oraz If-Match lub If-None-Match. Po konflikcie klient pobiera i scala listę ponownie. Odczyt uszkodzonej listy zatrzymuje jej zapis.
5. Przy pierwszym logowaniu aktywne przesyłki anonimowe z tej przeglądarki dołączają do konta. Lista zawiera pełne linki z kluczami i tokeny właściciela. Nie podawaj dostępu do swojego profilu przeglądarki ani magazynu Valkey osobom postronnym.

## Przejście z wersji Node

Pracuj na kopii danych. Zachowaj domenę, port, konta, zakres kluczy i magazyn zaszyfrowanych obiektów. Przeniesienie metadanych Redis do Valkey z zachowaniem TTL oraz skopiowanie magazynu wymaga operacji administratora. Nie uruchamiaj dwóch niezależnych procesów zapisujących jednocześnie do tego samego zestawu danych podczas przełączenia.

Serwer odczytuje stary prefiks nazw obiektów i rekordy `filelist-…` po udostępnieniu tych danych. Przy synchronizacji przenosi zaszyfrowaną listę do nowego formatu przechowywania w Valkey. Klient rozpoznaje wpisy localStorage o identyfikatorach szesnastkowych oraz format z pierwszej wersji portu Rust. Przeglądarki izolują localStorage pomiędzy różnymi adresami źródłowymi. Zmiana domeny może także uniemożliwić otwarcie starszych linków chronionych hasłem, ponieważ ich pełny adres jest częścią parametrów PBKDF2.

Brak klucza po zalogowaniu powoduje komunikat o problemie synchronizacji. Sprawdź przyznany zakres, obsługę `keys_jwe` i dostęp przeglądarki do localStorage oraz sessionStorage. Nie usuwaj historii przy diagnozowaniu błędu. Zaimportowane obiekty, których nikt nie otworzył po migracji, wymagają osobnego sprawdzenia retencji w poprzednim magazynie.
