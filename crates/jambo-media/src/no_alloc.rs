//! Nos testes, prova que a thread do som não pede nem devolve memória.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

thread_local! {
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u32> = const { Cell::new(0) };
}

struct Counting;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn count() {
    if WATCHING.get() {
        COUNT.set(COUNT.get() + 1);
    }
}

// SAFETY: só conta e repassa pro alocador do sistema.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count();
        System.dealloc(pointer, layout);
    }
}

/// Roda `work` e falha se ele mexeu na memória.
pub fn check<T>(work: impl FnOnce() -> T) -> T {
    COUNT.set(0);
    WATCHING.set(true);
    let result = work();
    WATCHING.set(false);
    assert_eq!(COUNT.get(), 0, "a thread do som mexeu na memória");
    result
}

#[test]
fn o_contador_ve_uma_alocacao() {
    let caught = std::panic::catch_unwind(|| check(|| std::hint::black_box(vec![1_u8; 10])));
    assert!(caught.is_err());
}
