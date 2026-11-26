use collections::{HashMap, HashSet};
use lsp::LanguageServerId;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

pub const VUE_LANGUAGE_SERVER_NAME: &str = "vue-language-server";

pub(crate) fn idle_servers_to_stop(
    candidates: Vec<(LanguageServerId, Duration)>,
    timeout: Duration,
    over_budget: bool,
) -> BTreeSet<LanguageServerId> {
    let mut expired = BTreeSet::new();
    let mut oldest = None;
    if !timeout.is_zero() {
        for (id, idle) in candidates {
            if idle >= timeout {
                expired.insert(id);
            } else if over_budget && idle >= Duration::from_secs(30) {
                oldest = oldest.max(Some((idle, id)));
            }
        }
    }
    // Re-sample after a stop before putting another service to sleep under pressure.
    if expired.is_empty()
        && let Some((_, id)) = oldest
    {
        expired.insert(id);
    }
    expired
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServiceGroup {
    Web,
    Java,
    Python,
    Go,
    Gradle,
}

impl ServiceGroup {
    pub const ALL: [Self; 5] = [Self::Web, Self::Java, Self::Python, Self::Go, Self::Gradle];
    pub fn label(self) -> &'static str {
        match self {
            Self::Web => "TypeScript / JavaScript / Vue",
            Self::Java => "Java",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Gradle => "Gradle DSL",
        }
    }
    pub fn servers(self) -> &'static [&'static str] {
        match self {
            Self::Web => &[
                "vtsls",
                VUE_LANGUAGE_SERVER_NAME,
                "typescript-language-server",
                "eslint",
                "tailwindcss-language-server",
                "emmet-language-server",
            ],
            Self::Java => &["jdtls"],
            Self::Python => &["basedpyright", "pyright", "ruff"],
            Self::Go => &["gopls"],
            Self::Gradle => &["gradle-language-server"],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServiceKey {
    pub worktree_id: settings::WorktreeId,
    pub name: lsp::LanguageServerName,
    /// A local identity fingerprint, never the environment or launch secrets.
    pub configuration_revision: u64,
}

#[derive(Clone, Debug)]
pub struct ServiceSnapshot {
    pub key: ServiceKey,
    pub server_id: Option<LanguageServerId>,
    pub state: &'static str,
    pub pinned: bool,
    pub open_documents: usize,
    pub reason: String,
    pub resources: Option<ServiceResourceSample>,
    /// Capabilities advertised by the current server, not a compatibility claim.
    pub advertised_capabilities: Option<Vec<&'static str>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub started_at: u64,
}

#[derive(Clone, Debug)]
pub struct ServiceResourceSample {
    pub root: ProcessIdentity,
    pub processes: Vec<ProcessIdentity>,
    pub resident_bytes: u64,
    pub resident_by_process: HashMap<ProcessIdentity, u64>,
    pub sampled_at: Instant,
}

#[derive(Default)]
pub struct ServiceResourceSampler {
    system: System,
    roots: HashMap<LanguageServerId, ProcessIdentity>,
}

impl ServiceResourceSampler {
    pub fn sample(
        &mut self,
        services: Vec<(LanguageServerId, u32)>,
    ) -> HashMap<LanguageServerId, ServiceResourceSample> {
        if services.is_empty() {
            // sysinfo retains its system-wide process table between refreshes.
            self.system = System::new();
            self.roots.clear();
            return HashMap::default();
        }
        let ids = services.iter().map(|(id, _)| *id).collect::<HashSet<_>>();
        self.roots.retain(|id, _| ids.contains(id));
        self.system.refresh_specifics(
            RefreshKind::nothing()
                .with_processes(ProcessRefreshKind::nothing().without_tasks().with_memory()),
        );
        let processes = self
            .system
            .processes()
            .iter()
            .map(|(pid, process)| {
                (
                    pid.as_u32(),
                    ProcessSample {
                        identity: ProcessIdentity {
                            pid: pid.as_u32(),
                            started_at: process.start_time(),
                        },
                        parent: process.parent().map(Pid::as_u32),
                        resident_bytes: process.memory(),
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        services
            .into_iter()
            .filter_map(|(id, pid)| {
                let current = processes.get(&pid)?.identity;
                let identity = *self.roots.entry(id).or_insert(current);
                if identity != current {
                    return None;
                }
                let members = process_tree(identity, &processes);
                let resident_by_process = members
                    .iter()
                    .filter_map(|member| processes.get(&member.pid))
                    .map(|process| (process.identity, process.resident_bytes))
                    .collect::<HashMap<_, _>>();
                let resident_bytes = resident_by_process.values().sum();
                Some((
                    id,
                    ServiceResourceSample {
                        root: identity,
                        processes: members,
                        resident_bytes,
                        resident_by_process,
                        sampled_at: Instant::now(),
                    },
                ))
            })
            .collect()
    }
}

struct ProcessSample {
    identity: ProcessIdentity,
    parent: Option<u32>,
    resident_bytes: u64,
}

fn process_tree(
    root: ProcessIdentity,
    processes: &HashMap<u32, ProcessSample>,
) -> Vec<ProcessIdentity> {
    if processes
        .get(&root.pid)
        .is_none_or(|process| process.identity != root)
    {
        return Vec::new();
    }
    processes
        .values()
        .filter_map(|process| {
            let mut current = process;
            let mut visited = HashSet::default();
            loop {
                if current.identity == root {
                    return Some(process.identity);
                }
                if !visited.insert(current.identity.pid) {
                    return None;
                }
                let parent = processes.get(&current.parent?)?;
                // A recycled parent PID must not attach an unrelated older child to this service.
                if parent.identity.started_at > current.identity.started_at {
                    return None;
                }
                current = parent;
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_reclaims_only_one_idle_service_per_sample() {
        let candidates = || {
            [12, 45, 60]
                .into_iter()
                .enumerate()
                .map(|(id, seconds)| (LanguageServerId(id), Duration::from_secs(seconds)))
                .collect()
        };
        assert_eq!(
            idle_servers_to_stop(candidates(), Duration::from_secs(300), true),
            BTreeSet::from([LanguageServerId(2)])
        );
        assert!(idle_servers_to_stop(candidates(), Duration::from_secs(300), false).is_empty());
        assert!(idle_servers_to_stop(candidates(), Duration::ZERO, true).is_empty());
        assert_eq!(
            idle_servers_to_stop(candidates(), Duration::from_secs(40), true),
            BTreeSet::from([LanguageServerId(1), LanguageServerId(2)])
        );
    }

    #[test]
    fn process_tree_rejects_recycled_pids_and_cycles() {
        let processes = [
            (10, 100, None),
            (11, 101, Some(10)),
            (12, 102, Some(11)),
            (13, 90, Some(10)),
            (14, 100, Some(15)),
            (15, 100, Some(14)),
        ]
        .into_iter()
        .map(|(pid, started_at, parent)| {
            (
                pid,
                ProcessSample {
                    identity: ProcessIdentity { pid, started_at },
                    parent,
                    resident_bytes: 1,
                },
            )
        })
        .collect();
        let root = ProcessIdentity {
            pid: 10,
            started_at: 100,
        };
        let mut result = process_tree(root, &processes)
            .into_iter()
            .map(|process| process.pid)
            .collect::<Vec<_>>();
        result.sort_unstable();
        assert_eq!(result, [10, 11, 12]);
        assert!(
            process_tree(
                ProcessIdentity {
                    started_at: 99,
                    ..root
                },
                &processes
            )
            .is_empty()
        );
    }
}
