//! Nada aloca depois de `new` no `Spatializer`: ligar, desligar, fade, silêncio, sinal inválido, 7.1 e
//! Super Stereo. Arquivo próprio porque `#[global_allocator]` vale para o binário inteiro.

mod common;

use common::FS;
use ressoa_dsp::Spatializer;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn bump() {
    // `try_with` evita pânico se a thread já estiver encerrando o armazenamento local.
    let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
}

// SAFETY: delega todas as operações ao alocador do sistema, sem alterar layouts nem ponteiros.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        bump();
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        bump();
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        bump();
        System.realloc(ptr, layout, new_size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        bump();
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn allocations() -> usize {
    ALLOCS.with(Cell::get)
}

fn pseudo(n: usize, seed: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (((i * 7919 + seed * 104_729) % 2001) as f32 / 1000.0 - 1.0) * 0.5)
        .collect()
}

#[test]
fn spatial_never_allocates_after_new() {
    let mut surround = Spatializer::surround(8, 0x63F, FS).unwrap();
    let mut stereo = Spatializer::stereo(FS).unwrap();
    let frames = 1500; // maior que um pedaço interno: exercita a divisão em pedaços
    let loud8 = pseudo(8 * frames, 1);
    let zeros8 = vec![0.0; 8 * frames];
    let mut bad8 = loud8.clone();
    bad8[77] = f32::NAN;
    let mut dry = vec![0.0; 2 * frames];
    let mut buf = pseudo(2 * frames, 2);

    let before = allocations();
    let mut faults = 0;
    surround.set(true);
    stereo.set(true);
    for k in 0..40 {
        let silent = k % 5 == 4;
        let input = if silent { &zeros8 } else { &loud8 };
        faults += surround.run(input, &mut dry, silent);
        faults += stereo.run_inplace(&mut buf);
        if k == 10 {
            faults += surround.run(&bad8, &mut dry, false);
        }
        if k % 13 == 12 {
            let on = k % 2 == 0;
            surround.set(on);
            stereo.set(on);
        }
    }
    surround.set(false);
    stereo.set(false);
    for _ in 0..6 {
        faults += surround.run(&loud8, &mut dry, false);
        faults += stereo.run_inplace(&mut buf);
    }
    std::hint::black_box((&dry, &buf));
    let after = allocations();
    assert_eq!(
        after - before,
        0,
        "o caminho de tempo real alocou {} vez(es)",
        after - before
    );
    assert_eq!(faults, 1, "só o pacote com NaN conta como falha");
}
