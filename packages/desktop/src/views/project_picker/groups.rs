//! The known projects as the picker lists them: a folder on its own, or the folders of a repository together.
//! The web's `groupListing` (`catalog/listing-groups.ts`) for `ProjectSummary`.

use std::cmp::Reverse;

use pi_code_client::overview::{Labels, Recency, checkout_name, project_path};
use pi_code_client::protocol::ProjectSummary;

#[derive(Clone, Debug, PartialEq)]
pub struct Repository {
    /// `RepoLayout::repo`.
    pub path: String,
    pub label: String,
}

/// Where a project is in its repository, in the order of its rows. The container leads to the main checkout, so it
/// comes after that: the first row is the one that Enter picks.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Place {
    Main,
    /// A folder on its own, or the one that holds the checkouts.
    Folder,
    Worktree,
}

#[derive(Clone, Debug)]
pub struct Project {
    pub summary: ProjectSummary,
    pub name: String,
    /// With its repository's when it is a checkout.
    pub label: String,
    pub place: Place,
}

/// A folder, or a repository with its main checkout, its container and then its worktrees.
pub struct Entry {
    pub repository: Option<Repository>,
    pub projects: Vec<Project>,
}

fn place(project: &ProjectSummary) -> Place {
    match project.layout.as_ref().map(|layout| layout.role.as_str()) {
        None | Some("container") => Place::Folder,
        Some("main") => Place::Main,
        Some(_) => Place::Worktree,
    }
}

/// The projects in their groups, both the latest first.
pub fn entries(mut projects: Vec<ProjectSummary>) -> Vec<Entry> {
    projects
        .sort_by_key(|project| Reverse(Recency::new(project.last_prompt_at.as_deref(), &project.created_at)));
    // By whether it is a repository, and its path.
    let mut groups: Vec<((bool, String), Vec<ProjectSummary>)> = Vec::new();
    for project in projects {
        let layout = project.layout.as_ref();
        let key = (layout.is_some(), project_path(&project.cwd, layout).to_owned());
        match groups.iter_mut().find(|(other, _)| *other == key) {
            Some((_, projects)) => projects.push(project),
            None => groups.push((key, vec![project])),
        }
    }
    let labels = Labels::new(groups.iter().map(|((_, path), _)| path.as_str()));
    let entry = |((is_repository, path), mut projects): ((bool, String), Vec<ProjectSummary>)| {
        let group = labels.of(&path);
        projects.sort_by_key(place);
        let project = |summary: ProjectSummary| {
            let place = place(&summary);
            let (name, label) = match place {
                Place::Folder => (group.clone(), group.clone()),
                Place::Main | Place::Worktree => {
                    let name = checkout_name(&path, &summary.cwd);
                    (name.to_owned(), format!("{group}/{name}"))
                }
            };
            Project { summary, name, label, place }
        };
        let projects = projects.into_iter().map(project).collect();
        Entry { repository: is_repository.then(|| Repository { path, label: group.clone() }), projects }
    };
    groups.into_iter().map(entry).collect()
}

#[cfg(test)]
mod tests {
    use pi_code_client::protocol::RepoLayout;

    use super::*;

    /// A project prompted at this minute, in a repository when it has a role there.
    fn project(cwd: &str, minute: u32, place: Option<(&str, &str)>) -> ProjectSummary {
        let layout = place.map(|(repo, role)| RepoLayout {
            repo: repo.into(),
            role: role.into(),
            main: format!("{repo}/main"),
            ..RepoLayout::default()
        });
        ProjectSummary {
            cwd: cwd.into(),
            session_count: 1,
            created_at: "2026-01-01T00:00:00Z".into(),
            last_prompt_at: Some(format!("2026-01-01T10:{minute:02}:00Z")),
            is_git_repo: false,
            layout,
        }
    }

    #[test]
    fn projects_are_grouped_by_repository() {
        let entries = entries(vec![
            project("/dev/app/fix", 5, Some(("/dev/app", "worktree"))),
            project("/dev/notes", 7, None),
            project("/dev/app", 1, Some(("/dev/app", "container"))),
            project("/dev/app/docs", 9, Some(("/dev/app", "worktree"))),
            project("/dev/app/main", 2, Some(("/dev/app", "main"))),
            project("/old/notes", 3, None),
            project("/dev/lib", 8, Some(("/dev/lib", "main"))),
        ]);
        let shown: Vec<_> = entries
            .iter()
            .map(|entry| {
                let projects = entry.projects.iter().map(|project| project.label.as_str());
                (entry.repository.as_ref().map(|repository| &*repository.path), projects.collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(
            shown,
            [
                (Some("/dev/app"), vec!["app/main", "app", "app/docs", "app/fix"]),
                (Some("/dev/lib"), vec!["lib/main"]),
                (None, vec!["dev/notes"]),
                (None, vec!["old/notes"]),
            ]
        );
    }
}
