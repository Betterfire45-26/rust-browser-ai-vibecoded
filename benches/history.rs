use criterion::{black_box, criterion_group, criterion_main, Criterion};
use rust_browser::history::{HistoryLimits, HistoryManager, VisitKind};
use rust_browser::navigation::{resolve_address_input, AddressBarAction, ValidatedUrl};

fn sample_urls(count: usize) -> Vec<ValidatedUrl> {
    (0..count)
        .map(|i| {
            let raw = if i % 10 == 0 {
                format!("https://rust-lang.org/docs/guide-{i}")
            } else {
                format!("https://site-{}.example.com/page/{i}", i % 50)
            };
            match resolve_address_input(&raw).expect("valid sample URL") {
                AddressBarAction::Navigate(url) => url,
                AddressBarAction::Search(_) => panic!("expected URL"),
            }
        })
        .collect()
}

fn history_benchmarks(c: &mut Criterion) {
    let urls = sample_urls(1_000);
    let mut manager = HistoryManager::with_limits(HistoryLimits {
        max_entries: 2_000,
        max_search_results: 50,
    })
    .expect("valid limits");

    for (idx, url) in urls.iter().enumerate() {
        let title = format!("Page Title {idx}");
        manager
            .record_visit(
                url.clone(),
                Some(&title),
                (idx as u64 + 1) * 100,
                VisitKind::Link,
                false,
            )
            .expect("valid visit");
    }

    // Correctness checked outside the timed loop per BENCHMARKS.md.
    let initial_hits = manager.search("rust-lang", 50).expect("search ok");
    assert_eq!(initial_hits.len(), 50);

    c.bench_function("history/search_1000_entries", |b| {
        b.iter(|| {
            manager
                .search(black_box("rust-lang"), black_box(50))
                .expect("search ok")
                .len()
        })
    });

    c.bench_function("history/record_revisit_1000_entries", |b| {
        let target = urls[500].clone();
        let mut ts = 200_000_u64;
        b.iter(|| {
            ts += 1;
            manager
                .record_visit(
                    black_box(target.clone()),
                    Some("Updated Title"),
                    ts,
                    VisitKind::Reload,
                    false,
                )
                .expect("revisit ok")
        })
    });
}

criterion_group!(benches, history_benchmarks);
criterion_main!(benches);
