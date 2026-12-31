# Usuwanie przesyłki

Właściciel może użyć przycisku usuwania w historii wysłanych plików. Operator instancji powinien potwierdzić identyfikator przesyłki w ścieżce /download/ i nie przekazywać fragmentu URL z kluczem.

Usunięcie właściwego rekordu metadanych w Valkey blokuje nowe pobrania. Wpis o tym samym identyfikatorze w zbiorze uporządkowanym send:cleanup wyznacza termin fizycznego usunięcia szyfrogramu. Aby przyspieszyć sprzątanie, operator może w tej samej transakcji ustawić wynik istniejącego wpisu kolejki na zero. Nie usuwaj całej kolejki. Sprawdź też politykę kopii zapasowych magazynu danych.
