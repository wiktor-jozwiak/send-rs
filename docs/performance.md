# Send RS · pomiary lokalne

Wersja release w Docker Compose na AMD Ryzen 7 5700X, lokalny dysk, Valkey 8.1.13, Chromium 161.0.8219.4 w trybie headless i Node 26.15.0. Klient i serwer działały na jednym komputerze przez HTTP na localhost. Pomiar obejmuje koszty przeglądarki i automatyzacji. Nie uwzględnia internetu, TLS, zdalnego magazynu ani logowania FxA.

## Transfer przez interfejs

| Plik | Wysyłanie, mediana | Prędkość | Pobieranie, mediana | Prędkość |
| --- | ---: | ---: | ---: | ---: |
| 1 MiB | 53 ms | 18,8 MiB/s | 60 ms | 16,8 MiB/s |
| 32 MiB | 1031 ms | 31,0 MiB/s | 828 ms | 38,6 MiB/s |

Dla każdego rozmiaru wykonano jedną próbę rozgrzewkową i siedem mierzonych. Wysyłanie trwa od uruchomienia przycisku do uzyskania linku, włącznie z szyfrowaniem. Pobieranie trwa od uruchomienia przycisku na przygotowanej stronie odbiorcy do zapisu odszyfrowanego pliku przez Chromium za pomocą service workera. Po pomiarze każdy plik porównano bajt po bajcie z losowym oryginałem. Wszystkie porównania były zgodne.

## Responsywność

Mediana czasu od rozpoczęcia nawigacji do pojawienia się aktywnego pola wyboru pliku wyniosła **60 ms** w 15 nowych kontekstach uruchomionej przeglądarki. Pomiar nie obejmuje startu procesu Chromium ani oczekiwania na pobranie wszystkich fontów.

| GET /config | Żądania/s | Mediana | p95 |
| --- | ---: | ---: | ---: |
| 1 klient | 3038 | 0,30 ms | 0,51 ms |
| 8 równoległych klientów | 5445 | 1,38 ms | 2,15 ms |

Każda seria obejmuje 1000 żądań po rozgrzewce, wraz z odczytem JSON przez Node. Te wyniki dotyczą lekkiego endpointu konfiguracji. Nie określają liczby jednoczesnych transferów ani maksymalnej wydajności serwera. To punkt odniesienia dla kolejnych wersji Rust. Wersja Node nie była mierzona.

## Powtarzanie pomiaru

Użyj osobnej, lokalnej instancji z domyślnym limitem jednego pobrania. Test tworzy rzeczywiste pliki i linki. Po przerwaniu testu niedokończone transfery mogą pozostać do wygaśnięcia.

```sh
docker compose up -d --build
npm ci --prefix tests
(cd tests && npx playwright install chromium)
BASE_URL=http://localhost:1444 node tests/bench.mjs > wynik.json
```

[Surowe wyniki](benchmark.json)
