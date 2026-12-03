use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn ascii_scan(c: &mut Criterion) {
    let input = b"let answer = 42; const label = \"baseline\";";
    c.bench_function("baseline/ascii_byte_scan", |b| {
        b.iter(|| {
            black_box(input)
                .iter()
                .filter(|byte| byte.is_ascii())
                .count()
        })
    });
}

criterion_group!(benches, ascii_scan);
criterion_main!(benches);
