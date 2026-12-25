use std::collections::HashSet;

use super::operations::Status;

pub(crate) const MAX_STEPS: usize = 100;

pub(crate) fn checkout(status: &Status) -> Result<(&str, &str), &'static str> {
    if status.operation.is_some() {
        return Err("Finish the current Git operation before planning a rebase.");
    }
    let branch = status
        .branch
        .as_deref()
        .ok_or("Check out a local branch first.")?;
    let tip = status
        .head
        .as_deref()
        .ok_or("Create a commit before planning a rebase.")?;
    if !status.files.is_empty() {
        return Err("Commit or stash working tree changes before planning a rebase.");
    }
    Ok((branch, tip))
}

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Action {
    #[default]
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl Action {
    pub(crate) const ALL: [Self; 6] = [
        Self::Pick,
        Self::Reword,
        Self::Edit,
        Self::Squash,
        Self::Fixup,
        Self::Drop,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Pick => "Pick",
            Self::Reword => "Reword",
            Self::Edit => "Edit",
            Self::Squash => "Squash",
            Self::Fixup => "Fixup",
            Self::Drop => "Drop",
        }
    }

    pub(crate) fn combines(self) -> bool {
        matches!(self, Self::Squash | Self::Fixup)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Step {
    original_position: usize,
    pub commit: Candidate,
    pub action: Action,
    message: Option<String>,
}

impl Step {
    pub(crate) fn message(&self) -> &str {
        self.message.as_deref().unwrap_or(&self.commit.message)
    }

    pub(crate) fn subject(&self) -> &str {
        if self.action == Action::Reword {
            self.message().lines().next().unwrap_or_default()
        } else {
            &self.commit.subject
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub branch: String,
    pub base: String,
    pub tip: String,
    steps: Vec<Step>,
}

impl Plan {
    pub(crate) fn new(
        branch: &str,
        base: &str,
        tip: &str,
        commits: Vec<Candidate>,
    ) -> Result<Self, &'static str> {
        if commits.is_empty() {
            return Err("Choose an ancestor before the branch tip.");
        }
        if commits.len() > MAX_STEPS {
            return Err("Choose a closer base. A plan can contain at most 100 commits.");
        }
        if commits.iter().any(|commit| commit.parents.len() > 1) {
            return Err("This range contains a merge commit. Choose a later linear base.");
        }
        let mut seen = HashSet::from([base]);
        let mut previous = base;
        for commit in &commits {
            if commit.parents.as_slice() != [previous] || !seen.insert(&commit.id) {
                return Err("Choose an ancestor of the checked-out branch with complete history.");
            }
            previous = &commit.id;
        }
        if previous != tip {
            return Err("The selected range does not reach the checked-out tip.");
        }
        Ok(Self {
            branch: branch.into(),
            base: base.into(),
            tip: tip.into(),
            steps: commits
                .into_iter()
                .enumerate()
                .map(|(original_position, commit)| Step {
                    original_position,
                    commit,
                    action: Action::Pick,
                    message: None,
                })
                .collect(),
        })
    }

    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub(crate) fn move_step(&mut self, index: usize, offset: isize) -> Option<usize> {
        let target = index.checked_add_signed(offset)?;
        if index >= self.steps.len() || target >= self.steps.len() {
            return None;
        }
        let step = self.steps.remove(index);
        self.steps.insert(target, step);
        Some(target)
    }

    pub(crate) fn set_action(&mut self, index: usize, action: Action) {
        self.steps[index].action = action;
    }

    pub(crate) fn set_message(&mut self, index: usize, message: String) {
        self.steps[index].message = Some(message);
    }

    pub(crate) fn reset(&mut self) {
        self.steps
            .sort_unstable_by_key(|step| step.original_position);
        for step in &mut self.steps {
            step.action = Action::Pick;
            step.message = None;
        }
    }

    pub(crate) fn combine_target(&self, index: usize) -> Option<&Step> {
        self.steps[..index]
            .iter()
            .rev()
            .find(|step| !step.action.combines() && step.action != Action::Drop)
    }

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.steps.iter().all(|step| step.action == Action::Drop) {
            return Err("Keep at least one commit in the plan.");
        }
        for (index, step) in self.steps.iter().enumerate() {
            if step.action.combines() && self.combine_target(index).is_none() {
                return Err("Squash and Fixup need an earlier retained commit.");
            }
            if step.action == Action::Reword && step.message().trim().is_empty() {
                return Err("Enter a message for every Reword action.");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, parent: &str) -> Candidate {
        Candidate {
            id: id.into(),
            parents: vec![parent.into()],
            subject: id.into(),
            message: format!("{id}\n\nOriginal body."),
        }
    }

    #[test]
    fn validates_combining_and_restores_order_and_messages_on_reset() {
        let mut plan = Plan::new(
            "topic",
            "base",
            "c",
            vec![
                candidate("a", "base"),
                candidate("b", "a"),
                candidate("c", "b"),
            ],
        )
        .unwrap();
        plan.set_action(1, Action::Fixup);
        assert_eq!(plan.combine_target(1).unwrap().commit.id, "a");
        assert_eq!(plan.move_step(1, -1), Some(0));
        assert!(plan.validate().is_err());
        plan.set_action(0, Action::Drop);
        plan.set_action(1, Action::Reword);
        plan.set_message(1, " ".into());
        assert!(plan.validate().is_err());
        plan.set_message(1, "Revised subject\n\nRevised body.".into());
        plan.set_action(2, Action::Squash);
        assert_eq!(plan.combine_target(2).unwrap().commit.id, "a");
        assert_eq!(plan.combine_target(2).unwrap().subject(), "Revised subject");
        assert!(plan.validate().is_ok());
        assert_eq!(plan.move_step(0, -1), None);
        plan.reset();
        assert_eq!(
            plan.steps()
                .iter()
                .map(|s| s.commit.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_eq!(plan.steps()[0].message(), "a\n\nOriginal body.");
        assert!(plan.steps().iter().all(|step| step.action == Action::Pick));
        for n in 0..3 {
            plan.set_action(n, Action::Drop);
        }
        assert!(plan.validate().is_err());
    }

    #[test]
    fn rejects_incomplete_or_non_linear_history() {
        let mut merge = candidate("merge", "a");
        merge.parents.push("other".into());
        assert!(
            Plan::new(
                "topic",
                "base",
                "merge",
                vec![candidate("a", "base"), merge]
            )
            .is_err()
        );
        assert!(Plan::new("topic", "base", "a", vec![candidate("a", "unrelated")]).is_err());
        assert!(Plan::new("topic", "base", "missing", vec![candidate("a", "base")]).is_err());
        assert!(Plan::new("topic", "base", "base", Vec::new()).is_err());
    }
}
