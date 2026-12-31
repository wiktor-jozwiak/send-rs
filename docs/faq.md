# Pytania o Send

## Jak duży plik można wysłać?

Domyślny limit to 2,5 GiB dla całej przesyłki. Administrator ustala go w MAX_FILE_SIZE. Przeglądarki bez strumieniowego zapisu przez service workera muszą mieć zasoby na utworzenie końcowego pliku Blob i ewentualnego ZIP.

## Czego wymaga przeglądarka?

Klient wymaga WebAssembly, modułów JavaScript, WebSocket i strumieni Fetch. Używaj HTTPS lub localhost. Mały skrypt startowy ładuje moduł WebAssembly wygenerowany z kodu Rust.

## Dlaczego link wygasł?

Link traci ważność po upływie ustawionego czasu, wyczerpaniu pobrań lub usunięciu przez właściciela. W trakcie przesyłania serwer rezerwuje jedno pobranie. Po przekazaniu ostatniej części danych do odpowiedzi zwiększa licznik. Jeśli wcześniej wykryje przerwanie transferu, zwalnia rezerwację. Wyświetlenie metadanych nie zużywa limitu.

## Czy można odzyskać zgubiony klucz?

Klucz znajduje się po znaku # w adresie. Serwer go nie przechowuje. Sprawdź historię na urządzeniu nadawcy lub poproś o ponowne wysłanie pliku.
