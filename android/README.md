# Send na Androidzie

Aplikacja otwiera klienta Rust/WASM w systemowym WebView. Przy pierwszym uruchomieniu podaj adres własnej zaufanej instancji HTTPS bez ścieżki. Zmiana adresu wymaga wyczyszczenia danych aplikacji. Wysyłając plik z systemowego menu udostępniania, dotknij przycisku wyboru plików w Send, aby go wczytać.

Budowa wymaga JDK 17 i Android SDK 36. Ustaw ANDROID_HOME i wykonaj w tym katalogu `./gradlew :app:assembleDebug`. APK znajdziesz w `app/build/outputs/apk/debug/`.
