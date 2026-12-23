use std::path::PathBuf;

use crate::git::{OpenError, Repository};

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
