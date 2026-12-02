use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn byte_scan_baseline(c: &mut Criterion) {
    let input = b"let answer = 42;";
    c.bench_function("baseline/byte_scan", |b| {
        b.iter(|| black_box(input).iter().filter(|byte| byte.is_ascii()).count())
    });
}

criterion_group!(benches, byte_scan_baseline);
criterion_main!(benches);
