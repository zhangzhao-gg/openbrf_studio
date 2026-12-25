/*
 * [INPUT]: 一组互不依赖的任务
 * [OUTPUT]: 与输入同序的结果
 * [POS]: 资源包读取与摘要计算共用的线程分配
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use std::{
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    thread,
};

pub(crate) fn map<'a, T: Sync, R: Send + Sync>(
    items: &'a [T],
    work: impl Fn(&'a T) -> R + Sync,
) -> Vec<R> {
    let slots: Vec<OnceLock<R>> = items.iter().map(|_| OnceLock::new()).collect();
    let next = AtomicUsize::new(0);
    let worker = || {
        loop {
            let i = next.fetch_add(1, Relaxed);
            let Some(item) = items.get(i) else { return };
            let _ = slots[i].set(work(item));
        }
    };
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(items.len());
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(worker);
        }
    });
    slots
        .into_iter()
        .map(|slot| slot.into_inner().expect("每个任务都已执行"))
        .collect()
}

#[test]
fn keeps_input_order() {
    let items: Vec<usize> = (0..100).collect();
    let doubled: Vec<usize> = items.iter().map(|n| n * 2).collect();
    assert_eq!(map(&items, |n| n * 2), doubled);
    assert!(map(&[] as &[u8], |n| *n).is_empty());
}
