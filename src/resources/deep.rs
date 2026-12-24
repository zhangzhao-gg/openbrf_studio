/*
 * [INPUT]: 当前 Catalog、BRF 记录范围和唯一贴图路径
 * [OUTPUT]: 按原索引排序的解码异常、可取消的进度及当前索引内的成功记录
 * [POS]: 深度检查的文件分组与并行解码，供 checks 汇总
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use crate::{Catalog, Entry, dds::Surface};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    ops::Range,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::SystemTime,
};

#[derive(Default)]
pub struct Scan {
    cancelled: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    reused: AtomicUsize,
}

impl Scan {
    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    pub fn progress(&self) -> Value {
        json!({"done":self.done.load(Relaxed), "total":self.total.load(Relaxed),
            "reused": self.reused.load(Relaxed)})
    }

    pub(super) fn active(&self) -> Result<()> {
        ensure!(!self.cancelled.load(Relaxed), "检查已取消");
        Ok(())
    }
}

#[derive(PartialEq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    #[cfg(windows)]
    created: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn stamp(path: &Path) -> Option<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let m = path.metadata().ok()?;
    Some(Stamp {
        size: m.len(),
        modified: m.modified().ok()?,
        #[cfg(windows)]
        created: m.created().ok()?,
        #[cfg(unix)]
        identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
    })
}

// 每个 Catalog 独享，槽位按固定的资源顺序分配。重建索引即清空。
#[derive(Default)]
pub(crate) struct CheckCache(Mutex<Vec<Option<Stamp>>>);

#[derive(Clone, Copy)]
enum Kind {
    Mesh,
    Texture,
    Animation,
}

struct Job<'a> {
    kind: Kind,
    path: &'a Path,
    ids: Range<usize>,
    errors: Vec<Value>,
}

fn archives<'a, T>(c: &'a Catalog, records: &[Entry<T>], kind: Kind, jobs: &mut Vec<Job<'a>>) {
    let mut start = 0;
    for group in records.chunk_by(|a, b| a.source == b.source) {
        let end = start + group.len();
        let path = &c.summary.archives[group[0].source].path;
        jobs.push(Job {
            kind,
            path,
            ids: start..end,
            errors: vec![],
        });
        start = end;
    }
}

fn jobs(c: &Catalog) -> Vec<Job<'_>> {
    let mut jobs = Vec::new();
    archives(c, &c.meshes, Kind::Mesh, &mut jobs);
    let mut seen = HashSet::new();
    for (i, image) in c.images.iter().enumerate() {
        if let Some(path) = &image.path
            && seen.insert(path)
        {
            jobs.push(Job {
                kind: Kind::Texture,
                path,
                ids: i..i + 1,
                errors: vec![],
            });
        }
    }
    archives(c, &c.animations, Kind::Animation, &mut jobs);
    jobs
}

impl Job<'_> {
    fn decode(&self, c: &Catalog, i: usize) -> Option<Value> {
        match self.kind {
            Kind::Mesh => c.geometry(i).err().map(|e|
                json!({"type":"geometry","mesh":i,"error":e.to_string()})),
            Kind::Texture => Surface::open(self.path).and_then(|img| img.rows(|_| Ok(())))
                .err().map(|e| json!({"type":"texture","index":i,"file":c.images[i].file,"error":e.to_string()})),
            Kind::Animation => c.clip(i).err().map(|e|
                json!({"type":"animation","index":i,"error":e.to_string()})),
        }
    }

    fn run(&mut self, c: &Catalog, scan: &Scan, previous: &mut Option<Stamp>) {
        let before = stamp(self.path);
        if before.is_some() && before == *previous {
            scan.reused.fetch_add(self.ids.len(), Relaxed);
            scan.done.fetch_add(self.ids.len(), Relaxed);
            return;
        }
        *previous = None;
        for i in self.ids.clone() {
            if scan.cancelled.load(Relaxed) {
                return;
            }
            self.errors.extend(self.decode(c, i));
            scan.done.fetch_add(1, Relaxed);
        }
        if self.errors.is_empty() && before == stamp(self.path) {
            *previous = before;
        }
    }
}

#[derive(Default)]
pub(super) struct Errors {
    pub meshes: Vec<Value>,
    pub other: Vec<Value>,
}

fn run_jobs(c: &Catalog, scan: &Scan, jobs: &mut [Job<'_>], cache: &mut [Option<Stamp>]) {
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(1)
        .clamp(1, 8)
        .min(jobs.len());
    // 仅领取任务时持锁。每个线程独占文件的缓存槽位和错误列表。
    let queue = Mutex::new(jobs.iter_mut().zip(cache));
    let worker = || {
        while !scan.cancelled.load(Relaxed) {
            let Some((job, slot)) = queue.lock().unwrap().next() else {
                return;
            };
            job.run(c, scan, slot);
        }
    };
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(worker);
        }
    });
}

pub(super) fn validate(c: &Catalog, scan: &Scan) -> Result<Errors> {
    let mut cache = c
        .checks
        .0
        .try_lock()
        .map_err(|_| anyhow::anyhow!("正在深度检查"))?;
    let mut jobs = jobs(c);
    scan.total
        .store(jobs.iter().map(|j| j.ids.len()).sum(), Relaxed);
    cache.resize_with(jobs.len(), || None);
    run_jobs(c, scan, &mut jobs, &mut cache);
    scan.active()?;
    // 沿用索引顺序，网格异常排在静态贴图引用问题之前。
    let mut result = Errors::default();
    for job in jobs {
        match job.kind {
            Kind::Mesh => result.meshes.extend(job.errors),
            _ => result.other.extend(job.errors),
        }
    }
    Ok(result)
}
