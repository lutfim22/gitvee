use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    domain::{References, graph_refs::branch_colors},
    git::{
        HistoryPage, MetadataError, OpenError, Repository, open_repository, read_checkout_history,
        read_references,
    },
    graph::{Author, Commit, History, LayoutError},
};

pub(crate) struct LocalHistory {
    pub(crate) graph: Arc<History>,
    pub(crate) truncated: bool,
}

pub(crate) struct RepositoryContents {
    pub(crate) history: Result<LocalHistory, MetadataError>,
    pub(crate) references: Result<References, MetadataError>,
}

pub(crate) fn load_repository(
    folder: &Path,
    limit: usize,
) -> Result<(Repository, RepositoryContents), OpenError> {
    let repository = open_repository(folder)?;
    let references = read_references(&repository);
    let history = read_checkout_history(&repository.root, repository.revision.as_deref(), limit)
        .and_then(|page| {
            layout_page(
                page,
                repository.revision.as_deref(),
                references.as_ref().ok(),
            )
        });
    Ok((
        repository,
        RepositoryContents {
            history,
            references,
        },
    ))
}

pub(crate) fn layout_page(
    page: HistoryPage,
    checkout: Option<&str>,
    references: Option<&References>,
) -> Result<LocalHistory, MetadataError> {
    // Keep topology IDs separate from the abbreviated hashes displayed in the UI.
    let mut ids = HashMap::new();
    let mut id_for = |oid: &str| {
        let next = ids.len();
        *ids.entry(oid.to_owned()).or_insert(next)
    };
    let commits = page
        .commits
        .into_iter()
        .map(|record| {
            let id = id_for(&record.id);
            let mut parents = Vec::with_capacity(record.parents.len());
            for parent in &record.parents {
                let parent = id_for(parent);
                if !parents.contains(&parent) {
                    parents.push(parent);
                }
            }
            let initials: String = record
                .author
                .split_whitespace()
                .filter_map(|word| word.chars().next())
                .filter(|initial| !initial.is_control())
                .take(2)
                .flat_map(char::to_uppercase)
                .take(2)
                .collect();
            Commit {
                id,
                parents,
                author: Author {
                    name: record.author.into(),
                    initials: initials.into(),
                },
                subject: record.subject.into(),
                oid: Some(record.id),
                is_stash: record.is_stash,
            }
        })
        .collect();
    let checkout = checkout.and_then(|oid| ids.get(oid).copied());
    let colors = branch_colors(references)
        .into_iter()
        .filter_map(|(oid, color)| Some((*ids.get(oid)?, color)))
        .collect();
    let graph = History::layout_with_refs(commits, checkout, &colors).map_err(|err| match err {
        LayoutError::SegmentLimit => MetadataError::OutputLimit,
        _ => MetadataError::InvalidMetadata,
    })?;
    Ok(LocalHistory {
        graph: Arc::new(graph),
        truncated: page.truncated,
    })
}

#[derive(Default)]
pub(crate) struct RepositorySession {
    pub(crate) active: Option<Repository>,
    pub(crate) error: Option<OpenError>,
    opening: bool,
    queued: Option<PathBuf>,
}

impl RepositorySession {
    pub(crate) fn is_opening(&self) -> bool {
        self.opening
    }

    pub(crate) fn request_open(&mut self, folder: PathBuf) -> Option<PathBuf> {
        self.error = None;
        if self.opening {
            // Keep only the latest selection while Git finishes the in-flight read.
            self.queued = Some(folder);
            return None;
        }

        self.opening = true;
        Some(folder)
    }

    pub(crate) fn complete_open(
        &mut self,
        result: Result<Repository, OpenError>,
    ) -> Option<PathBuf> {
        if let Some(folder) = self.queued.take() {
            return Some(folder);
        }

        self.opening = false;
        match result {
            Ok(repository) => self.active = Some(repository),
            Err(error) => self.error = Some(error),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Head;

    #[test]
    fn only_the_latest_selection_can_replace_the_active_repository() {
        let mut session = RepositorySession {
            active: Some(Repository {
                root: "current".into(),
                head: Head::Branch("main".into()),
                revision: None,
            }),
            ..Default::default()
        };

        assert_eq!(session.request_open("first".into()), Some("first".into()));
        assert_eq!(session.request_open("second".into()), None);
        assert_eq!(session.request_open("latest".into()), None);

        assert_eq!(
            session.complete_open(Ok(Repository {
                root: "first".into(),
                head: Head::Branch("old".into()),
                revision: None,
            })),
            Some("latest".into())
        );
        assert!(session.is_opening());
        assert_eq!(
            session.active.as_ref().unwrap().root,
            PathBuf::from("current")
        );

        assert_eq!(session.complete_open(Err(OpenError::NotWorkingTree)), None);
        assert!(!session.is_opening());
        assert_eq!(session.error, Some(OpenError::NotWorkingTree));
        assert_eq!(session.active.unwrap().root, PathBuf::from("current"));
    }
}
