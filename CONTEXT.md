# Rust Browser — řídicí plán a trvalý kontext

## Cíl

Budovat postupně bezpečný, výkonný a testovatelný prohlížeč. Nesmíme tvrdit, že software je 100% bezpečný, bez exploitů, nejrychlejší na světě nebo načte každou stránku. Výkon a kompatibilitu měřit na konkrétních testech a stránkách.

## Kritická rozhodnutí o architektuře

- `boa_engine` je existující JavaScript engine. Jeho použití znamená, že JS engine není celý napsán od nuly. Zpočátku ho lze použít jako kompatibilní referenční/runtime vrstvu; vlastní Lexer → AST → Bytecode VM musí být samostatná komponenta, pokud se tento cíl zachová.
- Cranelift není automatický JIT plugin pro Boa. Integrace Boa s Cranelift je samostatný výzkumný úkol a nesmí se označovat za hotovou, dokud neexistuje prototyp, testy a měření.
- Cíl porazit V8/Chromium/Blink nebo jiné prohlížeče není slib. Před jakýmkoli tvrzením je nutná reprodukovatelná sada benchmarků na stejném hardwaru, nastavení a verzích.
- Vykreslovací jádro `servo` nebo `blitz` je existující software, nikoli vlastní renderer. Před integrací ověřit platformní podporu, licenční podmínky, bezpečnost a skutečnou kompatibilitu.
- `unsafe` v našem kódu zakazovat, pokud není nezbytné, úzce izolované, zdůvodněné invarianty a pokryté testy. Závislosti mohou interně používat `unsafe`; prověřovat je samostatně.

## Pořadí práce

1. U každého běhu nejdřív přečti `LAST_ERROR.log`, pokud existuje, a oprav jeho první nevyřešenou příčinu.
2. Projdi `BENCHMARKS.md`; vybírej nejpomalejší měřenou část, ne odhad.
3. Vyber jeden malý dokončitelný úkol. Nepřepisuj nesouvisející moduly.
4. Přidej korektnostní testy a benchmark pro nový výkonnostně kritický modul.
5. Spusť formatting, Clippy, testy a benchmarky. Aktualizuj stav jen po úspěšné validaci.
6. Nikdy neupravuj workflow, tajné údaje, benchmark reference ani testy s cílem obejít kontrolu.

## Bezpečnostní a výkonová pravidla

- Nedůvěryhodný HTML, CSS, JavaScript a síťová data mají limity délky, hloubky, času a alokací.
- Zero-copy používat, jen pokud jsou vlastnictví a životnosti bezpečné a API zůstává srozumitelné.
- SIMD používat jen s korektní fallback cestou a testy ekvivalence.
- Neobcházet OS, GPU nebo ovladačové bezpečnostní hranice.
- Cookies a úložiště izolovat podle originu/partition key. Třetí strany blokovat ve výchozím nastavení, s jasným uživatelským nastavením.
- Síťový filtr musí mít testy falešně pozitivních i falešně negativních případů. UTM parametry odstraňovat pouze z explicitního seznamu a zachovat význam URL.
- DoH musí ověřovat TLS a nesmí potichu přecházet na nešifrované DNS.
- Při selhání testů/benchmarků zahodit neověřený kód a zachovat diagnostiku v `LAST_ERROR.log`.

## Milníky

- [x] Cargo scaffold a Criterion baseline
- [ ] Zkontrolovat závislosti a sestavení Boa/Cranelift na stabilním Rustu
- [ ] JavaScript lexer s rozsahy zdrojového textu
- [ ] AST a parser pro malou dokumentovanou podmnožinu jazyka
- [ ] Bytecode compiler a bezpečná VM
- [ ] Ověřit proveditelnost integrace Cranelift; oddělit od VM
- [ ] HTML tokenizer/parser s limity a testy
- [ ] CSS tokenizer/parser a selektory
- [ ] Síťový filtr a bezpečné čištění tracking parametrů
- [ ] DoH s ověřením TLS a definovaným chováním při chybě
- [ ] Izolované cookie úložiště
- [ ] Přístupné UI, nastavení, překlad, zoom a hledání
- [ ] Platformní buildy a bezpečnostní review

## Stav

`BENCHMARKS.md` obsahuje základní měření. Úspěšný stav se přijímá pouze po průchodu kontrolami workflow. Při neúspěšném běhu workflow vrací zdrojový kód na commit před AI změnou a zachová diagnostický log.
