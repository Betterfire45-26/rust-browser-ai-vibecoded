# Projekt: Rust Browser & Custom JS Engine

## Cíl projektu
Vytvořit modulární prohlížeč v čistém Rustu bez závislosti na Electronu.
1. Fáze: Základní kostra vlastního JavaScript enginu (Lexer, Parser, AST, Bytecode VM) v čistém Rustu.
2. Fáze: Síťový modul (blokování trackerů, odstraňování UTM parametrů, podpora DoH DNS jako AdGuard/Quad9).
3. Fáze: Izolace cookies po doménách a vykreslovací vrstva s UI.

## Aktuální stav
- [ ] Inicializace Cargo projektu (`cargo init`)
- [ ] Základní Lexer pro JavaScript (tokenizace čísel, řetězců, klíčových slov)
- [ ] Základní Parser a AST
- [ ] Jednoduchý interpret / VM pro základní aritmetiku a proměnné

## Instrukce pro AI agenta při každém spuštění
1. Přečti tento soubor a zkontroluj existující kód ve složce `src/`.
2. Vyber první nesplněný úkol ze sekce Aktuální stav.
3. Implementuj ho v čistém Rustu (bez `unsafe` bloků, pokud nejsou nezbytné).
4. Spusť `cargo test` a oprav případné chyby kompilace.
5. Aktualizuj tento soubor `CONTEXT.md` (odškrtni hotové úkoly a popiš další krok).
