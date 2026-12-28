//! Sonde jetable utilisée uniquement pour la recette du comparateur.
use std::{
    hint::black_box,
    io,
    sync::atomic::{AtomicU8, Ordering},
    time::{Duration, Instant},
};

static STATE: AtomicU8 = AtomicU8::new(0);

fn sum(pixels: &[u8]) -> u64 {
    black_box(pixels).iter().map(|&v| u64::from(v)).sum()
}

fn main() {
    let pixels: Vec<u8> = (0..4096 * 4096).map(|i| i as u8).collect();
    println!("READY {}", sum(&pixels));
    std::thread::spawn(|| {
        for line in io::stdin().lines().map_while(Result::ok) {
            match line.as_str() {
                "play" => STATE.store(1, Ordering::Release),
                "pause" => STATE.store(0, Ordering::Release),
                _ => break,
            }
        }
        STATE.store(2, Ordering::Release);
    });
    let begin = Instant::now();
    let mut frames = 0u32;
    for tick in 1..=800 {
        match STATE.load(Ordering::Acquire) {
            1 => {
                for _ in 0..4 {
                    assert_eq!(sum(&pixels), 2_139_095_040);
                }
                frames += 1;
            }
            2 => break,
            _ => {}
        }
        std::thread::sleep(
            (begin + Duration::from_millis(tick * 125)).saturating_duration_since(Instant::now()),
        );
    }
    println!("{frames}");
}
