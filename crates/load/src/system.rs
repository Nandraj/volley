use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemLimits {
    pub cpus: usize,
    pub open_files_soft: Option<u64>,
    pub open_files_hard: Option<u64>,
}

pub fn limits() -> SystemLimits {
    #[cfg(unix)]
    let (s, h) = match rlimit::Resource::NOFILE.get() {
        Ok((s, h)) => (Some(s), Some(h)),
        Err(_) => (None, None),
    };
    // Windows has no per-process descriptor limit like ulimit -n, so nothing to report.
    #[cfg(not(unix))]
    let (s, h): (Option<u64>, Option<u64>) = (None, None);
    SystemLimits { cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1), open_files_soft: s, open_files_hard: h }
}

/// Try to raise the soft open-file limit (each connection and each open upload uses a descriptor).
pub fn raise_open_files(want: u64) -> SystemLimits {
    #[cfg(unix)]
    let _ = rlimit::increase_nofile_limit(want);
    #[cfg(not(unix))]
    let _ = want;
    limits()
}

/// Human-readable warnings for a planned run.
pub fn warnings(concurrency: u64, files_per_call: u64) -> Vec<String> {
    let l = limits();
    let mut w = vec![];
    let per = 1 + files_per_call;
    if let Some(soft) = l.open_files_soft {
        let usable = soft.saturating_sub(64);
        if concurrency * per > usable {
            w.push(format!(
                "{concurrency} concurrent calls need about {} open file handles but this system allows {soft}. Lower concurrency to roughly {} or raise the limit (ulimit -n).",
                concurrency * per,
                usable / per
            ));
        }
    }
    if concurrency as usize > l.cpus * 500 {
        w.push(format!("{concurrency} concurrent calls is very high for {} CPU cores; results may reflect this machine, not the target.", l.cpus));
    }
    w
}
